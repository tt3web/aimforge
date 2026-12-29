import { create } from "zustand";

export type Route = "apply" | "catalog" | "radar" | "presets" | "devtools" | "sessions" | "settings";

export const ROUTES: Route[] = ["apply", "catalog", "radar", "presets", "devtools", "sessions", "settings"];

/** One-shot hand-off to Dev Tools: select this process/preset and focus the attach picker. */
export interface DevToolsFocus {
  processName: string;
  presetId: string | null;
}

interface AppState {
  route: Route;
  editorPresetId: string | null;
  devtoolsFocus: DevToolsFocus | null;
  paletteOpen: boolean;
  wizardOpen: boolean;
  wizardForced: boolean;
  catalogQuery: string;
  catalogFilter: "all" | "mem" | "cv" | "hybrid";
  catalogSort: "recent" | "name" | "health";
  navigate: (route: Route, options?: { presetId?: string | null }) => void;
  focusDevTools: (processName: string, presetId?: string | null) => void;
  clearDevToolsFocus: () => void;
  setEditorPresetId: (id: string | null) => void;
  setPaletteOpen: (open: boolean) => void;
  openWizard: (force?: boolean) => void;
  closeWizard: () => void;
  setCatalogQuery: (q: string) => void;
  setCatalogFilter: (f: AppState["catalogFilter"]) => void;
  setCatalogSort: (s: AppState["catalogSort"]) => void;
}

interface ParsedHash {
  route: Route;
  presetId: string | null;
}

function parseHash(hash: string): ParsedHash {
  const clean = hash.replace(/^#\/?/, "");
  const [head = "", tail = ""] = clean.split("/");
  if (head === "presets") return { route: "presets", presetId: tail ? decodeURIComponent(tail) : null };
  if ((ROUTES as string[]).includes(head)) return { route: head as Route, presetId: null };
  return { route: "apply", presetId: null };
}

function buildHash(route: Route, presetId: string | null): string {
  return route === "presets" && presetId ? `#/presets/${encodeURIComponent(presetId)}` : `#/${route}`;
}

const ROUTE_STORAGE_KEY = "aimforge:lastRoute";

/** Last route/preset visited, so reopening the app lands where you left off. */
function loadPersistedRoute(): ParsedHash | null {
  if (typeof window === "undefined") return null;
  try {
    const raw = window.localStorage.getItem(ROUTE_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as { route?: string; presetId?: string | null };
    if (!parsed.route || !(ROUTES as string[]).includes(parsed.route)) return null;
    const route = parsed.route as Route;
    return { route, presetId: route === "presets" && typeof parsed.presetId === "string" ? parsed.presetId : null };
  } catch {
    return null;
  }
}

function persistRoute(route: Route, presetId: string | null) {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(ROUTE_STORAGE_KEY, JSON.stringify({ route, presetId: route === "presets" ? presetId : null }));
  } catch {
    // localStorage may be unavailable (quota/private); route memory is optional.
  }
}

const hasHash = typeof window !== "undefined" && window.location.hash.replace(/^#\/?/, "").length > 0;
const initial =
  typeof window !== "undefined"
    ? hasHash
      ? parseHash(window.location.hash)
      : (loadPersistedRoute() ?? parseHash(window.location.hash))
    : { route: "apply" as Route, presetId: null };

export const useAppStore = create<AppState>((set, get) => ({
  route: initial.route,
  editorPresetId: initial.presetId,
  devtoolsFocus: null,
  paletteOpen: false,
  wizardOpen: false,
  wizardForced: false,
  catalogQuery: "",
  catalogFilter: "all",
  catalogSort: "recent",
  navigate: (route, options) => {
    const presetId = route === "presets" ? (options?.presetId ?? get().editorPresetId) : null;
    set({ route, editorPresetId: presetId, paletteOpen: false });
    persistRoute(route, presetId);
    if (typeof window !== "undefined") {
      const next = buildHash(route, presetId);
      if (window.location.hash !== next) window.history.replaceState(null, "", next);
    }
  },
  focusDevTools: (processName, presetId = null) => {
    set({ route: "devtools", editorPresetId: null, paletteOpen: false, devtoolsFocus: { processName, presetId } });
    if (typeof window !== "undefined") {
      const next = buildHash("devtools", null);
      if (window.location.hash !== next) window.history.replaceState(null, "", next);
    }
  },
  clearDevToolsFocus: () => set({ devtoolsFocus: null }),
  setEditorPresetId: (id) => {
    set({ editorPresetId: id });
    const { route } = get();
    persistRoute(route, id);
    if (route === "presets" && typeof window !== "undefined") {
      window.history.replaceState(null, "", buildHash(route, id));
    }
  },
  setPaletteOpen: (open) => set({ paletteOpen: open }),
  openWizard: (force = false) => set({ wizardOpen: true, wizardForced: force, paletteOpen: false }),
  closeWizard: () => set({ wizardOpen: false, wizardForced: false }),
  setCatalogQuery: (q) => set({ catalogQuery: q }),
  setCatalogFilter: (f) => set({ catalogFilter: f }),
  setCatalogSort: (s) => set({ catalogSort: s }),
}));

if (typeof window !== "undefined") {
  window.addEventListener("hashchange", () => {
    const parsed = parseHash(window.location.hash);
    const state = useAppStore.getState();
    if (parsed.route !== state.route || (parsed.route === "presets" && parsed.presetId !== state.editorPresetId)) {
      useAppStore.setState({ route: parsed.route, editorPresetId: parsed.presetId ?? state.editorPresetId });
    }
  });
}
