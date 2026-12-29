import { z } from "zod";

/* ------------------------------------------------------------------ */
/*  Primitives                                                         */
/* ------------------------------------------------------------------ */

export const ProviderSchema = z.enum(["cv", "mem", "hybrid"]);
export type Provider = z.infer<typeof ProviderSchema>;

export const PROVIDER_META: Record<Provider, { label: string; title: string; description: string }> = {
  cv: { label: "CV", title: "Computer vision", description: "ONNX detector only — the process is never opened." },
  mem: { label: "MEM", title: "Memory", description: "Signatures, pointer chains and ReadProcessMemory only." },
  hybrid: { label: "HYBRID", title: "Hybrid", description: "Memory entities gated by the ONNX detector." },
};

export const SinkKindSchema = z.enum(["sendinput", "sendinputAbsolute", "serial", "udp", "virtual", "hid", "angle"]);
export type SinkKind = z.infer<typeof SinkKindSchema>;

export const SINK_META: Record<SinkKind, { label: string; hint: string; portLabel: string; portPlaceholder: string }> = {
  sendinput: { label: "SendInput", hint: "Relative mouse moves through the Windows input queue.", portLabel: "—", portPlaceholder: "no port" },
  sendinputAbsolute: {
    label: "SendInput (absolute)",
    hint: "Moves the cursor to an absolute position (0..65535 normalised on the primary monitor).",
    portLabel: "—",
    portPlaceholder: "no port",
  },
  serial: { label: "Serial HID", hint: "6-byte reports written to a USB HID bridge on a COM port.", portLabel: "COM port", portPlaceholder: "COM3@115200" },
  udp: { label: "UDP", hint: "8-byte deltas (i32 dx, i32 dy) to a local relay.", portLabel: "Endpoint", portPlaceholder: "127.0.0.1:27015" },
  virtual: { label: "Virtual", hint: "Loopback sink for the simulated range — nothing leaves the app.", portLabel: "—", portPlaceholder: "no port" },
  hid: { label: "HID (stub)", hint: "Not implemented in this build: starting a run fails loudly with SinkUnavailable.", portLabel: "—", portPlaceholder: "no port" },
  angle: { label: "Angle", hint: "Patches camera yaw/pitch in target memory instead of moving the mouse.", portLabel: "—", portPlaceholder: "no port" },
};

export const SignatureKindSchema = z.enum(["direct", "rip32"]);
export type SignatureKind = z.infer<typeof SignatureKindSchema>;

export const ChainRoleSchema = z.enum(["entityList", "localPlayer", "viewMatrix", "custom"]);
export type ChainRole = z.infer<typeof ChainRoleSchema>;

export const ROLE_LABEL: Record<ChainRole, string> = {
  entityList: "Entity list",
  localPlayer: "Local player",
  viewMatrix: "View matrix",
  custom: "Custom",
};

/* ------------------------------------------------------------------ */
/*  AOB pattern helper (mirrors engine/pattern.rs)                      */
/* ------------------------------------------------------------------ */

const HEX_BYTE = /^[0-9a-fA-F]{2}$/;
const HEX_NIBBLE_LOW = /^\?[0-9a-fA-F]$/;
const HEX_NIBBLE_HIGH = /^[0-9a-fA-F]\?$/;
const WILDCARD = /^\?{1,2}$/;

export function tokenizeAob(pattern: string): string[] {
  return pattern.trim().split(/\s+/).filter(Boolean);
}

export function aobTokenError(pattern: string): string | null {
  const tokens = tokenizeAob(pattern);
  if (tokens.length === 0) return "Pattern is empty";
  for (let i = 0; i < tokens.length; i += 1) {
    const t = tokens[i] as string;
    if (!HEX_BYTE.test(t) && !WILDCARD.test(t) && !HEX_NIBBLE_LOW.test(t) && !HEX_NIBBLE_HIGH.test(t)) {
      return `Token ${i + 1} ("${t}") is not a hex byte or wildcard`;
    }
  }
  return null;
}

export const AobPatternSchema = z
  .string()
  .trim()
  .min(2, "Pattern is too short")
  .max(512, "Pattern is too long")
  .refine((value) => aobTokenError(value) === null, { message: "Pattern must be hex bytes (48 8B 05) with ?? wildcards" });

