import { describe, expect, it } from "vitest";
import { PresetSchema, validatePreset } from "@/schemas";
import { seedCatalog, seedPresets, seedSettings, sandboxPreset } from "@/lib/seed";
import {
  buildCatalogEntry,
  buildDraftPreset,
  buildImportedCatalogEntry,
  draftPresetName,
  gameIdBase,
  outputFromSettings,
  pickCustomCover,
  resolveAutoBuild,
  titleFromExecutable,
  uniqueGameId,
  validateAddGame,
} from "@/lib/catalog-draft";

const NOW = "2026-12-26T15:00:00.000Z";

describe("add game - request validation", () => {
  const catalog = seedCatalog();

  it("rejects empty fields with the core's exact messages", () => {
    const check = validateAddGame({ name: " ", process: "", module: "", provider: "mem" }, catalog);
    expect(check.ok).toBe(false);
    expect(check.errors).toEqual({
      name: "Game name is required",
      process: "Executable is required",
      module: "Module is required",
    });
  });

  it("rejects a duplicate executable case-insensitively", () => {
    const check = validateAddGame({ name: "Kestrel Again", process: "kestrelclient-win64-shipping.exe", module: "KestrelClient-Win64-Shipping.exe", provider: "mem" }, catalog);
    expect(check.ok).toBe(false);
    expect(check.errors.process).toBe("A catalog entry already uses the executable 'kestrelclient-win64-shipping.exe'");
  });

  it("enforces the length caps and returns trimmed values", () => {
    const long = validateAddGame({ name: "x".repeat(65), process: " y.exe ", module: "y.exe", provider: "mem" }, catalog);
    expect(long.errors.name).toBe("Game name must be at most 64 characters");
    expect(long.errors.process).toBeUndefined();
    expect(long.process).toBe("y.exe");

    const ok = validateAddGame({ name: "  New Title ", process: " NewGame.exe ", module: " NewGame.exe ", provider: "mem" }, catalog);
    expect(ok.ok).toBe(true);
    expect(ok.name).toBe("New Title");
    expect(ok.process).toBe("NewGame.exe");
    expect(ok.module).toBe("NewGame.exe");
  });
});

describe("add game - ids and covers", () => {
  it("derives custom_<slug> ids from the executable", () => {
    expect(gameIdBase("NewGame.exe")).toBe("custom_newgame");
    expect(gameIdBase("My Cool Game!.EXE")).toBe("custom_my_cool_game");
    expect(gameIdBase("--Weird__Name--.exe")).toBe("custom_weird_name");
    expect(gameIdBase("x.exe")).toBe("custom_x");
    expect(gameIdBase("日本語.exe")).toBe("custom_game");
    expect(gameIdBase("a".repeat(60) + ".exe")).toHaveLength("custom_".length + 28);
  });

  it("suffixes the id when it is taken", () => {
    const taken = new Set(["custom_foo", "custom_foo_2"]);
    expect(uniqueGameId("custom_bar", (id) => taken.has(id))).toBe("custom_bar");
    expect(uniqueGameId("custom_foo", (id) => taken.has(id))).toBe("custom_foo_3");
  });

  it("picks a deterministic cover among the five custom covers, never range9", () => {
    const covers = new Set(["kestrel", "hollow", "onyx", "nightfall", "steel"]);
    for (const id of ["custom_newgame", "custom_x", "custom_my_cool_game", "custom_game"]) {
      expect(pickCustomCover(id)).toBe(pickCustomCover(id));
      expect(covers.has(pickCustomCover(id))).toBe(true);
    }
    expect(pickCustomCover("custom_newgame")).toBe("onyx");
    expect(pickCustomCover("custom_my_cool_game")).toBe("hollow");
  });
});

