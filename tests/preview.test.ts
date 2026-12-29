import { describe, expect, it } from "vitest";
import { INITIAL_PREVIEW_STATE, PREVIEW_TARGETS, previewTargetsAt, stepPreview, type PreviewTarget, type PreviewTargetSpec } from "@/lib/preview";
import { sandboxPreset } from "@/lib/seed";

function target(id: number, x: number, y: number, enemy = true): PreviewTarget {
  const spec: PreviewTargetSpec = { id, x, y, ax: 0, ay: 0, wx: 0, wy: 0, phase: 0, enemy };
  const distancePx = Math.hypot(x, y);
  return { spec, x, y, inFov: true, distancePx };
}

const aim = sandboxPreset().aim;

describe("preview target field", () => {
  it("moves targets over time and flags who is inside the FOV circle", () => {
    const a = previewTargetsAt(0, 240);
    const b = previewTargetsAt(3.5, 240);
    expect(a).toHaveLength(PREVIEW_TARGETS.length);
    expect(previewTargetsAt(0, 240)).toEqual(a);
    expect(a.some((t) => Math.abs(t.x - b[a.indexOf(t)]!.x) > 1)).toBe(true);
    for (const t of previewTargetsAt(1, 240)) {
      expect(t.inFov).toBe(t.distancePx <= 240);
    }
    expect(previewTargetsAt(1, 10).every((t) => !t.inFov)).toBe(true);
  });

  it("always has at least one enemy and one ally", () => {
    expect(PREVIEW_TARGETS.some((t) => t.enemy)).toBe(true);
    expect(PREVIEW_TARGETS.some((t) => !t.enemy)).toBe(true);
  });
});

describe("stepPreview — selection", () => {
  it("does nothing when no enemy is inside the FOV", () => {
    const outOfFov: PreviewTarget = { ...target(0, 40, 0), inFov: false };
    const step = stepPreview(INITIAL_PREVIEW_STATE, [outOfFov], { ...aim, fovPx: 20 }, 0);
    expect(step).toMatchObject({ dx: 0, dy: 0, targetId: null, locked: false });
    expect(step.state.sightX).toBe(0);
    expect(step.state.prev).toBeNull();
  });

  it("ignores allies even when they are closer", () => {
    const ally = target(0, 10, 0, false);
    const enemy = target(1, -80, 0, true);
    const step = stepPreview(INITIAL_PREVIEW_STATE, [ally, enemy], { ...aim, smoothing: 0, maxStep: 999 }, 0);
    expect(step.targetId).toBe(1);
    expect(step.dx).toBeLessThan(0);
  });

  it("locks the nearest eligible enemy", () => {
    const far = target(0, 200, 0);
    const near = target(1, -60, 0);
    const step = stepPreview(INITIAL_PREVIEW_STATE, [far, near], { ...aim, smoothing: 0, maxStep: 999 }, 0);
    expect(step.targetId).toBe(1);
    expect(step.dx).toBeCloseTo(-60, 5);
  });
});

describe("stepPreview — correction curve", () => {
  it("moves the crosshair toward the target scaled by (1 - smoothing)", () => {
    const tg = target(0, -120, 0);
    const fast = stepPreview(INITIAL_PREVIEW_STATE, [tg], { ...aim, smoothing: 0, maxStep: 999 }, 0);
    const slow = stepPreview(INITIAL_PREVIEW_STATE, [tg], { ...aim, smoothing: 0.85, maxStep: 999 }, 0);
    expect(fast.dx).toBeCloseTo(-120, 5);
    expect(slow.dx).toBeCloseTo(-120 * 0.15, 5);
    expect(Math.abs(slow.dx)).toBeLessThan(Math.abs(fast.dx));
    expect(fast.state.sightX).toBeCloseTo(-120, 5);
    expect(slow.state.sightX).toBeCloseTo(-18, 5);
  });

  it("clamps the correction to maxStep in both axes", () => {
    const step = stepPreview(INITIAL_PREVIEW_STATE, [target(0, 300, -180)], { ...aim, smoothing: 0, maxStep: 28 }, 0);
    expect(step.dx).toBe(28);
    expect(step.dy).toBe(-28);
  });

  it("suppresses micro corrections inside the deadzone", () => {
    const inside = stepPreview(INITIAL_PREVIEW_STATE, [target(0, 2, 0)], { ...aim, smoothing: 0, deadzonePx: 3 }, 0);
    expect(inside.dx).toBe(0);
    expect(inside.dy).toBe(0);
    expect(inside.locked).toBe(true);
    expect(inside.targetId).toBe(0);

    const outside = stepPreview(INITIAL_PREVIEW_STATE, [target(0, 6, 0)], { ...aim, smoothing: 0, deadzonePx: 3 }, 0);
    expect(outside.dx).toBeCloseTo(6, 5);
  });

  it("extrapolates target velocity by predictMs only when the target is the same as last tick", () => {
    const moving = { ...aim, smoothing: 0, maxStep: 999, deadzonePx: 0, predictMs: 100 };
    const first = stepPreview(INITIAL_PREVIEW_STATE, [target(0, 100, 0)], moving, 0);
    expect(first.dx).toBeCloseTo(100, 5);

    // same target, moved +40 px in 100 ms → 400 px/s → +40 px of prediction
    const second = stepPreview(first.state, [target(0, 140, 0)], moving, 0.1);
    expect(second.dx).toBeCloseTo(40 + 40, 5);

    // zero prediction gives the plain delta
    const noPredict = stepPreview(first.state, [target(0, 140, 0)], { ...moving, predictMs: 0 }, 0.1);
    expect(noPredict.dx).toBeCloseTo(40, 5);

    // switching target drops the velocity estimate: plain delta from the current sight (100 → 140)
    const switched = stepPreview(first.state, [target(1, 140, 0)], moving, 0.1);
    expect(switched.targetId).toBe(1);
    expect(switched.dx).toBeCloseTo(40, 5);
  });

  it("keeps the sight at the corrected position across ticks", () => {
    let state = INITIAL_PREVIEW_STATE;
    const cfg = { ...aim, smoothing: 0.5, maxStep: 40, deadzonePx: 1, predictMs: 0 };
    let totalDx = 0;
    for (let i = 0; i < 12; i += 1) {
      const step = stepPreview(state, [target(0, -200, 0)], cfg, i * 0.016);
      state = step.state;
      totalDx += step.dx;
    }
    expect(state.sightX).toBeCloseTo(totalDx, 6);
    expect(state.sightX).toBeLessThan(-150); // converged toward -200 without overshooting
    expect(state.sightX).toBeGreaterThanOrEqual(-200);
  });

  it("stays deterministic for the same inputs", () => {
    const targets = previewTargetsAt(2.25, 240);
    expect(stepPreview(INITIAL_PREVIEW_STATE, targets, aim, 2.25)).toEqual(stepPreview(INITIAL_PREVIEW_STATE, targets, aim, 2.25));
  });
});