/* ------------------------------------------------------------------ */
/*  Preset                                                             */
/* ------------------------------------------------------------------ */

const Offset = z.number().int().min(-0x7fffffff).max(0x7fffffff);

export const SignatureDefSchema = z.object({
  id: z.string().regex(/^[a-z0-9_]{2,32}$/, "Use lowercase id (a-z, 0-9, _)"),
  label: z.string().trim().min(1, "Label is required").max(48),
  pattern: AobPatternSchema,
  kind: SignatureKindSchema,
  xrefOffset: z.number().int().min(0).max(509).nullable(),
  addend: Offset,
});
export type SignatureDef = z.infer<typeof SignatureDefSchema>;

export const ChainStepSchema = z.object({
  offset: Offset,
  deref: z.boolean(),
});
export type ChainStep = z.infer<typeof ChainStepSchema>;

export const PointerChainSchema = z.object({
  id: z.string().regex(/^[a-z0-9_-]{2,32}$/, "Use lowercase id (a-z, 0-9, -)"),
  role: ChainRoleSchema,
  label: z.string().trim().min(1, "Label is required").max(48),
  signatureId: z.string().min(1, "Pick a signature"),
  baseOffset: Offset,
  steps: z.array(ChainStepSchema).max(16, "At most 16 steps"),
  /** entityList only: byte offset from the list base to a u32 slot count. Absent = fixed layout.entityCount slots. */
  countOffset: Offset.optional(),
  /** entityList + countOffset only: cap for the count (1–4096). Absent = layout.entityCount. */
  maxSlots: z.number().int().min(1, "maxSlots must be at least 1").max(4096, "maxSlots is capped at 4096").optional(),
});
export type PointerChain = z.infer<typeof PointerChainSchema>;

export const LayoutSchema = z.object({
  stride: z.number().int().min(16, "Stride below 16 bytes is not addressable").max(65536),
  health: z.number().int().min(0).max(65535),
  team: z.number().int().min(0).max(65535),
  spotted: z.number().int().min(0).max(65535),
  bonematrix: z.number().int().min(0).max(65535),
  boneStride: z.number().int().min(4).max(512),
  entityCount: z.number().int().min(1).max(1024),
});
export type Layout = z.infer<typeof LayoutSchema>;

export const BoneDefSchema = z.object({
  name: z.string().regex(/^[a-z0-9_]{2,24}$/, "Use lowercase bone name"),
  index: z.number().int().min(0).max(255),
});
export type BoneDef = z.infer<typeof BoneDefSchema>;

export const AimConfigSchema = z.object({
  smoothing: z.number().min(0).max(0.98),
  deadzonePx: z.number().min(0).max(64),
  fovPx: z.number().min(10).max(960),
  maxStep: z.number().min(0.5).max(240),
  predictMs: z.number().min(0).max(250),
  bone: z.string().min(1, "Pick a target bone"),
  /** Vertical FOV in degrees for view-only matrices; absent = classic view-projection matrix. */
  fovYDeg: z.number().min(1).max(179).optional(),
});
export type AimConfig = z.infer<typeof AimConfigSchema>;

export const OutputConfigSchema = z.object({
  sink: SinkKindSchema,
  port: z.string().max(64),
  hz: z.number().int().min(30).max(1000),
});
export type OutputConfig = z.infer<typeof OutputConfigSchema>;

/** Camera-angle output offsets: byte offsets of the f32 yaw/pitch inside the local player struct. */
export const AngleConfigSchema = z.object({
  yawOffset: z.number(),
  pitchOffset: z.number(),
});
export type AngleConfig = z.infer<typeof AngleConfigSchema>;

export const HotkeyConfigSchema = z.object({
  toggle: z.string().trim().min(1).max(24),
  panic: z.string().trim().min(1).max(24),
  cycleBone: z.string().trim().min(1).max(24),
});
export type HotkeyConfig = z.infer<typeof HotkeyConfigSchema>;

/** Settings-level bindings: preset hotkeys plus hold-to-aim and overlay toggle. */
export const HotkeysSettingSchema = HotkeyConfigSchema.extend({
  /** Empty = aim continuously while running; e.g. "mouse5" = only while held. */
  holdAim: z.string().trim().max(24).default("mouse5"),
  /** Empty = overlay toggle disabled. */
  overlayToggle: z.string().trim().max(24).default("F9"),
});
export type HotkeysSetting = z.infer<typeof HotkeysSettingSchema>;

