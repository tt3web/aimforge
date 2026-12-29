import type { AimConfig } from "@/schemas";

export interface PreviewTargetSpec {
  id: number;
  /** base position in game pixels relative to the screen centre (1920×1080 space) */
  x: number;
  y: number;
  /** oscillation amplitudes in game pixels */
  ax: number;
  ay: number;
  /** angular speeds (rad/s) */
  wx: number;
  wy: number;
  phase: number;
  enemy: boolean;
}

export const PREVIEW_TARGETS: PreviewTargetSpec[] = [
  { id: 0, x: -330, y: -96, ax: 70, ay: 46, wx: 0.42, wy: 0.61, phase: 0.2, enemy: true },
  { id: 1, x: 288, y: -138, ax: 58, ay: 54, wx: 0.33, wy: 0.5, phase: 1.4, enemy: true },
  { id: 2, x: 128, y: 118, ax: 84, ay: 38, wx: 0.5, wy: 0.72, phase: 2.6, enemy: true },
  { id: 3, x: -196, y: 142, ax: 46, ay: 42, wx: 0.37, wy: 0.55, phase: 3.9, enemy: false },
  { id: 4, x: 420, y: 66, ax: 54, ay: 60, wx: 0.44, wy: 0.48, phase: 5.1, enemy: true },
  { id: 5, x: -70, y: -190, ax: 96, ay: 30, wx: 0.29, wy: 0.66, phase: 0.9, enemy: true },
];

export interface PreviewTarget {
  spec: PreviewTargetSpec;
  x: number;
  y: number;
  inFov: boolean;
  distancePx: number;
}

export function previewTargetsAt(t: number, fovPx: number): PreviewTarget[] {
  return PREVIEW_TARGETS.map((spec) => {
    const x = spec.x + spec.ax * Math.sin(t * spec.wx + spec.phase);
    const y = spec.y + spec.ay * Math.sin(t * spec.wy + spec.phase * 1.3 + 1);
    const distancePx = Math.hypot(x, y);
    return { spec, x, y, inFov: distancePx <= fovPx, distancePx };
  });
}

export interface PreviewSimState {
  /** crosshair offset from the screen centre, in game pixels */
  sightX: number;
  sightY: number;
  targetId: number | null;
  prev: { id: number; x: number; y: number; t: number } | null;
}

export const INITIAL_PREVIEW_STATE: PreviewSimState = { sightX: 0, sightY: 0, targetId: null, prev: null };

export interface PreviewStep {
  state: PreviewSimState;
  /** movement applied this tick, in game pixels (also the sight delta) */
  dx: number;
  dy: number;
  targetId: number | null;
  locked: boolean;
}

/**
 * One tick of the preview crosshair — mirrors the Rust AimRuntime: nearest
 * eligible enemy inside the FOV ring is selected, the deadzone suppresses
 * micro-corrections, target velocity is extrapolated by predictMs and the
 * resulting correction is scaled by (1 - smoothing) and clamped to maxStep.
 */
export function stepPreview(state: PreviewSimState, targets: PreviewTarget[], aim: AimConfig, t: number): PreviewStep {
  const eligible = targets.filter((tg) => tg.spec.enemy && tg.inFov).sort((a, b) => a.distancePx - b.distancePx);
  const chosen = eligible[0] ?? null;
  if (!chosen) {
    return { state: { sightX: state.sightX, sightY: state.sightY, targetId: null, prev: null }, dx: 0, dy: 0, targetId: null, locked: false };
  }
  const sameTarget = state.targetId === chosen.spec.id;
  const deltaX = chosen.x - state.sightX;
  const deltaY = chosen.y - state.sightY;
  const dist = Math.hypot(deltaX, deltaY);
  let dx = 0;
  let dy = 0;
  if (dist > aim.deadzonePx) {
    let vx = 0;
    let vy = 0;
    if (sameTarget && state.prev) {
      const dt = Math.min(0.25, Math.max(0.001, t - state.prev.t));
      vx = Math.max(-4000, Math.min(4000, (chosen.x - state.prev.x) / dt));
      vy = Math.max(-4000, Math.min(4000, (chosen.y - state.prev.y) / dt));
    }
    const predict = aim.predictMs / 1000;
    const predictedX = deltaX + vx * predict;
    const predictedY = deltaY + vy * predict;
    const k = Math.max(0.02, 1 - Math.max(0, Math.min(0.98, aim.smoothing)));
    dx = Math.max(-aim.maxStep, Math.min(aim.maxStep, predictedX * k));
    dy = Math.max(-aim.maxStep, Math.min(aim.maxStep, predictedY * k));
  }
  return {
    state: {
      sightX: state.sightX + dx,
      sightY: state.sightY + dy,
      targetId: chosen.spec.id,
      prev: { id: chosen.spec.id, x: chosen.x, y: chosen.y, t },
    },
    dx,
    dy,
    targetId: chosen.spec.id,
    locked: true,
  };
}
