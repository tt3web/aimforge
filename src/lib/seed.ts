import {
  DEFAULT_SETTINGS,
  type CatalogEntry,
  type Preset,
  type SignatureDef,
  type PointerChain,
  type Layout,
  type AimConfig,
  type OutputConfig,
  type BoneDef,
} from "@/schemas";

const NOW = Date.now();
const iso = (msAgo: number) => new Date(NOW - msAgo).toISOString();
const H = 3_600_000;
const D = 86_400_000;

export const SANDBOX_PROCESS = "range9.exe";
export const SANDBOX_MODULE = "range9.exe";

const sig = (id: string, label: string, pattern: string, kind: SignatureDef["kind"], xrefOffset: number | null, addend = 0): SignatureDef => ({
  id,
  label,
  pattern,
  kind,
  xrefOffset,
  addend,
});

const step = (offset: number, deref: boolean) => ({ offset, deref });

const chain = (id: string, role: PointerChain["role"], label: string, signatureId: string, baseOffset: number, steps: PointerChain["steps"]): PointerChain => ({
  id,
  role,
  label,
  signatureId,
  baseOffset,
  steps,
});

const BONES_STD: BoneDef[] = [
  { name: "head", index: 8 },
  { name: "neck", index: 7 },
  { name: "chest", index: 6 },
  { name: "pelvis", index: 2 },
];

/** Mirrors `aim_engine::virtual_process::sandbox_preset()` exactly. */
export function sandboxPreset(): Preset {
  const aim: AimConfig = { smoothing: 0.35, deadzonePx: 3, fovPx: 240, maxStep: 28, predictMs: 40, bone: "head" };
  return {
    schemaVersion: 1,
    id: "preset_range9_default",
    gameId: "range9",
    name: "Range 9 · Default",
    game: "Range 9",
    build: "1.0.0-sim",
    provider: "mem",
    process: SANDBOX_PROCESS,
    module: SANDBOX_MODULE,
    sigset: [
      sig("sig_entity_list", "Entity list", "48 8B 05 ?? ?? ?? ?? 48 85 C0 74 12", "rip32", 3, 0),
      sig("sig_local_player", "Local player", "48 8B 0D ?? ?? ?? ?? 4C 8B C1 48 85 C9", "rip32", 3, 0),
      sig("sig_view_matrix", "View matrix", "48 8D 15 ?? ?? ?? ?? F3 0F 10 02", "rip32", 3, 0),
    ],
    chains: [
      chain("entity-list", "entityList", "Entity list", "sig_entity_list", 0, [step(0, true)]),
      chain("local-player", "localPlayer", "Local player", "sig_local_player", 0, [step(0, true)]),
      chain("view-matrix", "viewMatrix", "View matrix", "sig_view_matrix", 0, []),
    ],
    layout: { stride: 0x1c0, health: 0, team: 4, spotted: 8, bonematrix: 16, boneStride: 48, entityCount: 24 },
    bones: [
      { name: "pelvis", index: 0 },
      { name: "chest", index: 4 },
      { name: "neck", index: 5 },
      { name: "head", index: 6 },
      { name: "feet", index: 15 },
    ],
    aim,
    output: { sink: "virtual", port: "", hz: 60 },
    hotkeys: { toggle: "F6", panic: "F8", cycleBone: "F7" },
    createdAt: "2026-01-01T00:00:00.000Z",
    updatedAt: "2026-01-01T00:00:00.000Z",
  };
}

interface PresetSeed {
  id: string;
  gameId: string;
  name: string;
  game: string;
  build: string;
  provider: Preset["provider"];
  process: string;
  module: string;
  sigset: SignatureDef[];
  chains: PointerChain[];
  layout: Layout;
  bones?: BoneDef[];
  aim: Partial<AimConfig>;
  output: OutputConfig;
  builtinNote: string;
}

function buildPreset(seed: PresetSeed, index: number): Preset {
  const layout = seed.layout;
  return {
    schemaVersion: 1,
    id: seed.id,
    gameId: seed.gameId,
    name: seed.name,
    game: seed.game,
    build: seed.build,
    provider: seed.provider,
    process: seed.process,
    module: seed.module,
    sigset: seed.sigset,
    chains: seed.chains,
    layout,
    bones: seed.bones ?? BONES_STD,
    aim: { smoothing: 0.38, deadzonePx: 3, fovPx: 220, maxStep: 24, predictMs: 35, bone: "head", ...seed.aim },
    output: seed.output,
    hotkeys: { toggle: "F6", panic: "F8", cycleBone: "F7" },
    createdAt: iso(40 * D - index * H),
    updatedAt: iso((index + 1) * 6 * H),
  };
}