export const CURRENT_SCHEMA_VERSION = 1 as const;

export const PresetSchema = z
  .object({
    schemaVersion: z.literal(CURRENT_SCHEMA_VERSION),
    id: z.string().min(1),
    gameId: z.string().min(1),
    name: z.string().trim().min(1, "Preset name is required").max(64),
    game: z.string().min(1),
    build: z.string().trim().min(1, "Build is required").max(32),
    provider: ProviderSchema,
    process: z.string().trim().min(1, "Process is required").max(80),
    module: z.string().trim().min(1, "Module is required").max(80),
    sigset: z.array(SignatureDefSchema).max(16),
    chains: z.array(PointerChainSchema).max(16),
    layout: LayoutSchema,
    bones: z.array(BoneDefSchema).min(1, "Define at least one bone").max(32),
    aim: AimConfigSchema,
    output: OutputConfigSchema,
    /** Angle-write offsets; only valid when `output.sink` is `"angle"`. */
    angle: AngleConfigSchema.optional(),
    hotkeys: HotkeyConfigSchema,
    createdAt: z.string(),
    updatedAt: z.string(),
  })
  .superRefine((preset, ctx) => {
    const ids = new Set<string>();
    preset.sigset.forEach((sig, i) => {
      if (ids.has(sig.id)) {
        ctx.addIssue({ code: "custom", path: ["sigset", i, "id"], message: `Duplicate signature id "${sig.id}"` });
      }
      ids.add(sig.id);
      if (sig.kind === "rip32") {
        const len = tokenizeAob(sig.pattern).length;
        if (sig.xrefOffset === null) {
          ctx.addIssue({ code: "custom", path: ["sigset", i, "xrefOffset"], message: "RIP-relative signature needs a displacement offset" });
        } else if (sig.xrefOffset + 4 > len) {
          ctx.addIssue({
            code: "custom",
            path: ["sigset", i, "xrefOffset"],
            message: `Disp32 at ${sig.xrefOffset} overruns the ${len}-byte pattern`,
          });
        }
      }
    });
    const chainIds = new Set<string>();
    preset.chains.forEach((chain, i) => {
      if (chainIds.has(chain.id)) {
        ctx.addIssue({ code: "custom", path: ["chains", i, "id"], message: `Duplicate chain id "${chain.id}"` });
      }
      chainIds.add(chain.id);
      if (!ids.has(chain.signatureId)) {
        ctx.addIssue({ code: "custom", path: ["chains", i, "signatureId"], message: `Signature "${chain.signatureId}" is not in this sigset` });
      }
      const dynamicFields = chain.countOffset !== undefined || chain.maxSlots !== undefined;
      if (dynamicFields && chain.role !== "entityList") {
        ctx.addIssue({ code: "custom", path: ["chains", i, "countOffset"], message: "Only the entityList chain can set countOffset/maxSlots" });
      }
      if (chain.countOffset === undefined && chain.maxSlots !== undefined) {
        ctx.addIssue({ code: "custom", path: ["chains", i, "maxSlots"], message: "maxSlots requires countOffset" });
      }
    });
    const roleSet = new Set(preset.chains.map((c) => c.role));
    if (preset.provider !== "cv") {
      (["entityList", "localPlayer", "viewMatrix"] as const).forEach((role) => {
        if (!roleSet.has(role)) {
          ctx.addIssue({ code: "custom", path: ["chains"], message: `Memory provider needs a "${role}" chain` });
        }
      });
    }
    if (!preset.bones.some((b) => b.name === preset.aim.bone)) {
      ctx.addIssue({ code: "custom", path: ["aim", "bone"], message: `Bone "${preset.aim.bone}" is not defined` });
    }
    if (preset.angle !== undefined && preset.output.sink !== "angle") {
      ctx.addIssue({ code: "custom", path: ["angle"], message: "angle is only valid when output.sink is \"angle\"" });
    }
    if (preset.output.sink !== "virtual") {
      const port = preset.output.port.trim();
      if (preset.output.sink === "serial" && !/^COM\d+(@\d+)?$/i.test(port)) {
        ctx.addIssue({ code: "custom", path: ["output", "port"], message: "Serial sink needs a COM port (e.g. COM3@115200)" });
      }
      if (preset.output.sink === "udp" && !/^[A-Za-z0-9.\-]+:\d{1,5}$/.test(port)) {
        ctx.addIssue({ code: "custom", path: ["output", "port"], message: "UDP sink needs host:port (e.g. 127.0.0.1:27015)" });
      }
    }
  });

