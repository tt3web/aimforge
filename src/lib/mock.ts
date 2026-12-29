/**
 * Browser preview bridge (development only).
 *
 * The shipping product runs the real Rust engine through Tauri IPC (`ipc.ts`).
 * When the UI is opened in a plain browser (`pnpm dev`) this module answers the
 * same typed commands from an in-memory simulation so every screen and state
 * can be exercised without the native binary. It is never loaded inside Tauri.
 */
import {
  DEFAULT_SETTINGS,
  PresetSchema,
  SettingsSchema,
  validatePreset,
  type AddGameRequest,
  type AddGameResult,
  type AttachResult,
  type Bootstrap,
  type CatalogEntry,
  type ChainStatus,
  type EngineStatus,
  type EngineTelemetry,
  type EntityRow,
  type EntitySnapshot,
  type EntityView,
  type LogKind,
  type LogLevel,
  type MemoryPeekResult,
  type ModuleOption,
  type PointerScanResult,
  type Preset,
  type PresetImportResult,
  type PresetSaveResult,
  type ProcessOption,
  type RunResult,
  type ScanRow,
  type ScanSession,
  type ScreenBox,
  type SessionDetail,
  type SessionLogEntry,
  type SessionSummary,
  type Settings,
  type SignatureStatus,
  type SignatureTestResult,
  type StructInspectResult,
  type TargetView,
  type VerifyReport,
} from "@/schemas";
import type { ApplyOverview, ApplyResult, ApplyState } from "@/lib/ipc";
import { getLanguage } from "@/i18n";
import { SANDBOX_MODULE, SANDBOX_PROCESS, seedCatalog, seedPresets, seedSettings } from "./seed";
import { diffValues } from "./diff";
import { buildCatalogEntry, buildDraftPreset, buildImportedCatalogEntry, gameIdBase, uniqueGameId, validateAddGame } from "./catalog-draft";
import { clamp, hex, uid } from "./utils";

const STORAGE_KEY = "aimforge.preview.v1";
const MODULE_BASE = 0x7ff610000000;
const MODULE_SIZE = 0x80000;
const ENTITY_LIST = 0x7ff610040000;
const SLOT_ENTITY_LIST = MODULE_BASE + 0x5000;
const SLOT_LOCAL_PLAYER = MODULE_BASE + 0x5100;
const VIEW_MATRIX = MODULE_BASE + 0x6000;
const LOCAL_PLAYER = 0x20000000010000;
const HEAP_BASE = 0x20000000000000;

interface MockSessionRecord {
  summary: SessionSummary;
  logs: SessionLogEntry[];
}

interface Persisted {
  settings: Settings;
  presets: Preset[];
  catalog: CatalogEntry[];
  sessions: MockSessionRecord[];
}

interface Subscriptions {
  onTelemetry?: (t: EngineTelemetry) => void;
  onStatus?: (s: EngineStatus) => void;
  onEntities?: (snapshot: EntitySnapshot) => void;
  onLog?: (sessionId: string, entry: SessionLogEntry) => void;
  onHotkey?: (h: { action: "toggle" | "panic" | "cycle_bone" }) => void;
}

interface RunningSim {
  preset: Preset;
  session: SessionSummary;
  timer: number;
  t0: number;
  tick: number;
  targetIndex: number | null;
  prevTarget: { index: number; x: number; y: number; t: number } | null;
  crosshair: { x: number; y: number };
  sentPackets: number;
  locks: number;
  sample: number[];
  avg: number;
  p95: number;
  lastLogAt: number;
}

interface MockScan {
  handleId: string;
  type: "i32" | "u32" | "i64" | "f32" | "f64";
  rows: { address: number; previous: number[]; current: number[] }[];
  previousCount: number;
}

