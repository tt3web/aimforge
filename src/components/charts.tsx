import { useId, type ReactNode } from "react";
import { cn } from "@/lib/utils";
import { t } from "@/i18n";

/* ------------------------------------------------------------------ */
/*  Sparkline                                                          */
/* ------------------------------------------------------------------ */

const TONES: Record<string, { stroke: string; from: string; to: string }> = {
  accent: { stroke: "#9d85ff", from: "rgba(124,92,255,0.35)", to: "rgba(124,92,255,0)" },
  cyan: { stroke: "#22d3ee", from: "rgba(34,211,238,0.32)", to: "rgba(34,211,238,0)" },
  ok: { stroke: "#34d399", from: "rgba(52,211,153,0.32)", to: "rgba(52,211,153,0)" },
  warn: { stroke: "#fbbf24", from: "rgba(251,191,36,0.3)", to: "rgba(251,191,36,0)" },
  danger: { stroke: "#f87171", from: "rgba(248,113,113,0.3)", to: "rgba(248,113,113,0)" },
};

export function Sparkline({
  values,
  className,
  tone = "accent",
  height = 56,
  baseline = 0,
  max: maxOverride,
  showArea = true,
  emptyLabel = t("shell.charts.noSamples"),
}: {
  values: number[];
  className?: string;
  tone?: keyof typeof TONES;
  height?: number;
  baseline?: number;
  max?: number;
  showArea?: boolean;
  emptyLabel?: string;
}) {
  const gradientId = useId();
  const w = 300;
  const h = height;
  const hasData = values.length >= 2;
  const maxVal = Math.max(maxOverride ?? 0, baseline, ...values) || 1;
  const minVal = Math.min(0, ...values);
  const range = maxVal - minVal || 1;
  const padY = 6;
  const points = hasData
    ? values.map((v, i) => {
        const x = (i / (values.length - 1)) * w;
        const y = padY + (1 - (v - minVal) / range) * (h - padY * 2);
        return [x, y] as const;
      })
    : [];
  const line = points.map(([x, y], i) => `${i === 0 ? "M" : "L"}${x.toFixed(1)} ${y.toFixed(1)}`).join(" ");
  const area = hasData ? `${line} L${w} ${h} L0 ${h} Z` : "";
  const colors = TONES[tone] ?? TONES.accent!;
  return (
    <div className={cn("relative w-full", className)} style={{ height }}>
      {hasData ? (
        <svg viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" className="size-full overflow-visible" aria-hidden>
          <defs>
            <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor={colors.from} />
              <stop offset="1" stopColor={colors.to} />
            </linearGradient>
          </defs>
          <line x1="0" x2={w} y1={h - padY} y2={h - padY} stroke="#24242e" strokeWidth="1" strokeDasharray="2 4" vectorEffect="non-scaling-stroke" />
          {showArea ? <path d={area} fill={`url(#${gradientId})`} /> : null}
          <path d={line} fill="none" stroke={colors.stroke} strokeWidth="1.6" strokeLinejoin="round" strokeLinecap="round" vectorEffect="non-scaling-stroke" />
        </svg>
      ) : (
        <div className="flex size-full items-center justify-center rounded-lg border border-dashed border-line text-[10.5px] text-faint">{emptyLabel}</div>
      )}
    </div>
  );
}

/* ------------------------------------------------------------------ */
/*  Ring gauge                                                         */
/* ------------------------------------------------------------------ */

export function RingGauge({
  value,
  max = 100,
  size = 92,
  stroke = 7,
  tone = "accent",
  children,
  "aria-label": ariaLabel,
}: {
  value: number;
  max?: number;
  size?: number;
  stroke?: number;
  tone?: "accent" | "ok" | "cyan" | "warn" | "danger";
  children?: ReactNode;
  "aria-label"?: string;
}) {
  const gradientId = useId();
  const pct = Math.max(0, Math.min(1, max === 0 ? 0 : value / max));
  const r = (size - stroke) / 2;
  const c = 2 * Math.PI * r;
  const colors: Record<string, [string, string]> = {
    accent: ["#8f73ff", "#22d3ee"],
    ok: ["#34d399", "#22d3ee"],
    cyan: ["#22d3ee", "#7c5cff"],
    warn: ["#fbbf24", "#f97316"],
    danger: ["#f87171", "#fbbf24"],
  };
  const [from, to] = colors[tone] ?? colors.accent!;
  return (
    <div className="relative inline-flex items-center justify-center" style={{ width: size, height: size }} role="img" aria-label={ariaLabel ?? `${Math.round(pct * 100)}%`}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} className="-rotate-90">
        <defs>
          <linearGradient id={gradientId} x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor={from} />
            <stop offset="1" stopColor={to} />
          </linearGradient>
        </defs>
        <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="#1d1d27" strokeWidth={stroke} />
        <circle
          cx={size / 2}
          cy={size / 2}
          r={r}
          fill="none"
          stroke={`url(#${gradientId})`}
          strokeWidth={stroke}
          strokeLinecap="round"
          strokeDasharray={`${Math.max(0.001, c * pct)} ${c}`}
          className="transition-[stroke-dasharray] duration-500 ease-out"
        />
      </svg>
      <div className="absolute inset-0 flex flex-col items-center justify-center">{children}</div>
    </div>
  );
}

/* ------------------------------------------------------------------ */
/*  Mini bars                                                          */
/* ------------------------------------------------------------------ */

export function MiniBars({ values, className, tone = "accent" }: { values: number[]; className?: string; tone?: "accent" | "cyan" | "ok" }) {
  const max = Math.max(1, ...values);
  const color = tone === "cyan" ? "bg-accent-2/70" : tone === "ok" ? "bg-ok/70" : "bg-accent/70";
  return (
    <div className={cn("flex h-10 items-end gap-[3px]", className)} aria-hidden>
      {values.map((v, i) => (
        <span key={i} className={cn("flex-1 rounded-[2px] transition-[height] duration-300", color, i === values.length - 1 && "opacity-100")} style={{ height: `${Math.max(8, (v / max) * 100)}%`, opacity: 0.35 + (v / max) * 0.65 }} />
      ))}
    </div>
  );
}
