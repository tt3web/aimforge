import { describe, expect, it } from "vitest";
import {
  AobPatternSchema,
  CURRENT_SCHEMA_VERSION,
  PresetSchema,
  aobTokenError,
  migratePreset,
  tokenizeAob,
  validatePreset,
  type Preset,
} from "@/schemas";
import { seedCatalog, seedPresets, seedSettings, sandboxPreset, SANDBOX_PROCESS } from "@/lib/seed";
import { diffValues } from "@/lib/diff";

describe("AOB tokenizer", () => {
  it("splits on any whitespace and ignores padding", () => {
    expect(tokenizeAob("  48 8B\t05\n??  ")).toEqual(["48", "8B", "05", "??"]);
  });

  it("accepts full bytes, full wildcards and nibble wildcards", () => {
    expect(aobTokenError("48 8B 05 ?? ?? ?? ?? 48 85 C0")).toBeNull();
    expect(aobTokenError("A? ?B 0? ?0")).toBeNull();
    expect(aobTokenError("?")).toBeNull();
  });

  it("rejects garbage tokens and empty patterns with the offending index", () => {
    expect(aobTokenError("")).toBe("Pattern is empty");
    expect(aobTokenError("48 ZZ 05")).toBe('Token 2 ("ZZ") is not a hex byte or wildcard');
    expect(aobTokenError("488B05")).toBe('Token 1 ("488B05") is not a hex byte or wildcard');
    expect(aobTokenError("48 ??? 05")).toBe('Token 2 ("???") is not a hex byte or wildcard');
  });

  it("matches the schema validator", () => {
    expect(AobPatternSchema.safeParse("48 8B 05 ??").success).toBe(true);
    expect(AobPatternSchema.safeParse("nope").success).toBe(false);
  });
});

describe("seed data", () => {
  it("ships seven catalog titles (including the local arena) and a valid preset for each", () => {
    const catalog = seedCatalog();
    const presets = seedPresets();
    expect(catalog).toHaveLength(7);
    expect(catalog.map((c) => c.id).sort()).toEqual(["arena", "hollow", "kestrel", "nightfall", "onyx", "range9", "steel"]);
    for (const entry of catalog) {
      const owned = presets.filter((p) => p.gameId === entry.id);
      expect(owned.length, `catalog entry ${entry.id} has no preset`).toBeGreaterThan(0);
      expect(owned.length).toBe(entry.presetCount);
    }
    expect(presets).toHaveLength(catalog.reduce((n, c) => n + c.presetCount, 0));
  });

  it("the arena preset targets aimforge-arena.exe with FOV projection and a feet bone", () => {
    const arena = seedPresets().find((p) => p.gameId === "arena");
    expect(arena).toBeDefined();
    expect(arena!.process).toBe("aimforge-arena.exe");
    expect(arena!.aim.fovYDeg).toBe(60);
    expect(arena!.bones.map((b) => b.name)).toEqual(["head", "feet"]);
    expect(arena!.bones.find((b) => b.name === "feet")!.index).toBe(15);
    expect(arena!.layout.stride).toBe(0x200);
    expect(arena!.layout.entityCount).toBe(10); // 8 in front of the camera + 2 behind it
    for (const sig of arena!.sigset) {
      expect(sig.kind).toBe("direct");
      expect(sig.xrefOffset).toBeNull();
      expect(sig.pattern.split(" ")).toHaveLength(8);
    }
    for (const chain of arena!.chains) {
      expect(chain.baseOffset).toBe(16);
      expect(chain.steps).toEqual([{ offset: 0, deref: true }]);
    }
  });

  it("every seeded preset passes full schema validation", () => {
    for (const preset of seedPresets()) {
      const result = validatePreset(preset);
      if (!result.ok) throw new Error(`${preset.id}: ${result.issues.map((i) => `${i.path} → ${i.message}`).join("; ")}`);
      expect(result.ok).toBe(true);
    }
  });

  it("the sandbox preset is well-formed and its rip32 offsets fit inside the patterns", () => {
    const preset = sandboxPreset();
    expect(preset.process).toBe(SANDBOX_PROCESS);
    expect(preset.provider).toBe("mem");
    for (const sig of preset.sigset) {
      expect(sig.kind).toBe("rip32");
      expect(sig.xrefOffset).not.toBeNull();
      const len = tokenizeAob(sig.pattern).length;
      expect(sig.xrefOffset! + 4, `${sig.id} disp32 overrun`).toBeLessThanOrEqual(len);
    }
    expect(preset.chains.map((c) => c.role).sort()).toEqual(["entityList", "localPlayer", "viewMatrix"]);
    for (const chain of preset.chains) {
      expect(preset.sigset.some((s) => s.id === chain.signatureId), `${chain.id} references a missing signature`).toBe(true);
    }
    expect(preset.bones.some((b) => b.name === preset.aim.bone)).toBe(true);
  });

  it("settings default to first-run pending, system motion and 125 Hz SendInput", () => {
    const settings = seedSettings();
    expect(settings.firstRunDone).toBe(false);
    expect(settings.reduceMotion).toBe("system");
    expect(settings.defaultSink).toBe("sendinput");
    expect(settings.defaultHz).toBe(125);
    expect(settings.hotkeys.toggle).toBe("F6");
    expect(settings.hotkeys.panic).toBe("F8");
  });
});