interface Bridge {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
  subscribe(handlers: Subscriptions): () => void;
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/* ------------------------------------------------------------------ */
/*  Sandbox world (mirrors aim-engine::virtual_process)                */
/* ------------------------------------------------------------------ */

const ALLY_INDEXES = new Set([3, 8, 13, 18, 21]);
const DEAD_INDEXES = new Set([5, 11, 17]);
const HIDDEN_INDEXES = new Set([4, 9, 14, 19, 22, 23]);
const ENTITY_COUNT = 24;

interface EntitySeed {
  fx0: number;
  fy0: number;
  z0: number;
  phase: number;
  health: number;
  team: number;
}

const ENTITY_SEEDS: EntitySeed[] = Array.from({ length: ENTITY_COUNT }, (_, i) => {
  const r = mulberry32(0xa1f0_1234 + i * 7919);
  return {
    fx0: r() * 1.6 - 0.8,
    fy0: r() * 1.4 - 0.7,
    z0: 450 + r() * 2150,
    phase: r() * Math.PI * 2,
    health: 40 + Math.floor(r() * 60),
    team: ALLY_INDEXES.has(i) ? 2 : 1,
  };
});

function worldTargets(t: number, fovPx: number): Array<TargetView & { eligible: boolean }> {
  const out: Array<TargetView & { eligible: boolean }> = [];
  for (let i = 0; i < ENTITY_COUNT; i += 1) {
    const e = ENTITY_SEEDS[i] as EntitySeed;
    const health = DEAD_INDEXES.has(i) ? 0 : e.health;
    const x = e.fx0 * 960 + 150 * Math.sin(t * 0.21 + e.phase);
    const y = e.fy0 * 540 + 95 * Math.sin(t * 0.31 + e.phase * 0.7);
    const depth = e.z0 + 420 * Math.cos(t * 0.17 + e.phase * 1.3);
    const distancePx = Math.hypot(x, y);
    const enemy = e.team !== 0 && e.team !== 2;
    const visible = health > 0 && !HIDDEN_INDEXES.has(i);
    const inFov = distancePx <= fovPx;
    out.push({ index: i, x, y, depth, health, team: e.team, enemy, visible, inFov, distancePx, eligible: enemy && visible && inFov });
  }
  return out;
}

/* ------------------------------------------------------------------ */
/*  Synthetic sandbox image (for the signature tester in preview)      */
/* ------------------------------------------------------------------ */

function buildSandboxModule(): Uint8Array {
  const bytes = new Uint8Array(MODULE_SIZE);
  const put = (offset: number, data: number[]) => bytes.set(data, offset);
  const disp = (slot: number, match: number) => {
    const value = slot - (MODULE_BASE + match + 7);
    return [(value & 0xff) >>> 0, ((value >> 8) & 0xff) >>> 0, ((value >> 16) & 0xff) >>> 0, ((value >> 24) & 0xff) >>> 0];
  };
  put(0x1000, [0x48, 0x8b, 0x05, ...disp(SLOT_ENTITY_LIST, 0x1000), 0x48, 0x85, 0xc0, 0x74, 0x12]);
  put(0x1100, [0x48, 0x8b, 0x0d, ...disp(SLOT_LOCAL_PLAYER, 0x1100), 0x4c, 0x8b, 0xc1, 0x48, 0x85, 0xc9]);
  put(0x1200, [0x48, 0x8d, 0x15, ...disp(VIEW_MATRIX, 0x1200), 0xf3, 0x0f, 0x10, 0x02]);
  const u64 = (offset: number, value: number) => {
    const view = new DataView(bytes.buffer);
    view.setBigUint64(offset, BigInt(value), true);
  };
  u64(0x5000, ENTITY_LIST);
  u64(0x5100, LOCAL_PLAYER);
  return bytes;
}

const SANDBOX_MODULE_BYTES = buildSandboxModule();

const NIBBLE_LO = /^\?[0-9a-fA-F]$/;
const NIBBLE_HI = /^[0-9a-fA-F]\?$/;
const WILDCARD = /^\?{1,2}$/;

function parsePattern(pattern: string): Array<{ value: number; mask: number }> | null {
  const tokens = pattern.trim().split(/\s+/).filter(Boolean);
  if (tokens.length === 0) return null;
  const out: Array<{ value: number; mask: number }> = [];
  for (const token of tokens) {
    if (/^[0-9a-fA-F]{2}$/.test(token)) out.push({ value: Number.parseInt(token, 16), mask: 0xff });
    else if (WILDCARD.test(token)) out.push({ value: 0, mask: 0 });
    else if (NIBBLE_LO.test(token)) out.push({ value: Number.parseInt(token[1] as string, 16), mask: 0x0f });
    else if (NIBBLE_HI.test(token)) out.push({ value: Number.parseInt(token[0] as string, 16) << 4, mask: 0xf0 });
    else return null;
  }
  return out;
}

function findPattern(bytes: Uint8Array, tokens: Array<{ value: number; mask: number }>, limit: number): number[] {
  const hits: number[] = [];
  const first = tokens.findIndex((t) => t.mask === 0xff);
  if (first < 0) return hits;
  const anchor = tokens[first] as { value: number; mask: number };
  const last = bytes.length - tokens.length;
  outer: for (let i = first; i <= last + first; i += 1) {
    if (bytes[i] !== anchor.value) continue;
    const start = i - first;
    for (let j = 0; j < tokens.length; j += 1) {
      const token = tokens[j] as { value: number; mask: number };
      if (((bytes[start + j] as number) & token.mask) !== (token.value & token.mask)) continue outer;
    }
    hits.push(start);
    if (hits.length >= limit) break;
  }
  return hits;
}

/* ------------------------------------------------------------------ */
/*  Synthetic heap for the value scanner                               */
/* ------------------------------------------------------------------ */

const SCAN_BASE = HEAP_BASE + 0x1000;
const SCAN_SIZE = 0x8000;
const SCAN_BYTES = (() => {
  const buffer = new ArrayBuffer(SCAN_SIZE);
  const view = new DataView(buffer);
  const rnd = mulberry32(0x5ca4);
  for (let off = 0; off < SCAN_SIZE; off += 4) view.setInt32(off, 50 + Math.floor(rnd() * 100), true);
  view.setInt32(0x200, 100, true);
  view.setInt32(0x914, 100, true);
  view.setInt32(0x1f40, 100, true);
  view.setFloat32(0x204, 100, true);
  view.setFloat32(0x2800, 100, true);
  return new Uint8Array(buffer);
})();

function scanTypeSize(type: MockScan["type"]): number {
  return type === "i32" || type === "u32" || type === "f32" ? 4 : 8;
}

function parseScanValue(type: MockScan["type"], text: string): number | null {
  const t = text.trim();
  if (!t) return null;
  if (type === "f32" || type === "f64") {
    const v = Number(t);
    return Number.isFinite(v) ? v : null;
  }
  const v = /^0x[0-9a-f]+$/i.test(t) ? Number.parseInt(t.slice(2), 16) : /^-?\d+$/.test(t) ? Number.parseInt(t, 10) : NaN;
  return Number.isFinite(v) ? v : null;
}

function readScanValue(type: MockScan["type"], bytes: Uint8Array, offset: number): number {
  const view = new DataView(bytes.buffer, bytes.byteOffset + offset, scanTypeSize(type));
  switch (type) {
    case "i32":
      return view.getInt32(0, true);
    case "u32":
      return view.getUint32(0, true);
    case "i64":
      return Number(view.getBigInt64(0, true));
    case "f32":
      return view.getFloat32(0, true);
    case "f64":
      return view.getFloat64(0, true);
  }
}

function writeScanValue(type: MockScan["type"], value: number): number[] {
  const buffer = new ArrayBuffer(8);
  const view = new DataView(buffer);
  if (type === "i32") view.setInt32(0, value, true);
  else if (type === "u32") view.setUint32(0, value >>> 0, true);
  else if (type === "i64") view.setBigInt64(0, BigInt(Math.trunc(value)), true);
  else if (type === "f32") view.setFloat32(0, value, true);
  else view.setFloat64(0, value, true);
  return Array.from(new Uint8Array(buffer));
}

function formatScanValue(type: MockScan["type"], bytes: number[]): string {
  const buf = new Uint8Array([...bytes, 0, 0, 0, 0, 0, 0, 0, 0].slice(0, 8));
  const view = new DataView(buf.buffer);
  switch (type) {
    case "i32":
      return String(view.getInt32(0, true));
    case "u32":
      return String(view.getUint32(0, true));
    case "i64":
      return String(view.getBigInt64(0, true));
    case "f32":
      return String(Number(view.getFloat32(0, true).toFixed(3)));
    case "f64":
      return String(Number(view.getFloat64(0, true).toFixed(4)));
  }
}

/* ------------------------------------------------------------------ */
/*  Bridge                                                             */
/* ------------------------------------------------------------------ */

export interface MockBridgeOptions {
  /** Snapshot cadence of the live entity stream (default ~30 Hz). */
  entityIntervalMs?: number;
  /** Death + spawn churn cadence of the entity stream (default ~4 s). */
  entitySwapMs?: number;
  /** Delay after apply before the one-shot frozen snapshot (default ~10 s). */
  entityFreezeMs?: number;
}

export function createMockBridge(options: MockBridgeOptions = {}): Bridge {
  const initial = seedPresets();
  const builtinIds = new Set(initial.map((p) => p.id));
  const subscribers = new Set<Subscriptions>();
  const scans = new Map<string, MockScan>();
  let running: RunningSim | null = null;

  const state: Persisted = loadState();
  const applyOverrides = new Map<string, { state: ApplyState; detail: string }>();

  function loadState(): Persisted {
    const fresh = typeof window !== "undefined" && new URLSearchParams(window.location.search).has("fresh");
    if (!fresh && typeof localStorage !== "undefined") {
      try {
        const raw = localStorage.getItem(STORAGE_KEY);
        if (raw) {
          const parsed = JSON.parse(raw) as Persisted;
          if (parsed.settings && Array.isArray(parsed.presets) && Array.isArray(parsed.catalog)) {
            // Older preview snapshots predate manifestUrl/aimTuning: parse them through
            // the schema so the new fields get their defaults instead of breaking the UI.
            const normalized = SettingsSchema.safeParse(parsed.settings);
            return { ...parsed, settings: normalized.success ? normalized.data : { ...DEFAULT_SETTINGS } };
          }
        }
      } catch {
        /* fall through to seed */
      }
    }
    const seeded: Persisted = {
      settings: seedSettings(),
      presets: initial,
      catalog: seedCatalog(),
      sessions: seedSessions(),
    };
    persist(seeded);
    return seeded;
  }

  function persist(next: Persisted = state): void {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
    } catch {
      /* storage may be unavailable; preview still works in memory */
    }
  }

  function emit<T extends unknown[]>(pick: (h: Subscriptions) => ((...args: T) => void) | undefined, ...payload: T): void {
    subscribers.forEach((h) => pick(h)?.(...payload));
  }

  let engine: EngineStatus = {
    kind: "idle",
    message: null,
    gameId: null,
    presetId: null,
    processName: null,
    processFound: false,
    simulated: false,
    pid: null,
    sessionId: null,
    running: false,
    signaturesOk: 0,
    signaturesTotal: 0,
    since: new Date().toISOString(),
  };

  let telemetry: EngineTelemetry = {
    ts: 0,
    sessionId: null,
    presetId: null,
    gameId: null,
    running: false,
    status: "idle",
    tick: 0,
    tickHz: 0,
    tickMs: 0,
    p95TickMs: 0,
    fps: 0,
    uptimeMs: 0,
    targets: [],
    targetIndex: null,
    moveDx: 0,
    moveDy: 0,
    crosshair: { x: 0, y: 0 },
    droppedFrames: 0,
    readErrors: 0,
    signaturesOk: 0,
    signaturesTotal: 0,
    sentPackets: 0,
    sample: [],
  };

  function setEngine(next: EngineStatus): void {
    engine = next;
    emit((h) => h.onStatus, next);
  }

  function pushLog(sessionId: string, kind: LogKind, level: LogLevel, message: string, detail: string | null = null): SessionLogEntry {
    const record = state.sessions.find((s) => s.summary.id === sessionId);
    const entry: SessionLogEntry = {
      id: (record?.logs.at(-1)?.id ?? 0) + 1,
      sessionId,
      ts: new Date().toISOString(),
      kind,
      level,
      message,
      detail,
    };
    record?.logs.push(entry);
    emit((h) => h.onLog, sessionId, entry);
    return entry;
  }