export type Preset = z.infer<typeof PresetSchema>;

/** Validation that returns field-keyed errors for inline UI display. */
export function validatePreset(preset: Preset): { ok: true } | { ok: false; issues: { path: string; message: string }[] } {
  const parsed = PresetSchema.safeParse(preset);
  if (parsed.success) return { ok: true };
  return {
    ok: false,
    issues: parsed.error.issues.map((issue) => ({
      path: issue.path.map(String).join("."),
      message: issue.message,
    })),
  };
}

/* ------------------------------------------------------------------ */
/*  Preset migration (schema bump handling)                            */
/* ------------------------------------------------------------------ */

/**
 * v0 → v1.
 * v0 stored `sigset` as `{ name: pattern }` and `chains` as raw offset arrays
 * (`[[0, 0x1a0, 0x18]]`, deref implied between hops).
 */
export function migratePreset(input: unknown): Preset {
  const raw = input as Record<string, unknown>;
  const version = typeof raw.schemaVersion === "number" ? raw.schemaVersion : 0;
  if (version > CURRENT_SCHEMA_VERSION) {
    throw new Error(`Preset was written by a newer build (schema v${version}); this build understands v${CURRENT_SCHEMA_VERSION}`);
  }
  if (version === CURRENT_SCHEMA_VERSION) {
    return PresetSchema.parse(raw);
  }

  const now = new Date().toISOString();
  const legacySigs = (raw.sigset ?? {}) as Record<string, string>;
  const sigIds = Object.keys(legacySigs);
  const sigIdFor = (name: string) => (sigIds.includes(name) ? name : sigIds[0] ?? "sig_legacy");
  const sigset: SignatureDef[] = Object.entries(legacySigs).map(([id, pattern]) => ({
    id,
    label: id.replace(/_/g, " "),
    pattern,
    kind: "direct",
    xrefOffset: null,
    addend: 0,
  }));
  const legacyChains = (raw.chains ?? {}) as Record<string, { sig?: string; offsets?: number[] } | number[]>;
  const chains: PointerChain[] = Object.entries(legacyChains).map(([role, value]) => {
    const offsets = Array.isArray(value) ? value : (value.offsets ?? []);
    const sig = Array.isArray(value) ? sigIdFor("") : sigIdFor(value.sig ?? "");
    const snake = role.replace(/([a-z0-9])([A-Z])/g, "$1_$2").toLowerCase();
    return {
      id: snake.replace(/[^a-z0-9_-]/g, "_").slice(0, 32),
      role: role === "entityList" || role === "localPlayer" || role === "viewMatrix" ? role : "custom",
      label: role.replace(/([A-Z])/g, " $1").replace(/^./, (c) => c.toUpperCase()),
      signatureId: sig,
      baseOffset: 0,
      steps: offsets.map((offset, i) => ({ offset, deref: i < offsets.length - 1 })),
    };
  });
  const legacyAim = (raw.aim ?? {}) as Partial<AimConfig>;
  const legacyLayout = (raw.layout ?? {}) as Partial<Layout>;
  const candidate = {
    schemaVersion: CURRENT_SCHEMA_VERSION,
    id: String(raw.id ?? `preset_${Date.now()}`),
    gameId: String(raw.gameId ?? raw.game ?? "unknown"),
    name: String(raw.name ?? "Migrated preset"),
    game: String(raw.game ?? "Unknown"),
    build: String(raw.build ?? "0.0.0"),
    provider: (raw.provider as Provider | undefined) ?? "mem",
    process: String(raw.process ?? ""),
    module: String(raw.module ?? raw.process ?? ""),
    sigset,
    chains,
    layout: {
      stride: legacyLayout.stride ?? 0x100,
      health: legacyLayout.health ?? 0,
      team: legacyLayout.team ?? 4,
      spotted: legacyLayout.spotted ?? 8,
      bonematrix: legacyLayout.bonematrix ?? 16,
      boneStride: legacyLayout.boneStride ?? 48,
      entityCount: legacyLayout.entityCount ?? 32,
    },
    bones: (raw.bones as BoneDef[] | undefined) ?? [{ name: "head", index: 6 }],
    aim: { smoothing: 0.35, deadzonePx: 3, fovPx: 240, maxStep: 28, predictMs: 40, ...legacyAim, bone: legacyAim.bone ?? "head" },
    output: (raw.output as OutputConfig | undefined) ?? { sink: "sendinput", port: "", hz: 60 },
    hotkeys: (raw.hotkeys as HotkeyConfig | undefined) ?? { toggle: "F6", panic: "F8", cycleBone: "F7" },
    createdAt: String(raw.createdAt ?? now),
    updatedAt: String(raw.updatedAt ?? now),
  };
  return PresetSchema.parse(candidate);
}

