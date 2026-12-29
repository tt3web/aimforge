import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export function ScreenHeader({
  kicker,
  title,
  subtitle,
  actions,
  className,
}: {
  kicker: string;
  title: string;
  subtitle?: ReactNode;
  actions?: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex flex-wrap items-end justify-between gap-x-4 gap-y-3 pb-3.5", className)}>
      <div className="min-w-0">
        <div className="mb-1.5 flex items-center gap-2 text-[10px] font-semibold uppercase tracking-[0.18em] text-accent-2/80">
          <span className="h-px w-4 bg-accent-2/50" />
          {kicker}
        </div>
        <h1 className="text-[22px] font-semibold leading-none tracking-[-0.025em] text-fg">{title}</h1>
        {subtitle ? <p className="mt-2 max-w-[680px] text-[12px] leading-relaxed text-muted">{subtitle}</p> : null}
      </div>
      {actions ? <div className="flex flex-wrap items-center gap-2">{actions}</div> : null}
    </div>
  );
}