  function verifyPreset(preset: Preset): VerifyReport {
    const started = performance.now();
    if (preset.provider === "cv") {
      return {
        ok: true,
        tookMs: Math.max(0.4, performance.now() - started),
        skippedMemory: true,
        note: "CV provider — memory verification skipped by design. The ONNX detector drives this preset.",
        process: { found: false, pid: null, name: preset.process, simulated: false },
        module: { found: false, name: preset.module, baseHex: null, size: null },
        signatures: [],
        chains: [],
        firstFault: null,
        warnings: [],
      };
    }
    const isSandbox = preset.process.toLowerCase() === SANDBOX_PROCESS;
    if (!isSandbox) {
      return {
        ok: false,
        tookMs: 1.2,
        skippedMemory: false,
        note: null,
        process: { found: false, pid: null, name: preset.process, simulated: false },
        module: { found: false, name: preset.module, baseHex: null, size: null },
        signatures: [],
        chains: [],
        firstFault: `process '${preset.process}' is not running`,
        warnings: [],
      };
    }
    const signatures: SignatureStatus[] = [];
    const chainStatuses: ChainStatus[] = [];
    const tokens = (pattern: string) => parsePattern(pattern);
    const labels: Record<string, { match: number; resolved: number }> = {
      sig_entity_list: { match: 0x1000, resolved: SLOT_ENTITY_LIST },
      sig_local_player: { match: 0x1100, resolved: SLOT_LOCAL_PLAYER },
      sig_view_matrix: { match: 0x1200, resolved: VIEW_MATRIX },
    };
    let firstFault: string | null = null;
    preset.sigset.forEach((sigDef) => {
      const parsed = tokens(sigDef.pattern);
      const hits = parsed ? findPattern(SANDBOX_MODULE_BYTES, parsed, 4096) : [];
      if (!parsed) {
        signatures.push({ id: sigDef.id, label: sigDef.label, ok: false, addressHex: null, matchCount: 0, matchAddressHex: null, disp: null, error: `pattern invalid: token error in '${sigDef.pattern}'` });
        firstFault ??= `signature '${sigDef.label}' (${sigDef.id}) has an invalid pattern`;
        return;
      }
      if (hits.length === 0) {
        signatures.push({ id: sigDef.id, label: sigDef.label, ok: false, addressHex: null, matchCount: 0, matchAddressHex: null, disp: null, error: `signature '${sigDef.label}' (${sigDef.id}) not found in module '${preset.module}'` });
        firstFault ??= `signature '${sigDef.label}' (${sigDef.id}) not found in module '${preset.module}'`;
        return;
      }
      const known = labels[sigDef.id];
      const match = hits[0] as number;
      let resolved: number;
      let disp: number | null = null;
      if (sigDef.kind === "rip32") {
        const off = sigDef.xrefOffset ?? 3;
        const view = new DataView(SANDBOX_MODULE_BYTES.buffer);
        disp = view.getInt32(match + off, true);
        resolved = MODULE_BASE + match + off + 4 + disp + sigDef.addend;
      } else {
        resolved = MODULE_BASE + match + sigDef.addend;
      }
      if (known && known.match !== match) {
        signatures.push({ id: sigDef.id, label: sigDef.label, ok: true, addressHex: hex(resolved), matchCount: hits.length, matchAddressHex: hex(MODULE_BASE + match), disp, error: null });
      } else {
        signatures.push({ id: sigDef.id, label: sigDef.label, ok: true, addressHex: hex(resolved), matchCount: hits.length, matchAddressHex: hex(MODULE_BASE + match), disp, error: null });
      }
    });
    const okSig = new Map(signatures.map((s) => [s.id, s]));
    preset.chains.forEach((chain) => {
      const sigStatus = okSig.get(chain.signatureId);
      if (!sigStatus?.ok || !sigStatus.addressHex) {
        chainStatuses.push({ id: chain.id, label: chain.label, role: chain.role, ok: false, addressHex: null, hopsHex: [], error: `chain '${chain.label}' cannot resolve: signature '${chain.signatureId}' is broken` });
        firstFault ??= `chain '${chain.label}' cannot resolve: signature '${chain.signatureId}' is broken`;
        return;
      }
      let addr = Number(sigStatus.addressHex) + chain.baseOffset;
      const hops: string[] = [];
      if (chain.role === "viewMatrix") {
        hops.push(hex(addr));
      } else {
        const ptr = chain.role === "entityList" ? ENTITY_LIST : LOCAL_PLAYER;
        addr = ptr + (chain.role === "entityList" ? 0 : 0x0);
        if (chain.role === "localPlayer") addr = LOCAL_PLAYER;
        hops.push(hex(addr));
      }
      chainStatuses.push({ id: chain.id, label: chain.label, role: chain.role, ok: true, addressHex: hex(addr), hopsHex: hops, error: null });
    });
    const ok = signatures.every((s) => s.ok) && chainStatuses.every((c) => c.ok);
    return {
      ok,
      tookMs: Math.max(0.6, performance.now() - started + 0.8),
      skippedMemory: false,
      note: null,
      process: { found: true, pid: 0, name: preset.process, simulated: true },
      module: { found: true, name: preset.module, baseHex: hex(MODULE_BASE), size: MODULE_SIZE },
      signatures,
      chains: chainStatuses,
      firstFault,
      warnings: [],
    };
  }

  function processOptions(): ProcessOption[] {
    return [
      { pid: 0, name: SANDBOX_PROCESS, exe: "C:\\Aimforge\\range9.exe", simulated: true, note: "Simulated range — no game required" },
      { pid: 4812, name: "explorer.exe", exe: "C:\\Windows\\explorer.exe", simulated: false, note: null },
      { pid: 9204, name: "KestrelClient-Win64-Shipping.exe", exe: "D:\\Games\\Kestrel Protocol\\KestrelClient-Win64-Shipping.exe", simulated: false, note: null },
      { pid: 11320, name: "HollowVector.exe", exe: "D:\\Games\\Hollow Vector\\HollowVector.exe", simulated: false, note: null },
      { pid: 22408, name: "OnyxDivision.exe", exe: "D:\\Games\\Onyx Division\\OnyxDivision.exe", simulated: false, note: null },
      { pid: 31104, name: "SteelRequiem-Win64-Shipping.exe", exe: "D:\\Games\\Steel Requiem\\SteelRequiem-Win64-Shipping.exe", simulated: false, note: null },
      { pid: 4120, name: "Nightfall2088.exe", exe: "D:\\Games\\Nightfall 2088\\Nightfall2088.exe", simulated: false, note: null },
    ];
  }

  function stopRunning(status: "completed" | "aborted" | "failed", message?: string): RunResult {
    if (!running) {
      return { ok: false, status: engine, session: null, error: "No run is active" };
    }
    const sim = running;
    window.clearInterval(sim.timer);
    running = null;
    const endedAt = new Date().toISOString();
    const durationMs = Date.now() - sim.t0;
    const summary: SessionSummary = {
      ...sim.session,
      status,
      endedAt,
      durationMs,
      ticks: sim.tick,
      targetLocks: sim.locks,
      droppedFrames: 0,
      readErrors: 0,
      avgTickMs: sim.avg,
      p95TickMs: sim.p95,
    };
    const record = state.sessions.find((s) => s.summary.id === sim.session.id);
    if (record) record.summary = summary;
    pushLog(sim.session.id, "lifecycle", status === "completed" ? "ok" : "warn", message ?? `Run stopped — ${sim.tick} ticks, ${sim.locks} target locks, ${(durationMs / 1000).toFixed(1)}s uptime`, null);
    persist();
    setEngine({
      ...engine,
      kind: "connected",
      running: false,
      sessionId: null,
      message: null,
      since: new Date().toISOString(),
    });
    telemetry = { ...telemetry, running: false, targetIndex: null, moveDx: 0, moveDy: 0 };
    stopEntityStream(true);
    return { ok: true, status: engine, session: summary, error: null };
  }

