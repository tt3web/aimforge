import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

const badgeVariants = cva(
  "inline-flex items-center gap-1 whitespace-nowrap rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase leading-none tracking-[0.08em]",
  {
    variants: {
      variant: {
        default: "border-accent/30 bg-accent/12 text-[#b6a4ff]",
        muted: "border-line bg-surface-2 text-muted",
        ok: "border-ok/25 bg-ok/10 text-ok",
        warn: "border-warn/25 bg-warn/10 text-warn",
        danger: "border-danger/25 bg-danger/10 text-danger",
        cyan: "border-accent-2/25 bg-accent-2/10 text-accent-2",
        outline: "border-line-strong bg-transparent text-muted",
        solid: "border-transparent bg-fg text-bg",
      },
    },
    defaultVariants: { variant: "muted" },
  },
);

export interface BadgeProps extends React.HTMLAttributes<HTMLSpanElement>, VariantProps<typeof badgeVariants> {}

export function Badge({ className, variant, ...props }: BadgeProps) {
  return <span className={cn(badgeVariants({ variant }), className)} {...props} />;
}

export { badgeVariants };
