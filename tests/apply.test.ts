import { describe, expect, it } from "vitest";
import { DEFAULT_AIM_TUNING, DEFAULT_SETTINGS, SettingsSchema, validatePreset } from "@/schemas";
import type { ApplyOverview, ApplyResult } from "@/lib/ipc";
import { createMockBridge } from "@/lib/mock";
import { sandboxPreset } from "@/lib/seed";

describe("apply contract", () => {
  it("fills manifestUrl and aimTuning defaults for settings saved by an older build", () => {
    const legacy = { ...DEFAULT_SETTINGS } as Record<string, unknown>;
    delete legacy.manifestUrl;
    delete legacy.aimTuning;
    const parsed = SettingsSchema.parse(legacy);
    expect(parsed.manifestUrl).toBe("");
    expect(parsed.aimTuning).toEqual(DEFAULT_AIM_TUNING);

    const partial = SettingsSchema.parse({ ...legacy, aimTuning: { smoothing: 0.5 } });
    expect(partial.aimTuning).toEqual({ smoothing: 0.5, fovPx: 300, maxStep: 40, predictMs: 30 });
  });

  it("accepts the angle sink with yaw/pitch offsets and rejects offsets on other sinks", () => {
    const angle = structuredClone(sandboxPreset());
    angle.output = { sink: "angle", port: "", hz: 60 };
    angle.angle = { yawOffset: 16, pitchOffset: 20 };
    expect(validatePreset(angle)).toEqual({ ok: true });

    const misplaced = structuredClone(sandboxPreset());
    misplaced.angle = { yawOffset: 16, pitchOffset: 20 };
    const result = validatePreset(misplaced);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.issues.some((issue) => issue.path === "angle")).toBe(true);
  });

  it("serves apply_overview and flips an applied game to green/running in the preview bridge", async () => {
    const bridge = createMockBridge();
    const overview = await bridge.invoke<ApplyOverview>("apply_overview", {});
    expect(overview.hz).toBe(DEFAULT_SETTINGS.defaultHz);
    expect(overview.tuning).toEqual(DEFAULT_AIM_TUNING);
    expect(overview.games.length).toBeGreaterThan(0);
    expect(overview.games.every((game) => game.title && game.process && game.detail)).toBe(true);
    expect(new Set(overview.games.map((game) => game.state))).toEqual(new Set(["green", "yellow", "red"]));

    const target = overview.games.find((game) => game.state === "yellow") ?? overview.games[0]!;
    const result = await bridge.invoke<ApplyResult>("apply_game", { gameId: target.gameId });
    expect(result.gameId).toBe(target.gameId);
    expect(result.state).toBe("green");
    expect(result.running).toBe(true);
    expect(result.message.length).toBeGreaterThan(0);

    const after = await bridge.invoke<ApplyOverview>("apply_overview", {});
    const row = after.games.find((game) => game.gameId === target.gameId);
    expect(row?.state).toBe("green");
    expect(row?.detail).toBe(result.message);
  });

  it("persists the Ajustes fields through settings_set and reflects them in apply_overview", async () => {
    const bridge = createMockBridge();
    const next = {
      ...DEFAULT_SETTINGS,
      defaultHz: 250,
      aimTuning: { smoothing: 0.6, fovPx: 480, maxStep: 80, predictMs: 45 },
      hotkeys: { ...DEFAULT_SETTINGS.hotkeys, toggle: "F4", holdAim: "mouse4", panic: "F10" },
      manifestUrl: "https://example.test/manifest.json",
    };
    const saved = await bridge.invoke<typeof next>("settings_set", { settings: next });
    expect(saved.aimTuning).toEqual(next.aimTuning);
    const overview = await bridge.invoke<ApplyOverview>("apply_overview", {});
    expect(overview.hz).toBe(250);
    expect(overview.tuning).toEqual(next.aimTuning);
    expect(overview.hotkeys).toEqual({ toggle: "F4", holdAim: "mouse4", panic: "F10" });
    expect(overview.manifestUrl).toBe("https://example.test/manifest.json");
  });
});
