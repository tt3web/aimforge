import type {
  AddGameRequest,
  AddGameResult,
  AppInfo,
  AttachResult,
  Bootstrap,
  CatalogEntry,
  EngineStatus,
  EngineTelemetry,
  EntitySnapshot,
  ExportResult,
  ModuleOption,
  PointerScanRequest,
  PointerScanResult,
  Preset,
  PresetImportResult,
  PresetSaveResult,
  ProcessOption,
  RunResult,
  ScanRow,
  ScanSession,
  SessionDetail,
  SessionSummary,
  Settings,
  SignatureTestRequest,
  SignatureTestResult,
  StructInspectResult,
  VerifyReport,
} from "@/schemas";
import {
  parseCatalogEntry,
  parseEngineStatus,
  parseEntitySnapshot,
  parseSettings,
  parseTelemetry,
  parseVerifyReport,
} from "@/schemas";
import { desktopBridge, isDesktopRuntime } from "./bridge";
import { setLanguage } from "@/i18n";

export { isDesktopRuntime };
export type { EntityRow, EntitySnapshot, ScreenBox } from "@/schemas";

/** Parses settings and applies the UI language before anything renders. */
function parseSettingsWithLanguage(raw: unknown): Settings {
  const settings = parseSettings(raw);
  setLanguage(settings.language);
  return settings;
}

interface ScanStartRequest {
  process: string;
  valueType: "i32" | "u32" | "i64" | "f32" | "f64";
  value: string;
  alignment: 1 | 2 | 4 | 8;
  writableOnly: boolean;
  maxResults: number;
}

interface ScanNextRequest {
  handleId: string;
  compare: "exact" | "changed" | "unchanged" | "increased" | "decreased";
  value: string | null;
}

export interface HotkeyAction {
  action: "toggle" | "panic" | "cycle_bone" | "overlay_toggle" | "hold_aim_down" | "hold_aim_up";
}

/* ------------------------------------------------------------------ */
/*  Apply screen RPC payloads                                          */
/* ------------------------------------------------------------------ */

export type ApplyState = "green" | "yellow" | "red";

export interface ApplyGame {
  gameId: string;
}

export interface ApplyOverview {
  manifestUrl: string;
  tuning: { smoothing: number; fovPx: number; maxStep: number; predictMs: number };
  hz: number;
  hotkeys: { toggle: string; holdAim: string; panic: string };
  games: Array<{ gameId: string; title: string; process: string; state: ApplyState; detail: string }>;
}

export interface ApplyResult {
  gameId: string;
  state: ApplyState;
  message: string;
  source: "manifest" | "cache" | "dump" | null;
  engine: string | null;
  moduleHash: string | null;
  presetId: string | null;
  running: boolean;
}

export interface EngineSubscriptions {
  onTelemetry?: (telemetry: EngineTelemetry) => void;
  onStatus?: (status: EngineStatus) => void;
  onEntities?: (snapshot: EntitySnapshot) => void;
  onLog?: (sessionId: string, entry: SessionDetail["logs"][number]) => void;
  onHotkey?: (hotkey: HotkeyAction) => void;
}

type Subscriptions = EngineSubscriptions;

interface MockBridge {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
  subscribe(handlers: Subscriptions): () => void;
}

let mockBridge: MockBridge | null = null;

async function getMock(): Promise<MockBridge> {
  if (!mockBridge) {
    const mod = await import("./mock");
    mockBridge = mod.createMockBridge();
  }
  return mockBridge;
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (desktopBridge) {
    return desktopBridge.invoke<T>(command, args);
  }
  const mock = await getMock();
  return mock.invoke<T>(command, args);
}

/** Read the Apply screen overview (`apply_overview` params {}). */
export async function invokeOverview(): Promise<ApplyOverview> {
  return call<ApplyOverview>("apply_overview", {});
}

/** Apply the engine to one game (`apply_game` params { gameId }). Accepts a raw game id or the typed request. */
export async function invokeApplyGame(game: string | ApplyGame): Promise<ApplyResult> {
  const gameId = typeof game === "string" ? game : game.gameId;
  return call<ApplyResult>("apply_game", { gameId });
}

/* ------------------------------------------------------------------ */
/*  Typed command surface                                              */
/* ------------------------------------------------------------------ */