function stdSigs(p: string): SignatureDef[] {
  return [
    sig("sig_entity_list", "Entity list", p, "rip32", 3, 0),
    sig("sig_local_player", "Local player", "48 8B 0D ?? ?? ?? ?? 48 85 C9 74 0F 4C 8B C1", "rip32", 3, 0),
    sig("sig_view_matrix", "View matrix", "48 8D 15 ?? ?? ?? ?? F3 0F 10 02 0F 28 C8", "rip32", 3, 0),
  ];
}

function stdChains(entitySteps: PointerChain["steps"], localSteps: PointerChain["steps"]): PointerChain[] {
  return [
    chain("entity-list", "entityList", "Entity list", "sig_entity_list", 0, entitySteps),
    chain("local-player", "localPlayer", "Local player", "sig_local_player", 0, localSteps),
    chain("view-matrix", "viewMatrix", "View matrix", "sig_view_matrix", 0, []),
  ];
}

const presetSeeds: PresetSeed[] = [
  {
    // Local acceptance target: crates/aimforge-arena writes real entities,
    // bones and a view-only camera matrix into its own .rdata. The three
    // signatures are the ASCII magic bytes (AFELIST1 / AFLOCAL1 / AFVIEW01)
    // with a direct chain step that dereferences the pointer at +16.
    id: "preset_arena_default",
    gameId: "arena",
    name: "AIMFORGE Arena · Default",
    game: "AIMFORGE Arena",
    build: "1.0.0",
    provider: "mem",
    process: "aimforge-arena.exe",
    module: "aimforge-arena.exe",
    sigset: [
      sig("sig_entity_list", "Entity list slot (AFELIST1)", "41 46 45 4C 49 53 54 31", "direct", null, 0),
      sig("sig_local_player", "Local player slot (AFLOCAL1)", "41 46 4C 4F 43 41 4C 31", "direct", null, 0),
      sig("sig_view_matrix", "View matrix slot (AFVIEW01)", "41 46 56 49 45 57 30 31", "direct", null, 0),
    ],
    chains: [
      chain("entity-list", "entityList", "Entity list", "sig_entity_list", 16, [step(0, true)]),
      chain("local-player", "localPlayer", "Local player", "sig_local_player", 16, [step(0, true)]),
      chain("view-matrix", "viewMatrix", "View matrix", "sig_view_matrix", 16, [step(0, true)]),
    ],
    layout: { stride: 0x200, health: 0, team: 4, spotted: 8, bonematrix: 16, boneStride: 48, entityCount: 10 },
    bones: [
      { name: "head", index: 6 },
      { name: "feet", index: 15 },
    ],
    aim: { smoothing: 0.35, deadzonePx: 3, fovPx: 300, maxStep: 40, predictMs: 30, bone: "head", fovYDeg: 60 },
    output: { sink: "sendinput", port: "", hz: 60 },
    builtinNote: "",
  },
  {
    id: "preset_kestrel_head",
    gameId: "kestrel",
    name: "Kestrel · Head / 1440p",
    game: "Kestrel Protocol",
    build: "2.4.1",
    provider: "mem",
    process: "KestrelClient-Win64-Shipping.exe",
    module: "KestrelClient-Win64-Shipping.exe",
    sigset: stdSigs("48 8B 05 ?? ?? ?? ?? 48 85 C0 74 1A 49 8B D6"),
    chains: stdChains([step(0, true), step(0x20, false)], [step(0, true), step(0x40, false)]),
    layout: { stride: 0x1a0, health: 0x34, team: 0x2b8, spotted: 0x2e0, bonematrix: 0x1d0, boneStride: 48, entityCount: 64 },
    aim: { smoothing: 0.32, deadzonePx: 2.5, fovPx: 180, maxStep: 26, predictMs: 35, bone: "head" },
    output: { sink: "sendinput", port: "", hz: 125 },
    builtinNote: "",
  },
  {
    id: "preset_kestrel_chest",
    gameId: "kestrel",
    name: "Kestrel · Chest / 1080p",
    game: "Kestrel Protocol",
    build: "2.4.1",
    provider: "mem",
    process: "KestrelClient-Win64-Shipping.exe",
    module: "KestrelClient-Win64-Shipping.exe",
    sigset: stdSigs("48 8B 05 ?? ?? ?? ?? 48 85 C0 74 1A 49 8B D6"),
    chains: stdChains([step(0, true), step(0x20, false)], [step(0, true), step(0x40, false)]),
    layout: { stride: 0x1a0, health: 0x34, team: 0x2b8, spotted: 0x2e0, bonematrix: 0x1d0, boneStride: 48, entityCount: 64 },
    aim: { smoothing: 0.46, deadzonePx: 4, fovPx: 260, maxStep: 20, predictMs: 20, bone: "chest" },
    output: { sink: "udp", port: "127.0.0.1:27015", hz: 250 },
    builtinNote: "",
  },
  {
    id: "preset_hollow_arena",
    gameId: "hollow",
    name: "Hollow Vector · Arena",
    game: "Hollow Vector",
    build: "1.8.3",
    provider: "hybrid",
    process: "HollowVector.exe",
    module: "HollowVector.exe",
    sigset: stdSigs("4C 8B 05 ?? ?? ?? ?? 4D 85 C0 74 21 49 8B 00"),
    chains: stdChains([step(0, true), step(0x8, false)], [step(0, true), step(0x18, false)]),
    layout: { stride: 0x140, health: 0x18, team: 0x24, spotted: 0x30, bonematrix: 0x88, boneStride: 48, entityCount: 48 },
    aim: { smoothing: 0.42, deadzonePx: 3, fovPx: 220, maxStep: 22, predictMs: 25, bone: "neck" },
    output: { sink: "sendinput", port: "", hz: 125 },
    builtinNote: "",
  },
  {
    id: "preset_onyx_long",
    gameId: "onyx",
    name: "Onyx · Long range",
    game: "Onyx Division",
    build: "3.1.0",
    provider: "mem",
    process: "OnyxDivision.exe",
    module: "OnyxDivision.exe",
    sigset: stdSigs("48 8B 05 ?? ?? ?? ?? 48 85 C0 74 1A 48 8B 0D"),
    chains: stdChains([step(0, true), step(0x10, false)], [step(0, true), step(0x30, false)]),
    layout: { stride: 0x220, health: 0x48, team: 0x1f4, spotted: 0x210, bonematrix: 0x150, boneStride: 48, entityCount: 64 },
    aim: { smoothing: 0.5, deadzonePx: 2, fovPx: 140, maxStep: 18, predictMs: 60, bone: "head" },
    output: { sink: "sendinput", port: "", hz: 250 },
    builtinNote: "",
  },
  {
    id: "preset_nightfall_cv",
    gameId: "nightfall",
    name: "Nightfall · ONNX detector",
    game: "Nightfall 2088",
    build: "0.9.7",
    provider: "cv",
    process: "Nightfall2088.exe",
    module: "Nightfall2088.exe",
    sigset: [],
    chains: [],
    layout: { stride: 0x100, health: 0, team: 4, spotted: 8, bonematrix: 16, boneStride: 48, entityCount: 1 },
    bones: [{ name: "head", index: 6 }],
    aim: { smoothing: 0.3, deadzonePx: 6, fovPx: 300, maxStep: 24, predictMs: 50, bone: "head" },
    output: { sink: "udp", port: "127.0.0.1:27015", hz: 60 },
    builtinNote: "CV provider — the process is never opened. Detector runs on the captured frame region.",
  },
  {
    id: "preset_steel_core",
    gameId: "steel",
    name: "Steel · Core / 1080p",
    game: "Steel Requiem",
    build: "5.2.0",
    provider: "mem",
    process: "SteelRequiem-Win64-Shipping.exe",
    module: "SteelRequiem-Win64-Shipping.exe",
    sigset: stdSigs("40 53 48 83 EC 20 48 8B 05 ?? ?? ?? ?? 48 85 C0 74 12"),
    chains: stdChains([step(0, true), step(0x28, false)], [step(0, true), step(0x50, false)]),
    layout: { stride: 0x260, health: 0x20, team: 0x2d0, spotted: 0x2f0, bonematrix: 0x1a8, boneStride: 48, entityCount: 40 },
    aim: { smoothing: 0.4, deadzonePx: 4, fovPx: 200, maxStep: 20, predictMs: 20, bone: "chest" },
    output: { sink: "sendinput", port: "", hz: 125 },
    builtinNote: "",
  },
];