/* ------------------------------------------------------------------ */
/*  Catalog                                                            */
/* ------------------------------------------------------------------ */

export const HealthSchema = z.enum(["ok", "degraded", "broken", "unknown"]);
export type Health = z.infer<typeof HealthSchema>;

export const CoverKeySchema = z.enum(["kestrel", "hollow", "onyx", "nightfall", "steel", "range9"]);
export type CoverKey = z.infer<typeof CoverKeySchema>;

export const CatalogEntrySchema = z.object({
  id: z.string(),
  title: z.string(),
  subtitle: z.string(),
  studio: z.string(),
  year: z.number().int(),
  process: z.string(),
  module: z.string(),
  mode: ProviderSchema,
  anticheat: z.string(),
  build: z.string(),
  cover: CoverKeySchema,
  tags: z.array(z.string()),
  signatureHealth: HealthSchema,
  signatureNote: z.string().nullable(),
  lastVerifiedAt: z.string().nullable(),
  presetCount: z.number().int(),
  simulated: z.boolean(),
});
export type CatalogEntry = z.infer<typeof CatalogEntrySchema>;

export const SignatureStatusSchema = z.object({
  id: z.string(),
  label: z.string(),
  ok: z.boolean(),
  addressHex: z.string().nullable(),
  matchCount: z.number().int(),
  matchAddressHex: z.string().nullable(),
  disp: z.number().int().nullable(),
  error: z.string().nullable(),
});
export type SignatureStatus = z.infer<typeof SignatureStatusSchema>;

export const ChainStatusSchema = z.object({
  id: z.string(),
  label: z.string(),
  role: ChainRoleSchema,
  ok: z.boolean(),
  addressHex: z.string().nullable(),
  hopsHex: z.array(z.string()),
  error: z.string().nullable(),
});
export type ChainStatus = z.infer<typeof ChainStatusSchema>;

export const VerifyReportSchema = z.object({
  ok: z.boolean(),
  tookMs: z.number(),
  skippedMemory: z.boolean(),
  note: z.string().nullable(),
  process: z.object({
    found: z.boolean(),
    pid: z.number().int().nullable(),
    name: z.string(),
    simulated: z.boolean(),
  }),
  module: z.object({
    found: z.boolean(),
    name: z.string(),
    baseHex: z.string().nullable(),
    size: z.number().int().nullable(),
  }),
  signatures: z.array(SignatureStatusSchema),
  chains: z.array(ChainStatusSchema),
  firstFault: z.string().nullable(),
  warnings: z.array(z.string()).default([]),
});
export type VerifyReport = z.infer<typeof VerifyReportSchema>;

/* ------------------------------------------------------------------ */
/*  Engine status + telemetry                                          */
/* ------------------------------------------------------------------ */

export const EngineStatusKindSchema = z.enum([
  "idle",
  "searching",
  "connected",
  "signature_broken",
  "game_not_found",
  "model_missing",
  "error",
]);
export type EngineStatusKind = z.infer<typeof EngineStatusKindSchema>;

export const EngineStatusSchema = z.object({
  kind: EngineStatusKindSchema,
  message: z.string().nullable(),
  gameId: z.string().nullable(),
  presetId: z.string().nullable(),
  processName: z.string().nullable(),
  processFound: z.boolean(),
  simulated: z.boolean(),
  pid: z.number().int().nullable(),
  sessionId: z.string().nullable(),
  running: z.boolean(),
  signaturesOk: z.number().int(),
  signaturesTotal: z.number().int(),
  since: z.string(),
});
export type EngineStatus = z.infer<typeof EngineStatusSchema>;