describe("preset validation", () => {
  const base = (): Preset => structuredClone(sandboxPreset());

  it("flags duplicate signature ids", () => {
    const preset = base();
    preset.sigset[1]!.id = preset.sigset[0]!.id;
    const result = validatePreset(preset);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.issues.some((i) => /Duplicate signature id/.test(i.message))).toBe(true);
  });

  it("requires a disp32 window that fits in the pattern", () => {
    const preset = base();
    const sig = preset.sigset[0]!;
    sig.xrefOffset = tokenizeAob(sig.pattern).length;
    const result = validatePreset(preset);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.issues.some((i) => /overruns/.test(i.message))).toBe(true);
  });

  it("rejects a chain pointing at a signature that does not exist", () => {
    const preset = base();
    preset.chains[0]!.signatureId = "sig_missing";
    const result = validatePreset(preset);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.issues.some((i) => /is not in this sigset/.test(i.message))).toBe(true);
  });

  it("requires entityList, localPlayer and viewMatrix chains for memory presets", () => {
    const preset = base();
    preset.chains = preset.chains.filter((c) => c.role !== "viewMatrix");
    const result = validatePreset(preset);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.issues.some((i) => /"viewMatrix" chain/.test(i.message))).toBe(true);
  });

  it("does not require memory chains for the CV provider", () => {
    const preset = base();
    preset.provider = "cv";
    preset.chains = [];
    preset.sigset = [];
    const result = validatePreset(preset);
    expect(result.ok).toBe(true);
  });

  it("requires the aim bone to exist in the bone list", () => {
    const preset = base();
    preset.aim.bone = "tail";
    const result = validatePreset(preset);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.issues.some((i) => /is not defined/.test(i.message))).toBe(true);
  });

  it("validates the serial and udp ports while letting sendinput and virtual carry anything", () => {
    const serial = base();
    serial.output = { sink: "serial", port: "USB3", hz: 125 };
    const badSerial = validatePreset(serial);
    expect(badSerial.ok).toBe(false);
    if (!badSerial.ok) expect(badSerial.issues.some((i) => /COM port/.test(i.message))).toBe(true);

    serial.output = { sink: "serial", port: "COM3@115200", hz: 125 };
    expect(validatePreset(serial).ok).toBe(true);

    const udp = base();
    udp.output = { sink: "udp", port: "localhost", hz: 60 };
    const badUdp = validatePreset(udp);
    expect(badUdp.ok).toBe(false);
    if (!badUdp.ok) expect(badUdp.issues.some((i) => /host:port/.test(i.message))).toBe(true);

    udp.output = { sink: "udp", port: "127.0.0.1:27015", hz: 60 };
    expect(validatePreset(udp).ok).toBe(true);
  });

  it("fails on garbage types instead of coercing", () => {
    const preset = base() as unknown as Record<string, unknown>;
    preset.aim = { ...(preset.aim as object), smoothing: "0.5" };
    expect(() => PresetSchema.parse(preset)).toThrow();
  });

  it("accepts optional dynamic fields on the entityList chain and omits them from seed presets", () => {
    const seed = base();
    for (const chain of seed.chains) {
      expect("countOffset" in chain).toBe(false);
      expect("maxSlots" in chain).toBe(false);
    }
    expect(validatePreset(seed).ok).toBe(true);

    const dynamic = base();
    const entity = dynamic.chains.find((c) => c.role === "entityList")!;
    entity.countOffset = 0x40;
    entity.maxSlots = 64;
    expect(validatePreset(dynamic).ok).toBe(true);

    // countOffset alone is valid; maxSlots defaults to layout.entityCount.
    const offsetOnly = base();
    offsetOnly.chains.find((c) => c.role === "entityList")!.countOffset = -8;
    expect(validatePreset(offsetOnly).ok).toBe(true);
  });

  it("rejects maxSlots without countOffset, out-of-range maxSlots and dynamic fields off entityList", () => {
    const noOffset = base();
    noOffset.chains.find((c) => c.role === "entityList")!.maxSlots = 32;
    const noOffsetResult = validatePreset(noOffset);
    expect(noOffsetResult.ok).toBe(false);
    if (!noOffsetResult.ok) expect(noOffsetResult.issues.some((i) => /maxSlots requires countOffset/.test(i.message))).toBe(true);

    const zero = base();
    const zeroEntity = zero.chains.find((c) => c.role === "entityList")!;
    zeroEntity.countOffset = 0;
    zeroEntity.maxSlots = 0;
    expect(validatePreset(zero).ok).toBe(false);

    const big = base();
    const bigEntity = big.chains.find((c) => c.role === "entityList")!;
    bigEntity.countOffset = 0;
    bigEntity.maxSlots = 4097;
    expect(validatePreset(big).ok).toBe(false);

    const wrongRole = base();
    wrongRole.chains.find((c) => c.role === "localPlayer")!.countOffset = 8;
    const wrongResult = validatePreset(wrongRole);
    expect(wrongResult.ok).toBe(false);
    if (!wrongResult.ok) expect(wrongResult.issues.some((i) => /Only the entityList chain/.test(i.message))).toBe(true);
  });
});

