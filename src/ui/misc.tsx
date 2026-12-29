import * as React from "react";
import { motion } from "motion/react";
import { cn } from "@/lib/utils";
import { useCountUp } from "@/lib/hooks";

/* ------------------------------------------------------------------ */
/*  Skeleton                                                           */
/* ------------------------------------------------------------------ */

export function Skeleton({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div
      className={cn(
        "animate-shimmer rounded-lg bg-[linear-gradient(90deg,#14141b_0%,#1e1e29_40%,#14141b_80%)] bg-[length:320px_100%] bg-no-repeat",
        className,
      )}
      aria-hidden
      {...props}
    />
  );
}

/* ------------------------------------------------------------------ */
/*  Kbd                                                                */
/* ------------------------------------------------------------------ */

export function Kbd({ className, children, ...props }: React.HTMLAttributes<HTMLElement>) {
  return (
    <kbd
      className={cn(
        "inline-flex h-[18px] min-w-[18px] items-center justify-center rounded-[5px] border border-line-strong bg-surface-2 px-1 font-mono text-[10px] font-medium leading-none text-muted shadow-[0_1px_0_#0b0b0f]",
        className,
      )}
      {...props}
    >
      {children}
    </kbd>
  );
}

/* ------------------------------------------------------------------ */
/*  Empty state                                                        */
/* ------------------------------------------------------------------ */

export function EmptyState({
  icon,
  title,
  description,
  action,
  secondary,
  className,
}: {
  icon: React.ReactNode;
  title: string;
  description: string;
  action?: React.ReactNode;
  secondary?: React.ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex flex-col items-center justify-center rounded-2xl border border-dashed border-line-strong/70 bg-surface/40 px-6 py-10 text-center", className)}>
      <div className="mb-3 flex size-11 items-center justify-center rounded-xl border border-line-strong bg-surface-2 text-accent-2 shadow-[inset_0_1px_0_rgba(255,255,255,0.05)] [&_svg]:size-5">
        {icon}
      </div>
      <h3 className="text-[14px] font-semibold tracking-[-0.01em] text-fg">{title}</h3>
      <p className="mt-1 max-w-[380px] text-balance text-xs leading-relaxed text-muted">{description}</p>
      {action ? <div className="mt-4 flex items-center gap-2">{action}</div> : null}
      {secondary ? <div className="mt-2 text-[11px] text-faint">{secondary}</div> : null}
    </div>
  );
}

/* ------------------------------------------------------------------ */
/*  Progress bar                                                       */
/* ------------------------------------------------------------------ */

export function Progress({
  value,
  className,
  tone = "accent",
  "aria-label": ariaLabel,
}: {
  value: number;
  className?: string;
  tone?: "accent" | "ok" | "warn" | "danger" | "cyan";
  "aria-label"?: string;
}) {
  const pct = Math.max(0, Math.min(100, value));
  const toneClass = {
    accent: "from-accent to-[#9d85ff]",
    ok: "from-ok to-[#6ee7b7]",
    warn: "from-warn to-[#fde68a]",
    danger: "from-danger to-[#fca5a5]",
    cyan: "from-accent-2 to-[#67e8f9]",
  }[tone];
  return (
    <div role="progressbar" aria-label={ariaLabel} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(pct)} className={cn("h-1.5 w-full overflow-hidden rounded-full bg-[#1e1e28]", className)}>
      <div className={cn("h-full rounded-full bg-gradient-to-r transition-[width] duration-300 ease-out", toneClass)} style={{ width: `${pct}%` }} />
    </div>
  );
}

/* ------------------------------------------------------------------ */
/*  Animated number                                                    */
/* ------------------------------------------------------------------ */

export function NumberTicker({
  value,
  decimals = 0,
  suffix = "",
  prefix = "",
  className,
  durationMs,
}: {
  value: number;
  decimals?: number;
  suffix?: string;
  prefix?: string;
  className?: string;
  durationMs?: number;
}) {
  const display = useCountUp(value, { decimals, durationMs });
  return (
    <span className={cn("font-num tabular-nums", className)}>
      {prefix}
      {display.toFixed(decimals)}
      {suffix}
    </span>
  );
}

/* ------------------------------------------------------------------ */
/*  Status dot (pulsing when active)                                   */
/* ------------------------------------------------------------------ */

export function StatusDot({ tone = "muted", pulse = false, className }: { tone?: "ok" | "warn" | "danger" | "accent" | "cyan" | "muted"; pulse?: boolean; className?: string }) {
  const color = {
    ok: "bg-ok",
    warn: "bg-warn",
    danger: "bg-danger",
    accent: "bg-accent",
    cyan: "bg-accent-2",
    muted: "bg-faint",
  }[tone];
  const glow = {
    ok: "shadow-[0_0_0_3px_rgba(52,211,153,0.16)]",
    warn: "shadow-[0_0_0_3px_rgba(251,191,36,0.16)]",
    danger: "shadow-[0_0_0_3px_rgba(248,113,113,0.16)]",
    accent: "shadow-[0_0_0_3px_rgba(124,92,255,0.2)]",
    cyan: "shadow-[0_0_0_3px_rgba(34,211,238,0.16)]",
    muted: "",
  }[tone];
  return (
    <span className={cn("relative inline-flex size-[7px] shrink-0 rounded-full", color, glow, className)}>
      {pulse ? <span className={cn("absolute inset-0 animate-pulse-dot rounded-full", color)} /> : null}
    </span>
  );
}

/* ------------------------------------------------------------------ */
/*  Reveal wrapper (subtle entrance)                                   */
/* ------------------------------------------------------------------ */

export function Reveal({ children, delay = 0, className }: { children: React.ReactNode; delay?: number; className?: string }) {
  return (
    <motion.div
      initial={{ opacity: 0, y: 8 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.22, ease: [0.165, 0.84, 0.44, 1], delay }}
      className={className}
    >
      {children}
    </motion.div>
  );
}