describe("add game - draft preset in unknown health", () => {
  const request = { name: "New Game", process: "NewGame.exe", module: "NewGame.exe" } as const;

  it("builds a valid CV draft with no signatures", () => {
    const preset = buildDraftPreset({ presetId: "preset_abc", gameId: "custom_newgame", ...request, provider: "cv", settings: seedSettings(), now: NOW });
    expect(preset).toMatchObject({
      schemaVersion: 1,
      id: "preset_abc",
      gameId: "custom_newgame",
      name: "New Game · Default",
      game: "New Game",
      build: "1.0.0",
      provider: "cv",
      process: "NewGame.exe",
      module: "NewGame.exe",
      sigset: [],
      chains: [],
      bones: [{ name: "head", index: 6 }],
      createdAt: NOW,
      updatedAt: NOW,
    });
    expect(validatePreset(preset)).toEqual({ ok: true });
    expect(PresetSchema.parse(preset).id).toBe("preset_abc");
  });

  it("builds a MEM draft that is intentionally incomplete until signatures and chains exist", () => {
    const preset = buildDraftPreset({ presetId: "preset_abc", gameId: "custom_newgame", ...request, provider: "mem", settings: seedSettings(), now: NOW });
    const result = validatePreset(preset);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.issues.some((issue) => issue.path === "chains")).toBe(true);
  });

  it("caps the preset name at 64 characters", () => {
    expect(draftPresetName("  Short Name  ")).toBe("Short Name · Default");
    const long = draftPresetName("N".repeat(80));
    expect(Array.from(long)).toHaveLength(64);
    expect(long.endsWith(" · Default")).toBe(true);
  });

  it("builds the catalogue entry with unknown health", () => {
    const entry = buildCatalogEntry({ gameId: "custom_newgame", name: "New Game", process: "NewGame.exe", module: "NewGame.exe", provider: "hybrid", now: NOW });
    expect(entry).toMatchObject({
      id: "custom_newgame",
      title: "New Game",
      process: "NewGame.exe",
      module: "NewGame.exe",
      mode: "hybrid",
      build: "1.0.0",
      signatureHealth: "unknown",
      lastVerifiedAt: null,
      presetCount: 1,
      simulated: false,
      year: 2026,
      tags: ["Custom", "HYBRID"],
    });
    expect(entry.signatureNote).toMatch(/Dev tools/);
  });

  it("derives a readable name from the executable for the form prefill", () => {
    expect(titleFromExecutable("")).toBe("");
    expect(titleFromExecutable("my_game.exe")).toBe("My Game");
    expect(titleFromExecutable("KestrelClient-Win64-Shipping.exe")).toBe("KestrelClient Win64 Shipping");
  });
});

describe("add game - output sink from settings", () => {
  const base = seedSettings();

  it("keeps a valid sendinput default", () => {
    expect(outputFromSettings(base)).toEqual({ sink: "sendinput", port: "", hz: 125 });
  });

  it("falls back to the virtual loopback when the port is unusable", () => {
    expect(outputFromSettings({ ...base, defaultSink: "serial", defaultPort: "" })).toEqual({ sink: "virtual", port: "", hz: 60 });
    expect(outputFromSettings({ ...base, defaultSink: "udp", defaultPort: "localhost" })).toEqual({ sink: "virtual", port: "", hz: 60 });
    expect(outputFromSettings({ ...base, defaultSink: "udp", defaultPort: "127.0.0.1:99999" })).toEqual({ sink: "virtual", port: "", hz: 60 });
  });

  it("keeps valid serial and udp configurations and clamps hz", () => {
    expect(outputFromSettings({ ...base, defaultSink: "serial", defaultPort: "COM3@115200", defaultHz: 2000 })).toEqual({ sink: "serial", port: "COM3@115200", hz: 1000 });
    expect(outputFromSettings({ ...base, defaultSink: "udp", defaultPort: "127.0.0.1:27015", defaultHz: 5 })).toEqual({ sink: "udp", port: "127.0.0.1:27015", hz: 30 });
  });
});

describe("import preset - catalogue entry", () => {
  it("creates an unknown-health entry from the imported preset", () => {
    const preset = { ...sandboxPreset(), id: "preset_imported", gameId: "custom_nether", game: "Nether", build: "2.0.0" };
    const entry = buildImportedCatalogEntry(preset, NOW);
    expect(entry).toMatchObject({
      id: "custom_nether",
      title: "Nether",
      subtitle: "Imported preset",
      process: "range9.exe",
      module: "range9.exe",
      mode: "mem",
      build: "2.0.0",
      signatureHealth: "unknown",
      lastVerifiedAt: null,
      presetCount: 0,
      simulated: false,
    });
    expect(entry.tags).toEqual(["Imported", "MEM"]);
    expect(entry.signatureNote).toMatch(/not verified/);
  });
});

