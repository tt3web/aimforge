import { useEffect, useRef, useState } from "react";
import type { AimConfig } from "@/schemas";
import { INITIAL_PREVIEW_STATE, previewTargetsAt, stepPreview, type PreviewSimState } from "@/lib/preview";
import { usePrefersReducedMotion } from "@/lib/hooks";
import { cn } from "@/lib/utils";
import { t } from "@/i18n";

interface AimPreviewProps {
  aim: AimConfig;
  className?: string;
  /** When true the preview keeps its last frame paused (used when a real run streams telemetry instead). */
  paused?: boolean;
}

const COLORS = {
  bg: "#09090f",
  grid: "rgba(255,255,255,0.045)",
  fov: "#7c5cff",
  cyan: "#22d3ee",
  enemy: "#f87171",
  ally: "#34d399",
  fg: "#ececf2",
  muted: "#8a8a9a",
  faint: "#3b3b4b",
};

/**
 * Live aim preview: an animated canvas at 60fps that reacts immediately to the
 * aim sliders (smoothing, deadzone, FOV, max step, prediction). It runs the
 * same selection + correction maths as the engine's AimRuntime.
 */
export function AimPreview({ aim, className, paused = false }: AimPreviewProps) {
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const aimRef = useRef(aim);
  aimRef.current = aim;
  const pausedRef = useRef(paused);
  pausedRef.current = paused;
  const reduce = usePrefersReducedMotion();
  const [locked, setLocked] = useState(false);
  const [resetting, setResetting] = useState(0);

  useEffect(() => {
    const wrap = wrapRef.current;
    const canvas = canvasRef.current;
    if (!wrap || !canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    let width = 0;
    let height = 0;
    let raf = 0;
    let lastT = 0;
    let clock = 0;
    let state: PreviewSimState = { ...INITIAL_PREVIEW_STATE };
    let lockedRef = false;
    let firstFrame = true;

    const resize = () => {
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      width = wrap.clientWidth;
      height = wrap.clientHeight;
      canvas.width = Math.max(1, Math.round(width * dpr));
      canvas.height = Math.max(1, Math.round(height * dpr));
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };

    const draw = (currentAim: AimConfig, targetId: number | null) => {
      const W = width;
      const H = height;
      if (W === 0 || H === 0) return;
      const cx = W / 2;
      const cy = H / 2;
      const scale = H / 1080;
      const targets = previewTargetsAt(clock, currentAim.fovPx);

      ctx.clearRect(0, 0, W, H);
      const bg = ctx.createRadialGradient(cx, cy, 0, cx, cy, Math.max(W, H) * 0.72);
      bg.addColorStop(0, "#121222");
      bg.addColorStop(0.55, "#0b0b14");
      bg.addColorStop(1, COLORS.bg);
      ctx.fillStyle = bg;
      ctx.fillRect(0, 0, W, H);

      // dotted grid
      ctx.fillStyle = COLORS.grid;
      for (let gx = 14; gx < W; gx += 22) {
        for (let gy = 14; gy < H; gy += 22) {
          ctx.fillRect(gx, gy, 1, 1);
        }
      }

      // FOV ring around the screen centre
      const fovR = currentAim.fovPx * scale;
      ctx.beginPath();
      ctx.arc(cx, cy, fovR, 0, Math.PI * 2);
      ctx.fillStyle = "rgba(124,92,255,0.055)";
      ctx.fill();
      ctx.setLineDash([5, 5]);
      ctx.strokeStyle = "rgba(124,92,255,0.62)";
      ctx.lineWidth = 1.2;
      ctx.stroke();
      ctx.setLineDash([]);
      // FOV ticks
      ctx.strokeStyle = "rgba(148,124,255,0.65)";
      ctx.lineWidth = 1.4;
      for (let i = 0; i < 4; i += 1) {
        const a = (Math.PI / 2) * i;
        const r1 = fovR - 1;
        const r2 = fovR + 7;
        ctx.beginPath();
        ctx.moveTo(cx + Math.cos(a) * r1, cy + Math.sin(a) * r1);
        ctx.lineTo(cx + Math.cos(a) * r2, cy + Math.sin(a) * r2);
        ctx.stroke();
      }

      // Deadzone ring around the sight
      const sx = cx + state.sightX * scale;
      const sy = cy + state.sightY * scale;
      const dzR = currentAim.deadzonePx * scale;
      if (dzR > 1.5) {
        ctx.beginPath();
        ctx.arc(sx, sy, dzR, 0, Math.PI * 2);
        ctx.strokeStyle = "rgba(236,236,242,0.22)";
        ctx.lineWidth = 1;
        ctx.stroke();
      }

      // targets
      for (const tg of targets) {
        const px = cx + tg.x * scale;
        const py = cy + tg.y * scale;
        if (px < -24 || px > W + 24 || py < -24 || py > H + 24) continue;
        const isTarget = targetId === tg.spec.id;
        const dim = !tg.inFov;
        const color = tg.spec.enemy ? COLORS.enemy : COLORS.ally;
        ctx.globalAlpha = dim ? 0.32 : isTarget ? 1 : 0.82;

        if (isTarget) {
          // bracketed reticle + line from the sight
          const r = 13;
          ctx.strokeStyle = COLORS.cyan;
          ctx.lineWidth = 1.6;
          ctx.beginPath();
          for (const [dx, dy] of [
            [-1, -1],
            [1, -1],
            [-1, 1],
            [1, 1],
          ] as const) {
            ctx.moveTo(px + dx * r, py + dy * r - dy * 4);
            ctx.lineTo(px + dx * r, py + dy * r);
            ctx.lineTo(px + dx * r - dx * 4, py + dy * r);
          }
          ctx.stroke();
          ctx.setLineDash([3, 4]);
          ctx.strokeStyle = "rgba(34,211,238,0.4)";
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.moveTo(sx, sy);
          ctx.lineTo(px, py);
          ctx.stroke();
          ctx.setLineDash([]);
        }

        // body marker: enemy = diamond, ally = circle
        ctx.beginPath();
        if (tg.spec.enemy) {
          ctx.moveTo(px, py - 8);
          ctx.lineTo(px + 8, py);
          ctx.lineTo(px, py + 8);
          ctx.lineTo(px - 8, py);
          ctx.closePath();
          ctx.fillStyle = "rgba(248,113,113,0.16)";
          ctx.fill();
          ctx.strokeStyle = color;
          ctx.lineWidth = 1.7;
          ctx.stroke();
        } else {
          ctx.arc(px, py, 7, 0, Math.PI * 2);
          ctx.fillStyle = "rgba(52,211,153,0.14)";
          ctx.fill();
          ctx.strokeStyle = color;
          ctx.lineWidth = 1.7;
          ctx.stroke();
        }
        // health pip
        ctx.globalAlpha = dim ? 0.3 : 0.9;
        ctx.fillStyle = "rgba(255,255,255,0.14)";
        ctx.fillRect(px - 11, py + 12, 22, 2.5);
        ctx.fillStyle = color;
        ctx.fillRect(px - 11, py + 12, 22 * clampLocal(tg.spec.id), 2.5);
        ctx.globalAlpha = 1;
      }

      // sight (what the aim step is nudging) — accent crosshair
      ctx.strokeStyle = lockedRef ? COLORS.cyan : "#a48fff";
      ctx.lineWidth = 1.7;
      ctx.beginPath();
      ctx.moveTo(sx - 10, sy);
      ctx.lineTo(sx - 3, sy);
      ctx.moveTo(sx + 3, sy);
      ctx.lineTo(sx + 10, sy);
      ctx.moveTo(sx, sy - 10);
      ctx.lineTo(sx, sy - 3);
      ctx.moveTo(sx, sy + 3);
      ctx.lineTo(sx, sy + 10);
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(sx, sy, 1.7, 0, Math.PI * 2);
      ctx.fillStyle = lockedRef ? COLORS.cyan : "#a48fff";
      ctx.fill();

      // fixed screen centre marker (the game's own crosshair)
      if (Math.hypot(state.sightX, state.sightY) * scale > 14) {
        ctx.strokeStyle = "rgba(236,236,242,0.28)";
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(cx - 5, cy);
        ctx.lineTo(cx + 5, cy);
        ctx.moveTo(cx, cy - 5);
        ctx.lineTo(cx, cy + 5);
        ctx.stroke();
      }

      // HUD text
      ctx.font = "500 10px 'JetBrains Mono Variable', ui-monospace, monospace";
      ctx.fillStyle = "rgba(236,236,242,0.55)";
      ctx.fillText(t("shell.preview.hudFov", { px: Math.round(currentAim.fovPx) }), 12, H - 12);
      ctx.textAlign = "right";
      ctx.fillStyle = lockedRef ? "rgba(34,211,238,0.9)" : "rgba(236,236,242,0.45)";
      ctx.fillText(lockedRef ? t("shell.preview.hudTracking", { px: Math.hypot(state.sightX, state.sightY).toFixed(0) }) : t("shell.preview.hudNoTarget"), W - 12, H - 12);
      ctx.textAlign = "left";
    };

    const frame = (now: number) => {
      const currentAim = aimRef.current;
      if (lastT === 0) lastT = now;
      const dt = Math.min(0.05, (now - lastT) / 1000);
      lastT = now;
      if (!pausedRef.current) {
        if (firstFrame) {
          clock = 1.6;
          firstFrame = false;
        } else {
          clock += dt;
        }
        const targets = previewTargetsAt(clock, currentAim.fovPx);
        const step = stepPreview(state, targets, currentAim, clock);
        state = step.state;
        if (step.locked !== lockedRef) {
          lockedRef = step.locked;
          setLocked(step.locked);
        }
        draw(currentAim, step.targetId);
      }
      raf = requestAnimationFrame(frame);
    };

    resize();
    const ro = new ResizeObserver(() => {
      resize();
      draw(aimRef.current, state.targetId);
    });
    ro.observe(wrap);

    if (reduce) {
      clock = 1.6;
      const targets = previewTargetsAt(clock, aimRef.current.fovPx);
      const step = stepPreview(state, targets, aimRef.current, clock);
      state = step.state;
      lockedRef = step.locked;
      setLocked(step.locked);
      draw(aimRef.current, step.targetId);
    } else {
      raf = requestAnimationFrame(frame);
    }

    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
    };
  }, [reduce, resetting]);

  // redraw on aim changes while paused or reduced-motion
  useEffect(() => {
    if (!reduce && !paused) return;
    const canvas = canvasRef.current;
    const wrap = wrapRef.current;
    if (canvas && wrap) {
      // trigger a fresh static frame
      setResetting((n) => n + 1);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [aim.smoothing, aim.deadzonePx, aim.fovPx, aim.maxStep, aim.predictMs, reduce, paused]);

  return (
    <div ref={wrapRef} className={cn("relative aspect-[16/10] w-full overflow-hidden rounded-xl border border-line bg-[#09090f]", className)}>
      <canvas ref={canvasRef} className="absolute inset-0 block" aria-label={t("shell.preview.canvasAria")} role="img" />
      <div className="pointer-events-none absolute left-2.5 top-2.5 flex items-center gap-1.5">
        <span className="glass inline-flex h-5 items-center gap-1.5 rounded-md border border-white/10 px-1.5 text-[9px] font-semibold uppercase tracking-[0.12em] text-white/85">
          <span className={cn("size-1.5 rounded-full", locked ? "animate-pulse-dot bg-accent-2" : "bg-white/35")} />
          {t("shell.preview.live")}
        </span>
      </div>
      <div className="pointer-events-none absolute right-2.5 top-2.5">
        <span className="glass inline-flex h-5 items-center rounded-md border border-white/10 px-1.5 font-mono text-[9px] uppercase tracking-[0.1em] text-white/60">
          {locked ? t("shell.preview.locked") : t("shell.preview.scanning")}
        </span>
      </div>
    </div>
  );
}

function clampLocal(id: number): number {
  const values = [0.92, 0.64, 0.78, 0.55, 0.48, 0.86];
  return values[id % values.length] ?? 0.7;
}