describe("preset migration", () => {
  it("upgrades a v0 preset (sigset map + raw offset arrays) to the current schema", () => {
    const legacy = {
      schemaVersion: 0,
      id: "preset_legacy",
      name: "Legacy build",
      game: "Old title",
      build: "0.9.1",
      process: "legacy.exe",
      module: "legacy.exe",
      sigset: {
        entity_list: "48 8B 05 ?? ?? ?? ??",
        view_matrix: "48 8D 15 ?? ?? ?? ??",
      },
      chains: {
        entityList: [0, 0x1a0, 0x18, 0x40],
        localPlayer: { sig: "entity_list", offsets: [0] },
        viewMatrix: { sig: "view_matrix", offsets: [0] },
      },
      layout: { stride: 0x220, entityCount: 64 },
      aim: { smoothing: 0.5, fovPx: 180 },
    };
    const migrated = migratePreset(legacy);
    expect(migrated.schemaVersion).toBe(CURRENT_SCHEMA_VERSION);
    expect(migrated.id).toBe("preset_legacy");
    expect(migrated.build).toBe("0.9.1");
    expect(migrated.sigset).toHaveLength(2);
    expect(migrated.sigset.every((s) => s.kind === "direct" && s.xrefOffset === null && s.addend === 0)).toBe(true);
    expect(migrated.sigset[0]!.label).toBe("entity list");

    const entity = migrated.chains.find((c) => c.role === "entityList");
    expect(entity).toBeDefined();
    expect(entity!.id).toBe("entity_list");
    expect(entity!.steps.map((s) => s.offset)).toEqual([0, 0x1a0, 0x18, 0x40]);
    // deref is implied between hops: everything but the last step dereferences
    expect(entity!.steps.map((s) => s.deref)).toEqual([true, true, true, false]);

    const view = migrated.chains.find((c) => c.role === "viewMatrix");
    expect(view!.id).toBe("view_matrix");
    expect(view!.signatureId).toBe("view_matrix");
    expect(view!.steps).toEqual([{ offset: 0, deref: false }]);

    expect(migrated.layout.stride).toBe(0x220);
    expect(migrated.layout.health).toBe(0);
    expect(migrated.layout.bonematrix).toBe(16);
    expect(migrated.aim.smoothing).toBe(0.5);
    expect(migrated.aim.maxStep).toBe(28);
    expect(migrated.aim.bone).toBe("head");
    expect(migrated.bones).toEqual([{ name: "head", index: 6 }]);
    expect(migrated.output).toEqual({ sink: "sendinput", port: "", hz: 60 });

    // and the migrated preset must satisfy the same schema the app uses everywhere
    const parsed = PresetSchema.safeParse(migrated);
    expect(parsed.success).toBe(true);
  });

  it("refuses presets written by a newer build instead of silently dropping fields", () => {
    expect(() => migratePreset({ schemaVersion: CURRENT_SCHEMA_VERSION + 1, id: "x" })).toThrow(/newer build/);
  });

  it("round-trips a current preset unchanged", () => {
    const preset = sandboxPreset();
    expect(migratePreset(structuredClone(preset))).toEqual(preset);
  });
});

describe("preset diff", () => {
  it("reports only the fields that changed and keeps nested paths readable", () => {
    const before = sandboxPreset();
    const after = structuredClone(before);
    after.aim.smoothing = 0.62;
    after.sigset[0]!.pattern = "48 8B 05 ?? ?? ?? ?? 48 85 C0 74 13";
    after.updatedAt = new Date(Date.now() + 60_000).toISOString();

    const entries = diffValues(before, after);
    const paths = entries.map((e) => e.path).sort();
    expect(paths).toEqual(["aim.smoothing", "sigset[sig_entity_list].pattern"]);
    const smoothing = entries.find((e) => e.path === "aim.smoothing");
    expect(smoothing).toEqual({ path: "aim.smoothing", before: "0.35", after: "0.62" });
  });

  it("returns nothing when only timestamps differ", () => {
    const before = sandboxPreset();
    const after = structuredClone(before);
    after.updatedAt = "2030-01-01T00:00:00.000Z";
    after.createdAt = "2030-01-01T00:00:00.000Z";
    expect(diffValues(before, after)).toEqual([]);
  });
});
