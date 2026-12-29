/**
 * "Add game" catalogue helpers. Mirrors the Rust authority in
 * `crates/aimforge-core/src/db.rs` (`add_game`, `import_preset`, `pick_cover`,
 * `output_from_settings`, validation messages) so the browser preview behaves
 * exactly like the shipping core. Keep both sides in lockstep.
 */
import {
  PROVIDER_META,
  type AddGameRequest,
  type CatalogEntry,
  type CoverKey,
  type OutputConfig,
  type Preset,
  type Provider,
  type Settings,
} from "@/schemas";

const CUSTOM_COVERS = ["kestrel", "hollow", "onyx", "nightfall", "steel"] as const satisfies readonly CoverKey[];
export type CustomCover = (typeof CUSTOM_COVERS)[number];

/** Deterministic cover pick: sum of the id's ASCII bytes modulo five. */
export function pickCustomCover(gameId: string): CustomCover {
  let sum = 0;
  for (let i = 0; i < gameId.length; i += 1) sum += gameId.charCodeAt(i);
  return CUSTOM_COVERS[sum % CUSTOM_COVERS.length] ?? CUSTOM_COVERS[0];
}

/** Build label used when the request carries none (or only whitespace). */
export const DEFAULT_BUILD = "1.0.0";

export interface AddGameErrors {
  name?: string;
  process?: string;
  module?: string;
  build?: string;
}

export interface AddGameCheck {
  ok: boolean;
  name: string;
  process: string;
  module: string;
  /** Trimmed build label; defaults to `1.0.0` when the request omits it. */
  build: string;
  errors: AddGameErrors;
}

/** Field validation with the same messages the core returns. */
export function validateAddGame(request: AddGameRequest, existing: ReadonlyArray<CatalogEntry>): AddGameCheck {
  const name = request.name.trim();
  const process = request.process.trim();
  const module = request.module.trim();
  const build = (request.build ?? "").trim() || DEFAULT_BUILD;
  const errors: AddGameErrors = {};

  if (!name) errors.name = "Game name is required";
  else if (Array.from(name).length > 64) errors.name = "Game name must be at most 64 characters";

  if (!process) errors.process = "Executable is required";
  else if (Array.from(process).length > 80) errors.process = "Executable must be at most 80 characters";
  else if (existing.some((entry) => entry.process.trim().toLowerCase() === process.toLowerCase())) {
    errors.process = `A catalog entry already uses the executable '${process}'`;
  }

  if (!module) errors.module = "Module is required";
  else if (Array.from(module).length > 80) errors.module = "Module must be at most 80 characters";

  if (Array.from(build).length > 32) errors.build = "Build must be at most 32 characters";

  return { ok: Object.keys(errors).length === 0, name, process, module, build, errors };
}

export type AutoBuildSource = "catalog" | "preset" | "default";

export interface AutoBuild {
  build: string;
  source: AutoBuildSource;
}

/** Numeric-aware comparison so "2.10.0" sorts above "2.9.0". */
function compareBuilds(a: string, b: string): number {
  return a.localeCompare(b, "en", { numeric: true, sensitivity: "base" });
}

/**
 * Read-only build label derived from the executable:
 * 1. the catalogue entry whose `process` matches (case-insensitive) wins;
 * 2. otherwise the highest build among presets for the same process;
 * 3. otherwise `1.0.0`.
 */
export function resolveAutoBuild(
  process: string,
  catalog: ReadonlyArray<Pick<CatalogEntry, "process" | "build">>,
  presets: ReadonlyArray<Pick<Preset, "process" | "build">>,
): AutoBuild {
  const wanted = process.trim().toLowerCase();
  if (!wanted) return { build: DEFAULT_BUILD, source: "default" };

  const entry = catalog.find((item) => item.process.trim().toLowerCase() === wanted);
  if (entry) return { build: entry.build.trim() || DEFAULT_BUILD, source: "catalog" };

  let highest = "";
  for (const preset of presets) {
    if (preset.process.trim().toLowerCase() !== wanted) continue;
    const candidate = preset.build.trim();
    if (candidate && (!highest || compareBuilds(candidate, highest) > 0)) highest = candidate;
  }
  if (highest) return { build: highest, source: "preset" };

  return { build: DEFAULT_BUILD, source: "default" };
}

/** `custom_<slug(executable)>`: optionally drops `.exe`, collapses everything non-alphanumeric to one `_`. */
export function gameIdBase(process: string): string {
  const trimmed = process.trim();
  const stem = trimmed.toLowerCase().endsWith(".exe") ? trimmed.slice(0, -4) : trimmed;
  let slug = "";
  let pendingUnderscore = false;
  for (const ch of stem) {
    const asciiAlnum = ch.charCodeAt(0) < 128 && /[A-Za-z0-9]/.test(ch);
    if (asciiAlnum) {
      slug += ch.toLowerCase();
      pendingUnderscore = false;
    } else if (!pendingUnderscore) {
      slug += "_";
      pendingUnderscore = true;
    }
  }
  slug = Array.from(slug).slice(0, 28).join("").replace(/^_+|_+$/g, "");
  return `custom_${slug || "game"}`;
}

