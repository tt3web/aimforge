/**
 * Desktop bridge exposed by electron/preload.cjs as `window.aimforge`.
 * In the browser preview (no preload) `desktopBridge` is null and the app
 * falls back to the in-memory mock in `src/lib/mock.ts`.
 */

export interface CoreEvent {
  name: string;
  payload: unknown;
}

export type WindowAction = "minimize" | "toggleMaximize" | "close";

export interface AimforgeBridge {
  /** JSON-RPC call into aimforge-core; rejects with the core's error string. */
  invoke<T>(method: string, params?: Record<string, unknown>): Promise<T>;
  /** Subscribe to core push events (telemetry, status, log, hotkey). Returns an unsubscribe fn. */
  onEvent(handler: (event: CoreEvent) => void): () => void;
  window: Record<WindowAction, () => void>;
  /** Click-through overlay window; each call resolves to the current visibility. */
  overlay?: {
    toggle(): Promise<boolean>;
    show(): Promise<boolean>;
    hide(): Promise<boolean>;
    state(): Promise<boolean>;
  };
}

declare global {
  interface Window {
    aimforge?: AimforgeBridge;
  }
}

function detectBridge(): AimforgeBridge | null {
  if (typeof window === "undefined") return null;
  const candidate = window.aimforge;
  if (
    !candidate ||
    typeof candidate.invoke !== "function" ||
    typeof candidate.onEvent !== "function" ||
    typeof candidate.window?.minimize !== "function"
  ) {
    return null;
  }
  return candidate;
}

/** The live preload bridge, or null when running in a plain browser. */
export const desktopBridge: AimforgeBridge | null = detectBridge();

/** True inside the Electron shell (real backend), false in the browser preview. */
export const isDesktopRuntime = desktopBridge !== null;

/** Runs a frameless-window action. Returns false when no desktop bridge exists. */
export function runWindowAction(action: WindowAction): boolean {
  if (!desktopBridge) return false;
  desktopBridge.window[action]();
  return true;
}