describe("add game - build validation and automatic build", () => {
  const catalog = seedCatalog();
  const presets = seedPresets();

  it("trims the build, defaults omitted or blank builds to 1.0.0 and caps it at 32 characters", () => {
    const provided = validateAddGame({ name: "New Title", process: "NewGame.exe", module: "NewGame.exe", provider: "mem", build: "  2.4.1  " }, catalog);
    expect(provided.ok).toBe(true);
    expect(provided.build).toBe("2.4.1");

    const omitted = validateAddGame({ name: "New Title", process: "NewGame.exe", module: "NewGame.exe", provider: "mem" }, catalog);
    expect(omitted.ok).toBe(true);
    expect(omitted.build).toBe("1.0.0");

    const blank = validateAddGame({ name: "New Title", process: "NewGame.exe", module: "NewGame.exe", provider: "mem", build: "   " }, catalog);
    expect(blank.ok).toBe(true);
    expect(blank.build).toBe("1.0.0");

    const edge = validateAddGame({ name: "New Title", process: "NewGame.exe", module: "NewGame.exe", provider: "mem", build: "b".repeat(32) }, catalog);
    expect(edge.ok).toBe(true);
    expect(edge.build).toHaveLength(32);

    const long = validateAddGame(
      { name: "New Title", process: "NewGame.exe", module: "NewGame.exe", provider: "mem", build: `  ${"b".repeat(33)}  ` },
      catalog,
    );
    expect(long.ok).toBe(false);
    expect(long.errors.build).toBe("Build must be at most 32 characters");
  });

  it("derives the automatic build: catalog entry first, then highest preset build, then 1.0.0", () => {
    // Catalog match is case-insensitive and wins over presets for the same process.
    expect(resolveAutoBuild("  kestrelclient-win64-shipping.exe ", catalog, presets)).toEqual({ build: "2.4.1", source: "catalog" });
    expect(
      resolveAutoBuild("dup.exe", [{ process: "Dup.exe", build: "3.0.0" }], [{ process: "dup.exe", build: "9.0.0" }]),
    ).toEqual({ build: "3.0.0", source: "catalog" });

    // No catalog entry: the highest build among presets for the same process (numeric-aware).
    const presetOnly = resolveAutoBuild(
      "MyGame.exe",
      [],
      [
        { process: "MyGame.exe", build: "1.9.0" },
        { process: "mygame.EXE", build: "1.10.0" },
        { process: "MyGame.exe", build: "1.2.0" },
        { process: "Other.exe", build: "9.9.9" },
      ],
    );
    expect(presetOnly).toEqual({ build: "1.10.0", source: "preset" });

    // Nothing matches: 1.0.0, including an empty executable.
    expect(resolveAutoBuild("not-running.exe", catalog, presets)).toEqual({ build: "1.0.0", source: "default" });
    expect(resolveAutoBuild("   ", catalog, presets)).toEqual({ build: "1.0.0", source: "default" });
  });

  it("stores an optional build in the draft helpers and falls back to 1.0.0 when omitted", () => {
    const request = { name: "New Game", process: "NewGame.exe", module: "NewGame.exe" } as const;
    const withBuild = buildDraftPreset({ presetId: "preset_abc", gameId: "custom_newgame", ...request, provider: "cv", build: " 2.4.1 ", settings: seedSettings(), now: NOW });
    expect(withBuild.build).toBe("2.4.1");
    const blankPreset = buildDraftPreset({ presetId: "preset_abc", gameId: "custom_newgame", ...request, provider: "cv", build: "  ", settings: seedSettings(), now: NOW });
    expect(blankPreset.build).toBe("1.0.0");

    const entry = buildCatalogEntry({ gameId: "custom_newgame", ...request, provider: "cv", build: "2.4.1", now: NOW });
    expect(entry.build).toBe("2.4.1");
    const defaultEntry = buildCatalogEntry({ gameId: "custom_newgame", ...request, provider: "cv", now: NOW });
    expect(defaultEntry.build).toBe("1.0.0");
  });
});