const catalogSeeds: Array<Omit<CatalogEntry, "presetCount" | "lastVerifiedAt" | "simulated"> & { lastVerifiedAgoMs: number; simulated?: boolean }> = [
  {
    id: "arena",
    title: "AIMFORGE Arena",
    subtitle: "Local fullscreen target with live memory entities",
    studio: "Aimforge Labs",
    year: 2026,
    process: "aimforge-arena.exe",
    module: "aimforge-arena.exe",
    mode: "mem",
    anticheat: "None · local test",
    build: "1.0.0",
    cover: "range9",
    tags: ["Arena", "Local", "Acceptance"],
    signatureHealth: "ok",
    signatureNote: null,
    lastVerifiedAgoMs: 60_000,
  },
  {
    id: "range9",
    title: "Range 9",
    subtitle: "Aimforge training range — live simulation",
    studio: "Aimforge Labs",
    year: 2026,
    process: "range9.exe",
    module: "range9.exe",
    mode: "mem",
    anticheat: "None · simulated",
    build: "1.0.0-sim",
    cover: "range9",
    tags: ["Sandbox", "Simulated", "Read-only"],
    signatureHealth: "ok",
    signatureNote: null,
    lastVerifiedAgoMs: 12 * 60_000,
    simulated: true,
  },
  {
    id: "kestrel",
    title: "Kestrel Protocol",
    subtitle: "Tactical extraction shooter",
    studio: "Halberd Works",
    year: 2026,
    process: "KestrelClient-Win64-Shipping.exe",
    module: "KestrelClient-Win64-Shipping.exe",
    mode: "mem",
    anticheat: "EAC",
    build: "2.4.1",
    cover: "kestrel",
    tags: ["Extraction", "FPS", "DX12"],
    signatureHealth: "ok",
    signatureNote: null,
    lastVerifiedAgoMs: 2 * H,
  },
  {
    id: "hollow",
    title: "Hollow Vector",
    subtitle: "Movement-led arena FPS",
    studio: "Nullpoint Interactive",
    year: 2025,
    process: "HollowVector.exe",
    module: "HollowVector.exe",
    mode: "hybrid",
    anticheat: "BattlEye",
    build: "1.8.3",
    cover: "hollow",
    tags: ["Arena", "FPS", "Hybrid"],
    signatureHealth: "ok",
    signatureNote: null,
    lastVerifiedAgoMs: 1 * D,
  },
  {
    id: "onyx",
    title: "Onyx Division",
    subtitle: "Squad extraction on a fractured coast",
    studio: "Cinderpeak",
    year: 2026,
    process: "OnyxDivision.exe",
    module: "OnyxDivision.exe",
    mode: "mem",
    anticheat: "Ricochet",
    build: "3.1.0",
    cover: "onyx",
    tags: ["Extraction", "Squad", "FPS"],
    signatureHealth: "degraded",
    signatureNote: "2 of 3 signatures matched on build 3.1.0 — view_matrix shifted 0x38, re-verify",
    lastVerifiedAgoMs: 3 * D,
  },
  {
    id: "nightfall",
    title: "Nightfall 2088",
    subtitle: "Neon battle royale at the edge of orbit",
    studio: "Static Monsoon",
    year: 2025,
    process: "Nightfall2088.exe",
    module: "Nightfall2088.exe",
    mode: "cv",
    anticheat: "None",
    build: "0.9.7",
    cover: "nightfall",
    tags: ["Battle royale", "CV only", "ONNX"],
    signatureHealth: "ok",
    signatureNote: "CV provider — memory path is never touched.",
    lastVerifiedAgoMs: 5 * H,
  },
  {
    id: "steel",
    title: "Steel Requiem",
    subtitle: "Mech arena warfare",
    studio: "Iron Hymn",
    year: 2024,
    process: "SteelRequiem-Win64-Shipping.exe",
    module: "SteelRequiem-Win64-Shipping.exe",
    mode: "mem",
    anticheat: "Vanguard",
    build: "5.2.0",
    cover: "steel",
    tags: ["Mech", "Arena", "FPS"],
    signatureHealth: "broken",
    signatureNote: "entity_list signature not found on build 5.2.0 — new anchor needed",
    lastVerifiedAgoMs: 6 * D,
  },
];

export function seedCatalog(): CatalogEntry[] {
  const presets = seedPresets();
  return catalogSeeds.map(({ lastVerifiedAgoMs, simulated, ...rest }) => ({
    ...rest,
    simulated: simulated ?? false,
    lastVerifiedAt: iso(lastVerifiedAgoMs),
    presetCount: presets.filter((p) => p.gameId === rest.id).length,
  }));
}

export function seedPresets(): Preset[] {
  const list: Preset[] = [sandboxPreset()];
  presetSeeds.forEach((seed, index) => list.push(buildPreset(seed, index + 1)));
  return list;
}

export function seedSettings() {
  return { ...DEFAULT_SETTINGS };
}