export const TargetViewSchema = z.object({
  index: z.number().int(),
  x: z.number(),
  y: z.number(),
  depth: z.number(),
  health: z.number().int(),
  team: z.number().int(),
  enemy: z.boolean(),
  visible: z.boolean(),
  inFov: z.boolean(),
  distancePx: z.number(),
  /** Head-to-feet overlay box relative to the screen centre; absent when unavailable. */
  box: z
    .object({
      left: z.number(),
      top: z.number(),
      right: z.number(),
      bottom: z.number(),
    })
    .optional(),
});
export type TargetView = z.infer<typeof TargetViewSchema>;

export const EngineTelemetrySchema = z.object({
  ts: z.number(),
  sessionId: z.string().nullable(),
  presetId: z.string().nullable(),
  gameId: z.string().nullable(),
  running: z.boolean(),
  status: EngineStatusKindSchema,
  tick: z.number().int(),
  tickHz: z.number(),
  tickMs: z.number(),
  p95TickMs: z.number(),
  fps: z.number(),
  uptimeMs: z.number(),
  targets: z.array(TargetViewSchema),
  targetIndex: z.number().int().nullable(),
  moveDx: z.number(),
  moveDy: z.number(),
  crosshair: z.object({ x: z.number(), y: z.number() }),
  droppedFrames: z.number().int(),
  readErrors: z.number().int(),
  signaturesOk: z.number().int(),
  signaturesTotal: z.number().int(),
  sentPackets: z.number().int(),
  sample: z.array(z.number()),
});
export type EngineTelemetry = z.infer<typeof EngineTelemetrySchema>;

