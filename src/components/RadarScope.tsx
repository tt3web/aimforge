import { useId } from "react";
import type { TargetView } from "@/schemas";
import { cn } from "@/lib/utils";
import { t as translate } from "@/i18n";

const SIZE = 640;
const C = SIZE / 2;
const R = 296; // ring radius = 540 game px (half of a 1080p screen)
const SCALE = R / 540;

/**
 * Top-down screen-space radar: each dot is an entity projected relative to the
 * crosshair. The ring is the aim FOV radius; the sweep is decorative (never
 * implies direction — it only marks the scope as live).
 */
export function RadarScope({ targets, fovPx, targetIndex, live, className }: { targets: TargetView[]; fovPx: number; targetIndex: number | null; live: boolean; className?: string }) {
  const gradientId = useId();
  const fovR = Math.min(R * 1.05, Math.max(8, fovPx * SCALE));

  const placed = targets.map((t) => {
    const rawX = t.x * SCALE;
    const rawY = t.y * SCALE;
    const dist = Math.hypot(rawX, rawY);
    const clampK = dist > R - 14 ? (R - 14) / dist : 1;
    return { t, px: C + rawX * clampK, py: C + rawY * clampK, clamped: clampK < 1, size: Math.max(3, Math.min(8.5, 7.5 - t.depth / 520)) };
  });

  const order = [...placed].sort((a, b) => Number(a.t.index === targetIndex) - Number(b.t.index === targetIndex) || Number(a.t.enemy) - Number(b.t.enemy));

  return (
    <div className={cn("relative h-full w-full", className)}>
      <svg viewBox={`0 0 ${SIZE} ${SIZE}`} className="size-full" role="img" aria-label={translate("shell.radar.aria", { count: targets.length, radius: Math.round(fovPx) })}>
        <defs>
          <radialGradient id={`${gradientId}-bg`} cx="50%" cy="50%" r="50%">
            <stop offset="0" stopColor="#14142a" stopOpacity="0.9" />
            <stop offset="0.65" stopColor="#0d0d18" stopOpacity="0.9" />
            <stop offset="1" stopColor="#0a0a12" stopOpacity="0.4" />
          </radialGradient>
          <linearGradient id={`${gradientId}-sweep`} x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" stopColor="#7c5cff" stopOpacity="0.34" />
            <stop offset="1" stopColor="#7c5cff" stopOpacity="0" />
          </linearGradient>
          <radialGradient id={`${gradientId}-fov`} cx="50%" cy="50%" r="50%">
            <stop offset="0.7" stopColor="#7c5cff" stopOpacity="0.05" />
            <stop offset="1" stopColor="#7c5cff" stopOpacity="0.14" />
          </radialGradient>
        </defs>

        <circle cx={C} cy={C} r={R + 22} fill={`url(#${gradientId}-bg)`} stroke="#1d1d29" strokeWidth="1" />
        <circle cx={C} cy={C} r={R} fill="none" stroke="#262634" strokeWidth="1.4" />
        <circle cx={C} cy={C} r={R * 0.66} fill="none" stroke="#1c1c27" strokeWidth="1" strokeDasharray="2 6" />
        <circle cx={C} cy={C} r={R * 0.33} fill="none" stroke="#1c1c27" strokeWidth="1" strokeDasharray="2 6" />

        {/* axes */}
        <g stroke="#22222f" strokeWidth="1">
          <line x1={C - R} y1={C} x2={C + R} y2={C} />
          <line x1={C} y1={C - R} x2={C} y2={C + R} />
        </g>
        {[0.33, 0.66, 1].map((k) => (
          <g key={k} fontFamily="'JetBrains Mono Variable', monospace" fontSize="10" fill="#5d5d6c">
            <text x={C + 6} y={C - R * k - 4}>
              {Math.round(540 * k)} px
            </text>
            <text x={C + R + 8} y={C - R * k + 4} textAnchor="start">
              {Math.round(540 * k)}
            </text>
          </g>
        ))}

        {/* FOV ring */}
        <circle cx={C} cy={C} r={fovR} fill={`url(#${gradientId}-fov)`} stroke="#7c5cff" strokeOpacity="0.75" strokeWidth="1.6" strokeDasharray="6 5" />
        <g fill="#a48fff" fontFamily="'JetBrains Mono Variable', monospace" fontSize="10">
          <text x={C} y={C - fovR - 7} textAnchor="middle">
            FOV {Math.round(fovPx)} px
          </text>
        </g>

        {/* rotating sweep (decorative; paused by prefers-reduced-motion) */}
        {live ? (
          <g className="origin-center animate-spin-slow" style={{ transformBox: "fill-box", transformOrigin: "center" }}>
            <path d={`M ${C} ${C} L ${C + R - 6} ${C - 30} A ${R - 6} ${R - 6} 0 0 0 ${C + R - 6} ${C + 30} Z`} fill={`url(#${gradientId}-sweep)`} opacity="0.55" />
            <line x1={C} y1={C} x2={C + R - 6} y2={C} stroke="#8f73ff" strokeOpacity="0.5" strokeWidth="1.2" />
          </g>
        ) : null}

        {/* entities */}
        {order.map(({ t, px, py, clamped, size }) => {
          const locked = t.index === targetIndex;
          const dead = t.health <= 0;
          const dim = dead || !t.visible;
          const color = dead || !t.visible ? "#4a4a5a" : t.enemy ? "#f87171" : "#34d399";
          return (
            <g key={t.index} opacity={dim ? 0.55 : t.inFov ? 1 : 0.5}>
              {locked ? (
                <>
                  <circle cx={px} cy={py} r={size + 9} fill="none" stroke="#22d3ee" strokeWidth="1.4" strokeDasharray="4 3" className="origin-center animate-spin-slow" style={{ transformBox: "fill-box", transformOrigin: "center" }} />
                  <line x1={C} y1={C} x2={px} y2={py} stroke="#22d3ee" strokeOpacity="0.55" strokeWidth="1.1" strokeDasharray="3 4" />
                </>
              ) : null}
              {dead ? (
                <g stroke={color} strokeWidth="1.6">
                  <line x1={px - 3.2} y1={py - 3.2} x2={px + 3.2} y2={py + 3.2} />
                  <line x1={px + 3.2} y1={py - 3.2} x2={px - 3.2} y2={py + 3.2} />
                </g>
              ) : !t.visible ? (
                <circle cx={px} cy={py} r={Math.max(2.6, size * 0.62)} fill="none" stroke={color} strokeWidth="1.3" />
              ) : t.enemy ? (
                <>
                  <circle cx={px} cy={py} r={size + 4.5} fill="#f87171" opacity="0.16" />
                  <circle cx={px} cy={py} r={size * 0.72} fill="#f87171" stroke="#fecaca" strokeWidth="0.8" />
                  {t.inFov ? <circle cx={px} cy={py} r={size + 2} fill="none" stroke="#f87171" strokeOpacity="0.4" strokeWidth="1" /> : null}
                </>
              ) : (
                <rect x={px - size * 0.62} y={py - size * 0.62} width={size * 1.24} height={size * 1.24} rx="1.6" fill="#34d399" opacity="0.92" />
              )}
              {!dim && t.enemy ? (
                <text x={px + size + 5} y={py + 3.5} fontFamily="'JetBrains Mono Variable', monospace" fontSize="9.5" fill={locked ? "#a5f3fc" : "#c9c9d6"} opacity={0.9}>
                  {t.index}
                  {locked ? translate("shell.radar.lockSuffix") : ""}
                  {clamped ? " ↗" : ""}
                </text>
              ) : null}
            </g>
          );
        })}

        {/* crosshair (screen centre) */}
        <g>
          <line x1={C - 14} y1={C} x2={C - 4} y2={C} stroke="#ececf2" strokeWidth="1.5" />
          <line x1={C + 4} y1={C} x2={C + 14} y2={C} stroke="#ececf2" strokeWidth="1.5" />
          <line x1={C} y1={C - 14} x2={C} y2={C - 4} stroke="#ececf2" strokeWidth="1.5" />
          <line x1={C} y1={C + 4} x2={C} y2={C + 14} stroke="#ececf2" strokeWidth="1.5" />
          <circle cx={C} cy={C} r="2.2" fill="#ececf2" />
          <circle cx={C} cy={C} r="7" fill="none" stroke="#ececf2" strokeOpacity="0.25" strokeWidth="1" />
        </g>
      </svg>
      {!live ? (
        <div className="absolute inset-0 flex items-center justify-center rounded-2xl bg-bg/40">
          <span className="glass rounded-full border border-line-strong px-3 py-1 text-[11px] text-muted">{translate("shell.radar.feedPaused")}</span>
        </div>
      ) : null}
    </div>
  );
}