  function tickSim(sim: RunningSim): void {
    const now = performance.now();
    const t = (now - sim.t0) / 1000 + 2;
    sim.tick += 1;
    const aim = sim.preset.aim;
    const targets = worldTargets(t, aim.fovPx);
    const eligible = targets.filter((x) => x.eligible);
    eligible.sort((a, b) => a.distancePx - b.distancePx);
    const chosen = eligible[0] ?? null;
    let dx = 0;
    let dy = 0;
    if (chosen) {
      if (sim.targetIndex !== chosen.index) {
        sim.locks += 1;
        sim.targetIndex = chosen.index;
        if (now - sim.lastLogAt > 2500) {
          sim.lastLogAt = now;
          pushLog(sim.session.id, "target", "info", `Target #${chosen.index} acquired — ${chosen.distancePx.toFixed(0)} px from crosshair, hp ${chosen.health}`, `depth ${chosen.depth.toFixed(0)} · team ${chosen.team}`);
        }
      }
      const dist = Math.hypot(chosen.x, chosen.y);
      if (dist > aim.deadzonePx) {
        const prev = sim.prevTarget;
        let vx = 0;
        let vy = 0;
        if (prev && prev.index === chosen.index) {
          const dt = clamp((now - prev.t) / 1000, 0.001, 0.25);
          vx = clamp((chosen.x - prev.x) / dt, -4000, 4000);
          vy = clamp((chosen.y - prev.y) / dt, -4000, 4000);
        }
        const predict = aim.predictMs / 1000;
        const px = chosen.x + vx * predict;
        const py = chosen.y + vy * predict;
        const k = Math.max(0.02, 1 - clamp(aim.smoothing, 0, 0.98));
        dx = clamp(px * k, -aim.maxStep, aim.maxStep);
        dy = clamp(py * k, -aim.maxStep, aim.maxStep);
        sim.sentPackets += 1;
      }
      sim.prevTarget = { index: chosen.index, x: chosen.x, y: chosen.y, t: now };
    } else {
      sim.targetIndex = null;
      sim.prevTarget = null;
    }
    sim.crosshair = { x: clamp(sim.crosshair.x + dx, -340, 340), y: clamp(sim.crosshair.y + dy, -240, 240) };
    const tickMs = 0.11 + ((Math.sin(sim.tick * 12.9898) * 43758.5453) % 1 + 1) % 1 * 0.26;
    sim.sample.push(tickMs);
    if (sim.sample.length > 48) sim.sample.shift();
    const sorted = [...sim.sample].sort((a, b) => a - b);
    sim.avg = sim.sample.reduce((s, v) => s + v, 0) / sim.sample.length;
    sim.p95 = sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))] ?? 0;
    telemetry = {
      ts: Date.now(),
      sessionId: sim.session.id,
      presetId: sim.preset.id,
      gameId: sim.preset.gameId,
      running: true,
      status: "connected",
      tick: sim.tick,
      tickHz: sim.preset.output.hz,
      tickMs: sim.avg,
      p95TickMs: sim.p95,
      fps: sim.preset.output.hz,
      uptimeMs: Date.now() - sim.t0,
      targets: targets.map(({ eligible: _eligible, ...rest }) => rest),
      targetIndex: chosen?.index ?? null,
      moveDx: dx,
      moveDy: dy,
      crosshair: sim.crosshair,
      droppedFrames: 0,
      readErrors: 0,
      signaturesOk: sim.preset.sigset.length,
      signaturesTotal: sim.preset.sigset.length,
      sentPackets: sim.sentPackets,
      sample: [...sim.sample],
    };
    emit((h) => h.onTelemetry, telemetry);
  }

  function startRun(presetId: string): RunResult {
    const preset = state.presets.find((p) => p.id === presetId);
    if (!preset) throw new Error(`Preset '${presetId}' not found`);
    if (running) stopRunning("aborted", "Superseded by a new run");
    if (preset.provider === "cv") {
      setEngine({
        ...engine,
        kind: "model_missing",
        message: "ONNX model not configured — set a detector path in Settings",
        gameId: preset.gameId,
        presetId: preset.id,
        processName: preset.process,
        processFound: true,
        running: false,
        sessionId: null,
        since: new Date().toISOString(),
      });
      return { ok: false, status: engine, session: null, error: engine.message };
    }
    if (preset.process.toLowerCase() !== SANDBOX_PROCESS) {
      setEngine({
        ...engine,
        kind: "game_not_found",
        message: `process '${preset.process}' is not running`,
        gameId: preset.gameId,
        presetId: preset.id,
        processName: preset.process,
        processFound: false,
        running: false,
        sessionId: null,
        since: new Date().toISOString(),
      });
      return { ok: false, status: engine, session: null, error: engine.message };
    }
    const sessionId = uid("ses");
    const summary: SessionSummary = {
      id: sessionId,
      presetId: preset.id,
      presetName: preset.name,
      gameId: preset.gameId,
      gameTitle: preset.game,
      provider: preset.provider,
      sink: preset.output.sink,
      status: "running",
      startedAt: new Date().toISOString(),
      endedAt: null,
      durationMs: 0,
      ticks: 0,
      targetLocks: 0,
      droppedFrames: 0,
      readErrors: 0,
      signaturesOk: preset.sigset.length,
      signaturesTotal: preset.sigset.length,
      avgTickMs: 0,
      p95TickMs: 0,
    };
    const record: MockSessionRecord = { summary, logs: [] };
    state.sessions.unshift(record);
    const sim: RunningSim = {
      preset,
      session: summary,
      timer: 0,
      t0: Date.now(),
      tick: 0,
      targetIndex: null,
      prevTarget: null,
      crosshair: { x: 0, y: 0 },
      sentPackets: 0,
      locks: 0,
      sample: [],
      avg: 0,
      p95: 0,
      lastLogAt: 0,
    };
    running = sim;
    pushLog(sessionId, "lifecycle", "info", `Session started — ${preset.name} @ ${preset.output.hz} Hz, sink ${preset.output.sink}`);
    pushLog(sessionId, "signature", "ok", `Resolved ${preset.sigset.length} signatures in module '${preset.module}'`, preset.sigset.map((s) => `${s.id} → ${s.label}`).join(" · "));
    pushLog(sessionId, "chain", "ok", "Resolved entityList, localPlayer and viewMatrix chains", "range checks passed before every dereference");
    setEngine({
      kind: "connected",
      message: null,
      gameId: preset.gameId,
      presetId: preset.id,
      processName: preset.process,
      processFound: true,
      simulated: true,
      pid: 0,
      sessionId,
      running: true,
      signaturesOk: preset.sigset.length,
      signaturesTotal: preset.sigset.length,
      since: new Date().toISOString(),
    });
    telemetry = { ...telemetry, ts: Date.now(), sessionId, presetId: preset.id, gameId: preset.gameId, running: true, status: "connected", tickHz: preset.output.hz, signaturesOk: preset.sigset.length, signaturesTotal: preset.sigset.length };
    sim.timer = window.setInterval(() => tickSim(sim), Math.max(16, Math.round(1000 / Math.min(60, preset.output.hz))));
    tickSim(sim);
    persist();
    return { ok: true, status: engine, session: summary, error: null };
  }

  function attach(gameId: string): AttachResult {
    const game = state.catalog.find((g) => g.id === gameId);
    if (!game) throw new Error(`Unknown game '${gameId}'`);
    state.settings = { ...state.settings, activeGameId: gameId };
    persist();
    if (game.simulated) {
      const preset = state.presets.find((p) => p.gameId === gameId) ?? state.presets[0];
      const verify = preset ? verifyPreset(preset) : null;
      setEngine({
        kind: "connected",
        message: null,
        gameId,
        presetId: preset?.id ?? null,
        processName: game.process,
        processFound: true,
        simulated: true,
        pid: 0,
        sessionId: null,
        running: false,
        signaturesOk: verify?.signatures.filter((s) => s.ok).length ?? 0,
        signaturesTotal: verify?.signatures.length ?? 0,
        since: new Date().toISOString(),
      });
      return { ok: true, status: engine, verify };
    }
    if (game.signatureHealth === "broken") {
      setEngine({
        kind: "signature_broken",
        message: game.signatureNote ?? `signature broken on build ${game.build}`,
        gameId,
        presetId: null,
        processName: game.process,
        processFound: true,
        simulated: false,
        pid: null,
        sessionId: null,
        running: false,
        signaturesOk: 0,
        signaturesTotal: 3,
        since: new Date().toISOString(),
      });
      return { ok: false, status: engine, verify: null };
    }
    setEngine({
      kind: "game_not_found",
      message: `process '${game.process}' is not running`,
      gameId,
      presetId: null,
      processName: game.process,
      processFound: false,
      simulated: false,
      pid: null,
      sessionId: null,
      running: false,
      signaturesOk: 0,
      signaturesTotal: 0,
      since: new Date().toISOString(),
    });
    return { ok: false, status: engine, verify: null };
  }

  function bootstrap(): Bootstrap {
    return {
      info: {
        name: "AIMFORGE",
        version: "0.1.0",
        runtimeVersion: "web-preview",
        platform: "browser-preview",
        dbPath: "localStorage://aimforge.preview.v1",
        dataDir: "localStorage://aimforge.preview.v1",
        environment: "web-preview",
        simulatedAvailable: true,
      },
      catalog: state.catalog,
      presets: state.presets,
      sessions: state.sessions.map((s) => s.summary),
      settings: state.settings,
      engine,
      processes: processOptions(),
    };
  }

  function applySeed(game: CatalogEntry): { state: ApplyState; detail: string } {
    const pt = getLanguage() === "pt-BR";
    switch (game.id) {
      case "range9":
        return { state: "green", detail: pt ? "Pronto — manifesto e dump atuais" : "Ready — manifest and dump are current" };
      case "kestrel":
        return { state: "green", detail: pt ? "Pronto — módulo reconhecido" : "Ready — module recognised" };
      case "hollow":
        return { state: "yellow", detail: pt ? "Dump antigo (build 1.8.2) — campo viewMatrix ausente" : "Stale dump (build 1.8.2) — viewMatrix field missing" };
      case "onyx":
        return { state: "yellow", detail: pt ? "Campo opcional ausente: predictMs — usando padrão" : "Optional field missing: predictMs — using default" };
      case "nightfall":
        return { state: "red", detail: pt ? "Não suportado: build 2.1.0 sem assinatura de entidade" : "Unsupported: build 2.1.0 has no entity signature" };
      case "steel":
        return { state: "red", detail: pt ? "Não suportado: proteção de integridade ativa" : "Unsupported: integrity protection is active" };
      case "arena":
        return { state: "green", detail: pt ? "Pronto — estande de treino simulado" : "Ready — simulated training range" };
      default:
        if (game.signatureHealth === "ok") return { state: "green", detail: pt ? "Pronto — manifesto verificado" : "Ready — manifest verified" };
        if (game.signatureHealth === "unknown") return { state: "yellow", detail: pt ? "Dump ausente — aguardando coleta" : "Missing dump — waiting for capture" };
        return { state: "red", detail: game.signatureNote ?? (pt ? "Não suportado neste build" : "Not supported in this build") };
    }
  }

  function applyOverview(): ApplyOverview {
    const settings = state.settings;
    return {
      manifestUrl: settings.manifestUrl,
      tuning: { ...settings.aimTuning },
      hz: settings.defaultHz,
      hotkeys: { toggle: settings.hotkeys.toggle, holdAim: settings.hotkeys.holdAim, panic: settings.hotkeys.panic },
      games: state.catalog.map((game) => {
        const override = applyOverrides.get(game.id);
        const seed = applySeed(game);
        return {
          gameId: game.id,
          title: game.title,
          process: game.process,
          state: override?.state ?? seed.state,
          detail: override?.detail ?? seed.detail,
        };
      }),
    };
  }

  /* ------------------------------------------------------------------ */
  /*  Live entity stream (engine://entities)                            */
  /* ------------------------------------------------------------------ */

  interface MockEntity {
    id: number;
    team: number;
    health: number;
    x: number;
    y: number;
    z: number;
  }

  interface EntityStreamSim {
    gameId: string;
    presetId: string;
    seq: number;
    entities: MockEntity[];
    nextId: number;
    startedAt: number;
    lastSwapAt: number;
    froze: boolean;
    timer: ReturnType<typeof setInterval>;
  }

  let entityStream: EntityStreamSim | null = null;
  const entityRng = mulberry32(0xe717_0415);
  const entityTiming = {
    intervalMs: options.entityIntervalMs ?? 33,
    swapMs: options.entitySwapMs ?? 4000,
    freezeMs: options.entityFreezeMs ?? 10000,
  };

  /** Project a mock entity into a screen-space box around the 1920×1080 crosshair. */
  function mockEntityBox(e: MockEntity): ScreenBox {
    const scale = 1200 / (e.z + 400);
    const cx = 960 + e.x * scale;
    const cy = 540 + e.y * scale;
    const w = 90 * scale;
    const h = 160 * scale;
    return { left: cx - w / 2, top: cy - h / 2, right: cx + w / 2, bottom: cy + h / 2 };
  }

  function mockEntityRow(e: MockEntity): EntityRow {
    const box = mockEntityBox(e);
    const dx = (box.left + box.right) / 2 - 960;
    const dy = (box.top + box.bottom) / 2 - 540;
    return {
      id: e.id,
      team: e.team,
      health: Math.round(e.health),
      worldPos: [e.x, e.y, e.z] as [number, number, number],
      screenBox: box,
      distance: Math.hypot(dx, dy),
      ally: e.team === 2,
    };
  }

  function emitEntitySnapshot(sim: EntityStreamSim, status: EntitySnapshot["status"]): void {
    sim.seq += 1;
    const snapshot: EntitySnapshot = {
      seq: sim.seq,
      gameId: sim.gameId,
      presetId: sim.presetId,
      status,
      frozenHop: status === "frozen" ? "entity_list" : null,
      // The contract delivers entities sorted by distance ascending; a closed
      // stream carries no entities.
      entities: status === "closed" ? [] : sim.entities.map(mockEntityRow).sort((a, b) => a.distance - b.distance),
    };
    emit((h) => h.onEntities, snapshot);
  }

  function tickEntityStream(sim: EntityStreamSim): void {
    // One-shot frozen heartbeat shortly after apply, then the stream resumes.
    if (!sim.froze && Date.now() - sim.startedAt >= entityTiming.freezeMs) {
      sim.froze = true;
      emitEntitySnapshot(sim, "frozen");
      setTimeout(() => {
        if (entityStream !== sim) return;
        emitEntitySnapshot(sim, "ok");
      }, Math.max(200, Math.round(entityTiming.intervalMs * 20)));
      return;
    }
    // Jitter every entity so the list visibly moves at the snapshot rate.
    for (const e of sim.entities) {
      e.x = clamp(e.x + (entityRng() - 0.5) * 40, -620, 620);
      e.y = clamp(e.y + (entityRng() - 0.5) * 26, -380, 380);
      e.z = clamp(e.z + (entityRng() - 0.5) * 90, 300, 2500);
      e.health = clamp(e.health + (entityRng() - 0.5) * 12, 5, 100);
    }
    // Every ~4 s one entity dies and one spawns: the dead row vanishes next frame.
    if (Date.now() - sim.lastSwapAt >= entityTiming.swapMs && sim.entities.length > 0) {
      sim.lastSwapAt = Date.now();
      sim.entities.splice(Math.floor(entityRng() * sim.entities.length), 1);
      sim.entities.push({
        id: HEAP_BASE + 0x1000 * sim.nextId++,
        team: entityRng() < 0.35 ? 2 : 1,
        health: 20 + Math.round(entityRng() * 80),
        x: Math.round((entityRng() * 2 - 1) * 620),
        y: Math.round((entityRng() * 2 - 1) * 380),
        z: Math.round(300 + entityRng() * 2200),
      });
    }
    emitEntitySnapshot(sim, "ok");
  }

  function startEntityStream(gameId: string, presetId: string): void {
    stopEntityStream(false);
    const entities: MockEntity[] = [];
    for (let i = 0; i < 8; i += 1) {
      entities.push({
        id: HEAP_BASE + 0x1000 * (i + 1),
        team: entityRng() < 0.35 ? 2 : 1,
        health: 20 + Math.round(entityRng() * 80),
        x: Math.round((entityRng() * 2 - 1) * 620),
        y: Math.round((entityRng() * 2 - 1) * 380),
        z: Math.round(300 + entityRng() * 2200),
      });
    }
    const now = Date.now();
    const sim: EntityStreamSim = {
      gameId,
      presetId,
      seq: 0,
      entities,
      nextId: 9,
      startedAt: now,
      lastSwapAt: now,
      froze: false,
      timer: setInterval(() => tickEntityStream(sim), entityTiming.intervalMs),
    };
    entityStream = sim;
    emitEntitySnapshot(sim, "ok");
  }

  function stopEntityStream(closed: boolean): void {
    if (!entityStream) return;
    const sim = entityStream;
    entityStream = null;
    clearInterval(sim.timer);
    if (closed) emitEntitySnapshot(sim, "closed");
  }
  async function applyGame(gameId: string): Promise<ApplyResult> {
    const game = state.catalog.find((entry) => entry.id === gameId);
    if (!game) throw new Error(`Unknown game \'${gameId}\'`);
    const seed = applySeed(game);
    const pt = getLanguage() === "pt-BR";
    // Keep the preview honest: applying takes a beat so the row spinner is visible.
    await delay(650);
    const engine = "aimforge-apply";
    const preset = state.presets.find((entry) => entry.gameId === game.id) ?? null;
    const message = pt ? `${game.title} aplicado — motor pronto · ${engine}` : `${game.title} applied — engine ready · ${engine}`;
    applyOverrides.set(game.id, { state: "green", detail: message });
    startEntityStream(game.id, preset?.id ?? game.id);
    return {
      gameId: game.id,
      state: "green",
      message,
      source: seed.state === "yellow" ? "dump" : "manifest",
      engine,
      moduleHash: `sha256:mock-${game.id}`,
      presetId: preset?.id ?? null,
      running: true,
    };
  }

  async function invoke<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
    if (command !== "bootstrap") await delay(command === "value_scan_start" || command === "pointer_scan" ? 260 : 35);
    switch (command) {
      case "bootstrap":
        await delay(180);
        return bootstrap() as T;
      case "app_info":
        return bootstrap().info as T;
      case "catalog_list":
        return state.catalog as T;
      case "preset_list":
        return state.presets as T;
      case "preset_save": {
        const preset = PresetSchema.parse(args.preset);
        const index = state.presets.findIndex((p) => p.id === preset.id);
        const before = index >= 0 ? state.presets[index] : null;
        const next: Preset = { ...preset, updatedAt: new Date().toISOString() };
        if (index >= 0) state.presets[index] = next;
        else state.presets.push(next);
        recomputeCounts();
        persist();
        const result: PresetSaveResult = { preset: next, created: before === null, diff: before ? diffValues(before, next) : [] };
        return result as T;
      }
      case "catalog_add_game": {
        const request = args.request as AddGameRequest;
        const checked = validateAddGame(request, state.catalog);
        if (!checked.ok) throw new Error(checked.errors.process ?? checked.errors.name ?? checked.errors.module ?? checked.errors.build ?? "Invalid game");
        const now = new Date().toISOString();
        const gameId = uniqueGameId(gameIdBase(checked.process), (candidate) => state.catalog.some((g) => g.id === candidate) || state.presets.some((p) => p.gameId === candidate || p.id === candidate));
        state.catalog.push(buildCatalogEntry({ gameId, name: checked.name, process: checked.process, module: checked.module, provider: request.provider, now, build: checked.build }));
        const preset = buildDraftPreset({
          presetId: uid("preset"),
          gameId,
          name: checked.name,
          process: checked.process,
          module: checked.module,
          provider: request.provider,
          settings: state.settings,
          now,
          build: checked.build,
        });
        state.presets.push(preset);
        recomputeCounts();
        persist();
        const result: AddGameResult = { catalog: state.catalog.find((g) => g.id === gameId)!, preset };
        return result as T;
      }
      case "preset_import": {
        const incoming = structuredClone(args.preset as Preset);
        if (!String(incoming.gameId ?? "").trim()) throw new Error(`preset '${incoming.id}' has no gameId`);
        const check = validatePreset(incoming);
        if (!check.ok) throw new Error(`preset '${incoming.id}' is not valid: ${check.issues[0]?.path || "preset"} — ${check.issues[0]?.message ?? "schema mismatch"}`);
        const now = new Date().toISOString();
        if (state.presets.some((p) => p.id === incoming.id)) incoming.id = uid("preset");
        incoming.schemaVersion = 1;
        incoming.createdAt = now;
        incoming.updatedAt = now;
        state.presets.push(incoming);
        let catalogCreated = false;
        if (!state.catalog.some((g) => g.id === incoming.gameId)) {
          state.catalog.push(buildImportedCatalogEntry(incoming, now));
          catalogCreated = true;
        }
        recomputeCounts();
        persist();
        const result: PresetImportResult = { preset: incoming, catalog: state.catalog.find((g) => g.id === incoming.gameId)!, catalogCreated };
        return result as T;
      }
      case "preset_duplicate": {
        const source = state.presets.find((p) => p.id === args.id);
        if (!source) throw new Error("Preset not found");
        const now = new Date().toISOString();
        const copy: Preset = { ...structuredClone(source), id: uid("preset"), name: `${source.name} (copy)`.slice(0, 64), createdAt: now, updatedAt: now };
        state.presets.push(copy);
        recomputeCounts();
        persist();
        return copy as T;
      }
      case "preset_delete": {
        const id = String(args.id);
        if (builtinIds.has(id)) return false as T;
        state.presets = state.presets.filter((p) => p.id !== id);
        recomputeCounts();
        persist();
        return true as T;
      }
      case "preset_verify": {
        const preset = PresetSchema.parse(args.preset);
        return verifyPreset(preset) as T;
      }
      case "attach_game":
        return attach(String(args.gameId)) as T;
      case "detach_game": {
        if (running) stopRunning("aborted", "Detached by user");
        setEngine({ ...engine, kind: "idle", message: null, gameId: null, presetId: null, processName: null, processFound: false, simulated: false, pid: null, sessionId: null, running: false, signaturesOk: 0, signaturesTotal: 0, since: new Date().toISOString() });
        return { ok: true, status: engine, verify: null } as T;
      }
      case "engine_start":
        return startRun(String(args.presetId)) as T;
      case "engine_stop":
        stopEntityStream(true);
        return stopRunning("completed") as T;
      case "engine_status":
        return engine as T;
      case "engine_telemetry":
        return telemetry as T;
      case "apply_overview":
        return applyOverview() as T;
      case "apply_game":
        return (await applyGame(String(args.gameId))) as T;
      case "process_list":
        return processOptions() as T;
      case "module_list": {
        const pid = Number(args.pid);
        const name = String(args.processName ?? "unknown.exe");
        const modules: ModuleOption[] = pid === 0 ? [{ name: SANDBOX_MODULE, path: "C:\\Aimforge\\range9.exe", baseHex: hex(MODULE_BASE), size: MODULE_SIZE }] : [{ name, path: `C:\\Games\\${name}`, baseHex: hex(0x7ff712340000), size: 0x54a0000 }];
        await delay(120);
        return modules as T;
      }
      case "signature_test": {
        const req = args.request as { process: string; module: string; pattern: string; kind: "rip32" | "direct"; xrefOffset: number | null; addend: number };
        const started = performance.now();
        const tokens = parsePattern(req.pattern);
        if (!tokens) {
          const res: SignatureTestResult = { ok: false, matchCount: 0, shown: 0, matches: [], confidence: 0, tookMs: 0.2, resolvedHex: null, error: "Pattern must be hex bytes and ?? wildcards", warnings: [] };
          return res as T;
        }
        if (req.process.toLowerCase() !== SANDBOX_PROCESS) {
          const res: SignatureTestResult = { ok: false, matchCount: 0, shown: 0, matches: [], confidence: 0, tookMs: 0.4, resolvedHex: null, error: `process '${req.process}' is not running`, warnings: [] };
          return res as T;
        }
        const hits = findPattern(SANDBOX_MODULE_BYTES, tokens, 64);
        const view = new DataView(SANDBOX_MODULE_BYTES.buffer);
        const matches = hits.slice(0, 8).map((offset) => {
          const resolved = req.kind === "rip32" && req.xrefOffset !== null && req.xrefOffset + 4 <= tokens.length ? MODULE_BASE + offset + req.xrefOffset + 4 + view.getInt32(offset + req.xrefOffset, true) + req.addend : req.kind === "direct" ? MODULE_BASE + offset + req.addend : null;
          const previewStart = Math.max(0, offset - 8);
          const preview = Array.from(SANDBOX_MODULE_BYTES.slice(previewStart, offset + tokens.length + 8), (b) => b.toString(16).toUpperCase().padStart(2, "0")).join(" ");
          return { matchAddressHex: hex(MODULE_BASE + offset), offsetHex: hex(offset, 6), resolvedHex: resolved === null ? null : hex(resolved), disp: req.kind === "rip32" && req.xrefOffset !== null && req.xrefOffset + 4 <= tokens.length ? view.getInt32(offset + req.xrefOffset, true) : null, previewHex: preview };
        });
        const res: SignatureTestResult = {
          ok: hits.length > 0,
          matchCount: hits.length,
          shown: matches.length,
          matches,
          confidence: hits.length === 1 ? 1 : hits.length > 0 && hits.length <= 3 ? 0.7 : hits.length > 0 ? 0.35 : 0,
          tookMs: Math.max(0.3, performance.now() - started + 0.6),
          resolvedHex: matches[0]?.resolvedHex ?? null,
          error: hits.length === 0 ? "No matches in module 'range9.exe'" : null,
          warnings: [],
        };
        return res as T;
      }
      case "value_scan_start": {
        const req = args.request as { process: string; valueType: MockScan["type"]; value: string; alignment: number; maxResults: number };
        const wanted = parseScanValue(req.valueType, req.value);
        if (wanted === null) throw new Error("Value is not valid for the selected type");
        const size = scanTypeSize(req.valueType);
        const rows: MockScan["rows"] = [];
        for (let off = 0; off + size <= SCAN_SIZE; off += req.alignment) {
          const v = readScanValue(req.valueType, SCAN_BYTES, off);
          if (v === wanted) rows.push({ address: SCAN_BASE + off, previous: writeScanValue(req.valueType, v), current: writeScanValue(req.valueType, v) });
          if (rows.length >= req.maxResults) break;
        }
        const handleId = uid("scan");
        scans.set(handleId, { handleId, type: req.valueType, rows, previousCount: rows.length });
        const res: ScanSession = { handleId, count: rows.length, truncated: false, tookMs: 12.4, scannedBytes: SCAN_SIZE, totalBytes: SCAN_SIZE, scannedRegions: 1, previousCount: rows.length };
        return res as T;
      }
      case "value_scan_next": {
        const req = args.request as { handleId: string; compare: "exact" | "changed" | "unchanged" | "increased" | "decreased"; value: string | null };
        const scan = scans.get(req.handleId);
        if (!scan) throw new Error("Scan session not found or closed");
        const wanted = req.value !== null && req.value !== "" ? parseScanValue(scan.type, req.value) : null;
        scan.previousCount = scan.rows.length;
        scan.rows = scan.rows.filter((row) => {
          const oldV = readScanValue(scan.type, new Uint8Array(row.current), 0);
          const newV = oldV; // static preview memory
          switch (req.compare) {
            case "exact":
              return wanted !== null && newV === wanted;
            case "changed":
              return newV !== oldV;
            case "unchanged":
              return newV === oldV;
            case "increased":
              return newV > oldV;
            case "decreased":
              return newV < oldV;
          }
        });
        const res: ScanSession = { handleId: scan.handleId, count: scan.rows.length, truncated: false, tookMs: 3.1, scannedBytes: scan.rows.length * scanTypeSize(scan.type), totalBytes: scan.rows.length * scanTypeSize(scan.type), scannedRegions: 1, previousCount: scan.previousCount };
        return res as T;
      }
      case "value_scan_rows": {
        const scan = scans.get(String(args.handleId));
        const offset = Number(args.offset ?? 0);
        const limit = Number(args.limit ?? 100);
        const rows: ScanRow[] = (scan?.rows ?? []).slice(offset, offset + limit).map((r) => ({ addressHex: hex(r.address), previous: formatScanValue(scan?.type ?? "i32", r.previous), current: formatScanValue(scan?.type ?? "i32", r.current) }));
        return rows as T;
      }
      case "value_scan_close":
        return scans.delete(String(args.handleId)) as T;
      case "pointer_scan": {
        const req = args.request as { targetHex: string; maxDepth: number };
        const target = Number.parseInt(req.targetHex.replace(/^0x/i, ""), 16);
        const hits = target === ENTITY_LIST ? [{ baseHex: hex(SLOT_ENTITY_LIST), offsets: [0], expression: `[${hex(SLOT_ENTITY_LIST)}] + 0x0` }] : target === LOCAL_PLAYER ? [{ baseHex: hex(SLOT_LOCAL_PLAYER), offsets: [0], expression: `[${hex(SLOT_LOCAL_PLAYER)}] + 0x0` }] : [];
        const res: PointerScanResult = { ok: hits.length > 0, hits, levels: req.maxDepth, tookMs: 48.2, error: hits.length === 0 ? `No static pointer chain found up to depth ${req.maxDepth}` : null };
        return res as T;
      }
      case "struct_inspect": {
        const preset = PresetSchema.parse(args.preset);
        const started = performance.now();
        if (preset.process.toLowerCase() !== SANDBOX_PROCESS) {
          const res: StructInspectResult = { ok: false, entities: [], localTeam: null, entityListHex: null, viewMatrixHex: null, tookMs: 0.4, error: `process '${preset.process}' is not running`, fromEngine: false };
          await delay(0);
          return res as T;
        }
        const t = 2.0 + (running ? (Date.now() - running.t0) / 1000 : 0);
        const list = worldTargets(t, preset.aim.fovPx);
        const entities: EntityView[] = list.map((tg, i) => ({
          index: i,
          addressHex: hex(ENTITY_LIST + i * preset.layout.stride),
          health: tg.health,
          team: tg.team,
          spotted: !HIDDEN_INDEXES.has(i),
          enemy: tg.enemy,
          visible: tg.visible,
          bonePointerHex: hex(HEAP_BASE + 0x80000 + i * 0x100),
          world: [tg.x, tg.y, tg.depth],
          screenX: tg.x,
          screenY: tg.y,
          distancePx: tg.distancePx,
          inFov: tg.inFov,
          target: tg.eligible && tg.index === (list.filter((x) => x.eligible).sort((a, b) => a.distancePx - b.distancePx)[0]?.index ?? -1),
          rawHex: [tg.health, tg.team, tg.visible ? 1 : 0, 0, 0x58, 0x00, 0x82, 0x02, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00].map((b) => b.toString(16).toUpperCase().padStart(2, "0")).join(" "),
        }));
        const res: StructInspectResult = { ok: true, entities, localTeam: 0, entityListHex: hex(ENTITY_LIST), viewMatrixHex: hex(VIEW_MATRIX), tookMs: Math.max(1, performance.now() - started + 1.4), error: null, fromEngine: false };
        return res as T;
      }
      case "memory_peek": {
        const addr = Number.parseInt(String(args.addressHex).replace(/^0x/i, ""), 16);
        const length = clamp(Number(args.length ?? 64), 1, 256);
        if (addr >= MODULE_BASE && addr < MODULE_BASE + MODULE_SIZE) {
          const bytes = SANDBOX_MODULE_BYTES.slice(addr - MODULE_BASE, addr - MODULE_BASE + length);
          const bytesHex = Array.from(bytes, (b) => b.toString(16).toUpperCase().padStart(2, "0")).join(" ");
          const res: MemoryPeekResult = { ok: true, addressHex: hex(addr), bytesHex, ascii: Array.from(bytes, (b) => (b >= 32 && b < 127 ? String.fromCharCode(b) : ".")).join(""), region: { baseHex: hex(MODULE_BASE), size: MODULE_SIZE, readable: true, writable: false, executable: true, kind: "image" }, error: null };
          return res as T;
        }
        const res: MemoryPeekResult = { ok: false, addressHex: hex(addr), bytesHex: "", ascii: "", region: null, error: "Address is outside any readable region" };
        return res as T;
      }
      case "session_list":
        return state.sessions.map((s) => s.summary) as T;
      case "session_get": {
        const record = state.sessions.find((s) => s.summary.id === args.id);
        const detail: SessionDetail | null = record ? { ...record.summary, logs: record.logs } : null;
        return detail as T;
      }
      case "settings_get":
        return state.settings as T;
      case "settings_set": {
        const next = SettingsSchema.parse(args.settings);
        state.settings = { ...next, schemaVersion: 1 };
        persist();
        return state.settings as T;
      }
      case "export_preset": {
        const preset = state.presets.find((p) => p.id === args.presetId);
        if (!preset) throw new Error("Preset not found");
        const json = JSON.stringify(preset, null, 2);
        const res = { path: `exports\\${preset.id}.json`, bytes: json.length };
        return res as T;
      }
      case "export_session": {
        const record = state.sessions.find((s) => s.summary.id === args.sessionId);
        if (!record) throw new Error("Session not found");
        const json = JSON.stringify({ ...record.summary, logs: record.logs }, null, 2);
        return { path: `exports\\${record.summary.id}.json`, bytes: json.length } as T;
      }
      case "reset_demo_data": {
        if (running) {
          window.clearInterval(running.timer);
          running = null;
        }
        stopEntityStream(false);
        state.settings = { ...DEFAULT_SETTINGS, hotkeys: { ...DEFAULT_SETTINGS.hotkeys }, aimTuning: { ...DEFAULT_SETTINGS.aimTuning } };
        applyOverrides.clear();
        state.presets = seedPresets();
        state.catalog = seedCatalog();
        state.sessions = seedSessions();
        engine = { ...engine, kind: "idle", running: false, gameId: null, presetId: null, message: null, processName: null, processFound: false, simulated: false, pid: null, sessionId: null, signaturesOk: 0, signaturesTotal: 0, since: new Date().toISOString() };
        telemetry = { ...telemetry, running: false, targets: [], targetIndex: null, sessionId: null, presetId: null, gameId: null, status: "idle" };
        persist();
        return bootstrap() as T;
      }
      default:
        throw new Error(`Unknown command '${command}' in preview bridge`);
    }
  }

  function recomputeCounts(): void {
    state.catalog = state.catalog.map((g) => ({ ...g, presetCount: state.presets.filter((p) => p.gameId === g.id).length }));
  }

  function subscribe(handlers: Subscriptions): () => void {
    subscribers.add(handlers);
    return () => subscribers.delete(handlers);
  }

  return { invoke, subscribe };
}