export const api = {
  async bootstrap(): Promise<Bootstrap> {
    const b = await call<Bootstrap>("bootstrap");
    return {
      ...b,
      catalog: b.catalog.map(parseCatalogEntry),
      settings: parseSettingsWithLanguage(b.settings),
      engine: parseEngineStatus(b.engine),
    };
  },
  async appInfo(): Promise<AppInfo> {
    return call<AppInfo>("app_info");
  },
  invokeOverview,
  invokeApplyGame,
  async catalogList(): Promise<CatalogEntry[]> {
    return (await call<unknown[]>("catalog_list")).map(parseCatalogEntry);
  },
  async presetList(): Promise<Preset[]> {
    return call<Preset[]>("preset_list");
  },
  async presetSave(preset: Preset): Promise<PresetSaveResult> {
    return call<PresetSaveResult>("preset_save", { preset });
  },
  async catalogAddGame(request: AddGameRequest): Promise<AddGameResult> {
    const res = await call<AddGameResult>("catalog_add_game", { request });
    return { catalog: parseCatalogEntry(res.catalog), preset: res.preset };
  },
  async presetImport(preset: Preset): Promise<PresetImportResult> {
    const res = await call<PresetImportResult>("preset_import", { preset });
    return { preset: res.preset, catalog: parseCatalogEntry(res.catalog), catalogCreated: res.catalogCreated };
  },
  async presetDuplicate(id: string): Promise<Preset> {
    return call<Preset>("preset_duplicate", { id });
  },
  async presetDelete(id: string): Promise<boolean> {
    return call<boolean>("preset_delete", { id });
  },
  async presetVerify(preset: Preset): Promise<VerifyReport> {
    return parseVerifyReport(await call<unknown>("preset_verify", { preset }));
  },
  async attachGame(gameId: string): Promise<AttachResult> {
    const res = await call<AttachResult>("attach_game", { gameId });
    return { ...res, status: parseEngineStatus(res.status), verify: res.verify ? parseVerifyReport(res.verify) : null };
  },
  async detachGame(): Promise<AttachResult> {
    const res = await call<AttachResult>("detach_game");
    return { ...res, status: parseEngineStatus(res.status), verify: res.verify ? parseVerifyReport(res.verify) : null };
  },
  async engineStart(presetId: string): Promise<RunResult> {
    const res = await call<RunResult>("engine_start", { presetId });
    return { ...res, status: parseEngineStatus(res.status) };
  },
  async engineStop(): Promise<RunResult> {
    const res = await call<RunResult>("engine_stop");
    return { ...res, status: parseEngineStatus(res.status) };
  },
  async engineStatus(): Promise<EngineStatus> {
    return parseEngineStatus(await call<unknown>("engine_status"));
  },
  async engineTelemetry(): Promise<EngineTelemetry> {
    return parseTelemetry(await call<unknown>("engine_telemetry"));
  },
  async processList(): Promise<ProcessOption[]> {
    return call<ProcessOption[]>("process_list");
  },
  async moduleList(pid: number, processName: string): Promise<ModuleOption[]> {
    return call<ModuleOption[]>("module_list", { pid, processName });
  },
  async signatureTest(request: SignatureTestRequest): Promise<SignatureTestResult> {
    return call<SignatureTestResult>("signature_test", { request });
  },
  async valueScanStart(request: ScanStartRequest): Promise<ScanSession> {
    return call<ScanSession>("value_scan_start", { request });
  },
  async valueScanNext(request: ScanNextRequest): Promise<ScanSession> {
    return call<ScanSession>("value_scan_next", { request });
  },
  async valueScanRows(handleId: string, offset: number, limit: number): Promise<ScanRow[]> {
    return call<ScanRow[]>("value_scan_rows", { handleId, offset, limit });
  },
  async valueScanClose(handleId: string): Promise<boolean> {
    return call<boolean>("value_scan_close", { handleId });
  },
  async pointerScan(request: PointerScanRequest): Promise<PointerScanResult> {
    return call<PointerScanResult>("pointer_scan", { request });
  },
  async structInspect(preset: Preset): Promise<StructInspectResult> {
    return call<StructInspectResult>("struct_inspect", { preset });
  },
  async memoryPeek(process: string, addressHex: string, length: number): Promise<import("@/schemas").MemoryPeekResult> {
    return call<import("@/schemas").MemoryPeekResult>("memory_peek", { processName: process, addressHex, length });
  },
  async sessionList(): Promise<SessionSummary[]> {
    return call<SessionSummary[]>("session_list");
  },
  async sessionGet(id: string): Promise<SessionDetail | null> {
    return call<SessionDetail | null>("session_get", { id });
  },
  async settingsGet(): Promise<Settings> {
    return parseSettingsWithLanguage(await call<unknown>("settings_get"));
  },
  async settingsSet(settings: Settings): Promise<Settings> {
    return parseSettingsWithLanguage(await call<unknown>("settings_set", { settings }));
  },
  async exportPreset(presetId: string): Promise<ExportResult> {
    return call<ExportResult>("export_preset", { presetId });
  },
  async exportSession(sessionId: string): Promise<ExportResult> {
    return call<ExportResult>("export_session", { sessionId });
  },
  async resetDemoData(): Promise<Bootstrap> {
    const b = await call<Bootstrap>("reset_demo_data");
    return { ...b, settings: parseSettingsWithLanguage(b.settings), engine: parseEngineStatus(b.engine) };
  },

  /** Toggles the transparent click-through overlay window. Returns false outside the desktop shell. */
  async overlayToggle(): Promise<boolean> {
    if (!desktopBridge?.overlay) return false;
    return desktopBridge.overlay.toggle();
  },
  async overlayState(): Promise<boolean> {
    if (!desktopBridge?.overlay) return false;
    return desktopBridge.overlay.state();
  },

  /** Subscribe to engine events. Returns an unsubscribe function. */
  async subscribe(handlers: Subscriptions): Promise<() => void> {
    if (!desktopBridge) {
      const mock = await getMock();
      return mock.subscribe(handlers);
    }
    return desktopBridge.onEvent(({ name, payload }) => {
      try {
        if (name === "engine://telemetry" && handlers.onTelemetry) {
          handlers.onTelemetry(parseTelemetry(payload));
        } else if (name === "engine://status" && handlers.onStatus) {
          handlers.onStatus(parseEngineStatus(payload));
        } else if (name === "engine://entities" && handlers.onEntities) {
          handlers.onEntities(parseEntitySnapshot(payload));
        } else if (name === "engine://log" && handlers.onLog) {
          const data = payload as { sessionId: string; entry: SessionDetail["logs"][number] };
          handlers.onLog(data.sessionId, data.entry);
        } else if (name === "hotkey://action" && handlers.onHotkey) {
          handlers.onHotkey(payload as HotkeyAction);
        } else if (name === "core://exit") {
          console.error("aimforge-core exited", payload);
        }
      } catch (error) {
        console.error(`Invalid payload for core event '${name}'`, error);
      }
    });
  },
};