export const EMPTY_TELEMETRY: EngineTelemetry = {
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

/* ------------------------------------------------------------------ */
/*  Sessions                                                           */
/* ------------------------------------------------------------------ */

export const SessionStatusSchema = z.enum(["running", "completed", "failed", "aborted"]);
export type SessionStatus = z.infer<typeof SessionStatusSchema>;

export interface SessionSummary {
  id: string;
  presetId: string;
  presetName: string;
  gameId: string;
  gameTitle: string;
  provider: Provider;
  sink: SinkKind;
  status: SessionStatus;
  startedAt: string;
  endedAt: string | null;
  durationMs: number;
  ticks: number;
  targetLocks: number;
  droppedFrames: number;
  readErrors: number;
  signaturesOk: number;
  signaturesTotal: number;
  avgTickMs: number;
  p95TickMs: number;
}

export const LOG_KINDS = ["signature", "chain", "read_error", "dropped_frame", "lifecycle", "target", "sink", "system"] as const;
export type LogKind = (typeof LOG_KINDS)[number];

export const LOG_KIND_LABEL: Record<LogKind, string> = {
  signature: "Signature",
  chain: "Chain",
  read_error: "Read error",
  dropped_frame: "Dropped frame",
  lifecycle: "Lifecycle",
  target: "Target",
  sink: "Sink",
  system: "System",
};

export const LogLevelSchema = z.enum(["info", "ok", "warn", "error"]);
export type LogLevel = z.infer<typeof LogLevelSchema>;

export interface SessionLogEntry {
  id: number;
  sessionId: string;
  ts: string;
  kind: LogKind;
  level: LogLevel;
  message: string;
  detail: string | null;
}

export interface SessionDetail extends SessionSummary {
  logs: SessionLogEntry[];
}

export interface LogLineEvent {
  sessionId: string;
  entry: SessionLogEntry;
}

/* ------------------------------------------------------------------ */
/*  Settings                                                           */
/* ------------------------------------------------------------------ */

/** User aim tuning applied over any field map (the four sliders in the Ajustes block). */
export const AimTuningSchema = z.object({
  smoothing: z.number().min(0).max(0.9).default(0.35),
  fovPx: z.number().min(20).max(960).default(300),
  maxStep: z.number().min(1).max(120).default(40),
  predictMs: z.number().min(0).max(120).default(30),
});
export type AimTuning = z.infer<typeof AimTuningSchema>;

export const DEFAULT_AIM_TUNING: AimTuning = { smoothing: 0.35, fovPx: 300, maxStep: 40, predictMs: 30 };

export const SettingsSchema = z.object({
  schemaVersion: z.literal(1),
  firstRunDone: z.boolean(),
  onboardedAt: z.string().nullable(),
  activeGameId: z.string().nullable(),
  activePresetId: z.string().nullable(),
  reduceMotion: z.enum(["system", "on", "off"]),
  density: z.enum(["comfortable", "compact"]),
  showHotkeyHints: z.boolean(),
  globalHotkeysEnabled: z.boolean(),
  hotkeys: HotkeysSettingSchema,
  defaultSink: SinkKindSchema,
  defaultPort: z.string().max(64),
  defaultHz: z.number().int().min(30).max(1000),
  cvModelPath: z.string().max(260),
  cvConfidence: z.number().min(0.05).max(0.95),
  sessionRetention: z.number().int().min(0).max(500),
  /** UI language. pt-BR is the default; en is the fallback dictionary. */
  language: z.enum(["pt-BR", "en"]).default("pt-BR"),
  /** Start hidden in the tray; the window opens from the tray icon. */
  startMinimized: z.boolean().default(false),
  /** Manifest URL used by the Apply screen; empty = bundled catalog. */
  manifestUrl: z.string().default(""),
  /** Global aim tuning sliders; defaults keep older settings files parseable. */
  aimTuning: AimTuningSchema.default(DEFAULT_AIM_TUNING),
});
export type Settings = z.infer<typeof SettingsSchema>;

export const DEFAULT_SETTINGS: Settings = {
  schemaVersion: 1,
  firstRunDone: false,
  onboardedAt: null,
  activeGameId: null,
  activePresetId: null,
  reduceMotion: "system",
  density: "comfortable",
  showHotkeyHints: true,
  globalHotkeysEnabled: true,
  hotkeys: { toggle: "F6", panic: "F8", cycleBone: "F7", holdAim: "mouse5", overlayToggle: "F9" },
  defaultSink: "sendinput",
  defaultPort: "",
  defaultHz: 125,
  cvModelPath: "",
  cvConfidence: 0.45,
  sessionRetention: 50,
  language: "pt-BR",
  startMinimized: false,
  manifestUrl: "",
  aimTuning: { ...DEFAULT_AIM_TUNING },
};

/* ------------------------------------------------------------------ */
/*  Dev tools                                                          */
/* ------------------------------------------------------------------ */

export const ValueTypeSchema = z.enum(["i32", "u32", "i64", "f32", "f64"]);
export type ValueType = z.infer<typeof ValueTypeSchema>;

export const CompareSchema = z.enum(["exact", "changed", "unchanged", "increased", "decreased"]);
export type Compare = z.infer<typeof CompareSchema>;

export interface ProcessOption {
  pid: number;
  name: string;
  exe: string;
  simulated: boolean;
  note: string | null;
}

export interface ModuleOption {
  name: string;
  path: string;
  baseHex: string;
  size: number;
}

export interface ScanSession {
  handleId: string;
  count: number;
  truncated: boolean;
  tookMs: number;
  scannedBytes: number;
  totalBytes: number;
  scannedRegions: number;
  previousCount: number;
}

export interface ScanRow {
  addressHex: string;
  previous: string;
  current: string;
}

export interface SignatureTestRequest {
  process: string;
  module: string;
  pattern: string;
  kind: SignatureKind;
  xrefOffset: number | null;
  addend: number;
}

export interface SignatureMatchView {
  matchAddressHex: string;
  offsetHex: string;
  resolvedHex: string | null;
  disp: number | null;
  previewHex: string;
}

export interface SignatureTestResult {
  ok: boolean;
  matchCount: number;
  shown: number;
  matches: SignatureMatchView[];
  confidence: number;
  tookMs: number;
  resolvedHex: string | null;
  error: string | null;
  warnings: string[];
}

export interface PointerScanRequest {
  process: string;
  targetHex: string;
  maxDepth: number;
  maxOffset: number;
  module: string;
}

export interface PointerHitView {
  baseHex: string;
  offsets: number[];
  expression: string;
}

export interface PointerScanResult {
  ok: boolean;
  hits: PointerHitView[];
  levels: number;
  tookMs: number;
  error: string | null;
}

export interface EntityView {
  index: number;
  addressHex: string;
  health: number;
  team: number;
  spotted: boolean;
  enemy: boolean;
  visible: boolean;
  bonePointerHex: string;
  world: [number, number, number] | null;
  screenX: number | null;
  screenY: number | null;
  distancePx: number | null;
  inFov: boolean;
  target: boolean;
  rawHex: string;
}

export interface StructInspectResult {
  ok: boolean;
  entities: EntityView[];
  localTeam: number | null;
  entityListHex: string | null;
  viewMatrixHex: string | null;
  tookMs: number;
  error: string | null;
  fromEngine: boolean;
}

export interface MemoryPeekResult {
  ok: boolean;
  addressHex: string;
  bytesHex: string;
  ascii: string;
  region: { baseHex: string; size: number; readable: boolean; writable: boolean; executable: boolean; kind: string } | null;
  error: string | null;
}

/* ------------------------------------------------------------------ */
/*  App-level IPC payloads                                             */
/* ------------------------------------------------------------------ */

export interface AppInfo {
  name: string;
  version: string;
  runtimeVersion: string;
  platform: string;
  dbPath: string;
  dataDir: string;
  environment: "electron" | "web-preview";
  simulatedAvailable: boolean;
}

export interface Bootstrap {
  info: AppInfo;
  catalog: CatalogEntry[];
  presets: Preset[];
  sessions: SessionSummary[];
  settings: Settings;
  engine: EngineStatus;
  processes: ProcessOption[];
}

export interface AttachResult {
  ok: boolean;
  status: EngineStatus;
  verify: VerifyReport | null;
}

export interface RunResult {
  ok: boolean;
  status: EngineStatus;
  session: SessionSummary | null;
  error: string | null;
}

export interface DiffEntry {
  path: string;
  before: string;
  after: string;
}

export interface PresetSaveResult {
  preset: Preset;
  created: boolean;
  diff: DiffEntry[];
}

export interface AddGameRequest {
  name: string;
  process: string;
  module: string;
  provider: Provider;
  /** Detected/auto-filled build label; omitted → backend default "1.0.0". */
  build?: string;
}

export interface AddGameResult {
  catalog: CatalogEntry;
  preset: Preset;
}

export interface PresetImportResult {
  preset: Preset;
  catalog: CatalogEntry;
  catalogCreated: boolean;
}

export interface ExportResult {
  path: string;
  bytes: number;
}

/* ------------------------------------------------------------------ */
/*  Runtime type guards for the IPC boundary                           */
/* ------------------------------------------------------------------ */

export function parseCatalogEntry(input: unknown): CatalogEntry {
  return CatalogEntrySchema.parse(input);
}

export function parseTelemetry(input: unknown): EngineTelemetry {
  return EngineTelemetrySchema.parse(input);
}

export function parseVerifyReport(input: unknown): VerifyReport {
  return VerifyReportSchema.parse(input);
}

export function parseEngineStatus(input: unknown): EngineStatus {
  return EngineStatusSchema.parse(input);
}

/* ------------------------------------------------------------------ */
/*  Live entity stream (engine://entities)                              */
/* ------------------------------------------------------------------ */

export const ScreenBoxSchema = z.object({
  left: z.number(),
  top: z.number(),
  right: z.number(),
  bottom: z.number(),
});
export type ScreenBox = z.infer<typeof ScreenBoxSchema>;

export const EntityRowSchema = z.object({
  // u64 address as a JS number — precision may be lost above 2^53; display as-is.
  id: z.number(),
  team: z.number(),
  health: z.number(),
  worldPos: z.tuple([z.number(), z.number(), z.number()]),
  screenBox: ScreenBoxSchema.nullable(),
  distance: z.number(),
  ally: z.boolean(),
});
export type EntityRow = z.infer<typeof EntityRowSchema>;

export const EntitySnapshotSchema = z.object({
  seq: z.number(),
  gameId: z.string(),
  presetId: z.string(),
  status: z.enum(["ok", "frozen", "closed"]),
  frozenHop: z.string().nullable(),
  entities: z.array(EntityRowSchema),
});
export type EntitySnapshot = z.infer<typeof EntitySnapshotSchema>;

export function parseEntitySnapshot(input: unknown): EntitySnapshot {
  return EntitySnapshotSchema.parse(input);
}

export function parseSettings(input: unknown): Settings {
  return SettingsSchema.parse(input);
}