export function uniqueGameId(base: string, taken: (candidate: string) => boolean): string {
  if (!taken(base)) return base;
  for (let n = 2; ; n += 1) {
    const candidate = `${base}_${n}`;
    if (!taken(candidate)) return candidate;
  }
}

export function draftPresetName(name: string): string {
  const stem = Array.from(name.trim()).slice(0, 54).join("").trimEnd();
  return `${stem} · Default`;
}

function udpPortValid(port: string): boolean {
  const match = /^([A-Za-z0-9.-]+):(\d{1,5})$/.exec(port);
  if (!match) return false;
  const value = Number(match[2]);
  return value >= 1 && value <= 65535;
}

/** Picks the output sink from settings, falling back to the virtual loopback when the port is unusable. */
export function outputFromSettings(settings: Settings): OutputConfig {
  const sink = settings.defaultSink;
  const port = settings.defaultPort.trim();
  const valid = sink === "serial" ? /^COM\d+(@\d+)?$/i.test(port) : sink === "udp" ? udpPortValid(port) : true;
  if (!valid) return { sink: "virtual", port: "", hz: 60 };
  return { sink, port, hz: Math.min(1000, Math.max(30, Math.trunc(settings.defaultHz))) };
}

export function yearFromIso(now: string): number {
  const year = Number.parseInt(now.slice(0, 4), 10);
  return Number.isFinite(year) && year > 1970 ? year : new Date(now).getUTCFullYear();
}

/** Skeleton preset for a freshly added game: no signatures, no chains, defaults everywhere else. */
export function buildDraftPreset(args: {
  presetId: string;
  gameId: string;
  name: string;
  process: string;
  module: string;
  provider: Provider;
  settings: Settings;
  now: string;
  /** Optional build label; omitted/blank falls back to `1.0.0`. */
  build?: string;
}): Preset {
  return {
    schemaVersion: 1,
    id: args.presetId,
    gameId: args.gameId,
    name: draftPresetName(args.name),
    game: args.name,
    build: args.build?.trim() || DEFAULT_BUILD,
    provider: args.provider,
    process: args.process,
    module: args.module,
    sigset: [],
    chains: [],
    layout: { stride: 0x100, health: 0, team: 4, spotted: 8, bonematrix: 16, boneStride: 48, entityCount: 32 },
    bones: [{ name: "head", index: 6 }],
    aim: { smoothing: 0.35, deadzonePx: 3, fovPx: 240, maxStep: 28, predictMs: 40, bone: "head" },
    output: outputFromSettings(args.settings),
    hotkeys: { toggle: args.settings.hotkeys.toggle, panic: args.settings.hotkeys.panic, cycleBone: args.settings.hotkeys.cycleBone },
    createdAt: args.now,
    updatedAt: args.now,
  };
}

/** Catalogue entry with `unknown` health for a custom title. */
export function buildCatalogEntry(args: {
  gameId: string;
  name: string;
  process: string;
  module: string;
  provider: Provider;
  now: string;
  /** Optional build label; omitted/blank falls back to `1.0.0`. */
  build?: string;
}): CatalogEntry {
  return {
    id: args.gameId,
    title: args.name,
    subtitle: "Custom title · untested",
    studio: "Local",
    year: yearFromIso(args.now),
    process: args.process,
    module: args.module,
    mode: args.provider,
    anticheat: "Unknown",
    build: args.build?.trim() || DEFAULT_BUILD,
    cover: pickCustomCover(args.gameId),
    tags: ["Custom", PROVIDER_META[args.provider].label],
    signatureHealth: "unknown",
    signatureNote: "No signatures resolved yet — test anchors in Dev tools, then verify in the preset editor.",
    lastVerifiedAt: null,
    presetCount: 1,
    simulated: false,
  };
}

/** Catalogue entry created when an imported preset references a game the catalogue does not know yet. */
export function buildImportedCatalogEntry(preset: Preset, now: string): CatalogEntry {
  return {
    id: preset.gameId,
    title: preset.game,
    subtitle: "Imported preset",
    studio: "Imported",
    year: yearFromIso(now),
    process: preset.process,
    module: preset.module,
    mode: preset.provider,
    anticheat: "Unknown",
    build: preset.build,
    cover: pickCustomCover(preset.gameId),
    tags: ["Imported", PROVIDER_META[preset.provider].label],
    signatureHealth: "unknown",
    signatureNote: "Imported preset — signatures not verified yet.",
    lastVerifiedAt: null,
    presetCount: 0,
    simulated: false,
  };
}

/** Name prefill for the modal: `my_game.exe` → `My game`. */
export function titleFromExecutable(executable: string): string {
  const trimmed = executable.trim();
  if (!trimmed) return "";
  const stem = trimmed.toLowerCase().endsWith(".exe") ? trimmed.slice(0, -4) : trimmed;
  return Array.from(
    stem
      .replace(/[_\-.]+/g, " ")
      .replace(/\s+/g, " ")
      .trim()
      .replace(/(^|\s)(\p{L})/gu, (_match, space: string, letter: string) => `${space}${letter.toUpperCase()}`),
  )
    .slice(0, 64)
    .join("");
}