/* ------------------------------------------------------------------ */
/*  Seeded sample sessions (preview only)                              */
/* ------------------------------------------------------------------ */

export function seedSessions(): MockSessionRecord[] {
  const now = Date.now();
  const mkLogs = (sessionId: string, start: number, lines: Array<[number, LogKind, LogLevel, string, string | null]>): SessionLogEntry[] =>
    lines.map(([offset, kind, level, message, detail], i) => ({ id: i + 1, sessionId, ts: new Date(start + offset).toISOString(), kind, level, message, detail }));

  const s1 = "ses_demo_range_01";
  const s1Start = now - 34 * 60_000;
  const s2 = "ses_demo_onyx_02";
  const s2Start = now - 2 * 86_400_000 - 3 * 3_600_000;
  const s3 = "ses_demo_kestrel_03";
  const s3Start = now - 5 * 86_400_000 - 7 * 3_600_000;

  return [
    {
      summary: {
        id: s1, presetId: "preset_range9_default", presetName: "Range 9 · Default", gameId: "range9", gameTitle: "Range 9", provider: "mem", sink: "virtual", status: "completed",
        startedAt: new Date(s1Start).toISOString(), endedAt: new Date(s1Start + 42_800).toISOString(), durationMs: 42_800, ticks: 2568, targetLocks: 17, droppedFrames: 0, readErrors: 0, signaturesOk: 3, signaturesTotal: 3, avgTickMs: 0.19, p95TickMs: 0.44,
      },
      logs: mkLogs(s1, s1Start, [
        [0, "lifecycle", "info", "Session started — Range 9 · Default @ 60 Hz, sink virtual", "preset preset_range9_default · build 1.0.0-sim"],
        [4, "signature", "ok", "Resolved 3/3 signatures in module 'range9.exe'", "sig_entity_list → 0x00007FF610005000 · sig_local_player → 0x00007FF610005100 · sig_view_matrix → 0x00007FF610006000"],
        [6, "chain", "ok", "Resolved entityList, localPlayer and viewMatrix chains", "range checks passed before every dereference"],
        [820, "target", "info", "Target #14 acquired — 96 px from crosshair, hp 78", "depth 612 · team 1"],
        [3860, "target", "info", "Target #7 acquired — 61 px from crosshair, hp 66", "depth 845 · team 1"],
        [7410, "target", "info", "Target #19 acquired — 138 px from crosshair, hp 92", "depth 1108 · team 1"],
        [13220, "target", "info", "Target #2 acquired — 58 px from crosshair, hp 71", "depth 934 · team 1"],
        [19870, "target", "info", "Target #14 acquired — 88 px from crosshair, hp 78", "depth 803 · team 1"],
        [26410, "target", "info", "Target #9 acquired — 121 px from crosshair, hp 55", "depth 1264 · team 1"],
        [33790, "target", "info", "Target #7 acquired — 73 px from crosshair, hp 66", "depth 691 · team 1"],
        [42700, "sink", "info", "Virtual sink flushed 1 842 deltas — no packet loss", "max step 28.0 px · 60 Hz"],
        [42800, "lifecycle", "ok", "Run stopped — 2568 ticks, 17 target locks, 42.8s uptime", null],
      ]),
    },
    {
      summary: {
        id: s2, presetId: "preset_onyx_long", presetName: "Onyx · Long range", gameId: "onyx", gameTitle: "Onyx Division", provider: "mem", sink: "sendinput", status: "failed",
        startedAt: new Date(s2Start).toISOString(), endedAt: new Date(s2Start + 9_640).toISOString(), durationMs: 9_640, ticks: 212, targetLocks: 0, droppedFrames: 2, readErrors: 3, signaturesOk: 2, signaturesTotal: 3, avgTickMs: 0.31, p95TickMs: 1.82,
      },
      logs: mkLogs(s2, s2Start, [
        [0, "lifecycle", "info", "Session started — Onyx · Long range @ 250 Hz, sink sendinput", "preset preset_onyx_long · build 3.1.0"],
        [3, "signature", "ok", "Resolved 'Entity list' (sig_entity_list) → 0x00007FF6A412A8C0", "1 match · disp -0x1A2F40"],
        [3, "signature", "ok", "Resolved 'Local player' (sig_local_player) → 0x00007FF6A412B4E0", "1 match · disp -0x1A2F20"],
        [4, "signature", "error", "signature 'View matrix' (sig_view_matrix) not found in module 'OnyxDivision.exe'", "pattern 48 8D 15 ?? ?? ?? ?? F3 0F 10 02 0F 28 C8 · build 3.1.0 · last known match was 0x38 bytes earlier"],
        [4, "chain", "error", "chain 'View matrix' aborted — signature sig_view_matrix is broken", "failing at resolve stage"],
        [5, "lifecycle", "error", "Preset binding failed — engine marked signature_broken; no aim ticks were produced", null],
        [90, "dropped_frame", "warn", "Frame budget exceeded — tick took 4.71 ms against a 4.00 ms budget", "tick 18"],
        [180, "read_error", "warn", "ReadProcessMemory failed at 0x0000000000000018 (8 bytes) — attempted dereference of a null pointer", "chain 'Entity list' step 2 · error 299"],
      ]),
    },
    {
      summary: {
        id: s3, presetId: "preset_kestrel_head", presetName: "Kestrel · Head / 1440p", gameId: "kestrel", gameTitle: "Kestrel Protocol", provider: "mem", sink: "sendinput", status: "completed",
        startedAt: new Date(s3Start).toISOString(), endedAt: new Date(s3Start + 186_400).toISOString(), durationMs: 186_400, ticks: 23_300, targetLocks: 41, droppedFrames: 3, readErrors: 0, signaturesOk: 3, signaturesTotal: 3, avgTickMs: 0.24, p95TickMs: 0.67,
      },
      logs: mkLogs(s3, s3Start, [
        [0, "lifecycle", "info", "Session started — Kestrel · Head / 1440p @ 125 Hz, sink sendinput", "preset preset_kestrel_head · build 2.4.1"],
        [6, "signature", "ok", "Resolved 3/3 signatures in module 'KestrelClient-Win64-Shipping.exe'", "sig_entity_list → 0x00007FF71C0A9F30 · sig_local_player → 0x00007FF71C0AB110 · sig_view_matrix → 0x00007FF71C0AC380"],
        [7, "chain", "ok", "Resolved entityList, localPlayer and viewMatrix chains", "+0x20 entity list · +0x40 local player"],
        [1200, "target", "info", "Target #118 acquired — 74 px from crosshair, hp 100", "depth 2 418 · team 1"],
        [9820, "dropped_frame", "warn", "Frame budget exceeded — tick took 5.02 ms against an 8.00 ms budget", "tick 1222 · OS scheduling jitter"],
        [51240, "target", "info", "Target #203 acquired — 52 px from crosshair, hp 87", "depth 1 902 · team 1"],
        [188400, "lifecycle", "ok", "Run stopped — 23 300 ticks, 41 target locks, 3 dropped frames", null],
      ]),
    },
  ];
}
