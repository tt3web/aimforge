import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

const buttonVariants = cva(
  "relative inline-flex select-none items-center justify-center gap-1.5 whitespace-nowrap rounded-lg font-medium transition-[background-color,color,border-color,box-shadow,transform,opacity] duration-150 ease-out active:scale-[0.97] disabled:pointer-events-none disabled:opacity-40 disabled:saturate-50 disabled:shadow-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent [&_svg]:shrink-0",
  {
    variants: {
      variant: {
        default: "bg-accent text-white shadow-[0_8px_22px_-10px_rgba(124,92,255,0.9),inset_0_1px_0_rgba(255,255,255,0.18)] hover:bg-[#8b6dff]",
        secondary: "border border-line-strong bg-surface-2 text-fg hover:border-[#3d3d4d] hover:bg-[#1d1d27]",
        outline: "border border-line bg-transparent text-fg hover:border-line-strong hover:bg-surface-2",
        ghost: "text-muted hover:bg-surface-2 hover:text-fg",
        danger: "bg-danger/12 text-danger border border-danger/30 hover:bg-danger/20",
        ok: "bg-ok/12 text-ok border border-ok/30 hover:bg-ok/20",
        cyan: "bg-accent-2/10 text-accent-2 border border-accent-2/25 hover:bg-accent-2/20",
        link: "text-accent-2 underline-offset-4 hover:underline px-0",
      },
      size: {
        xs: "h-6 px-2 text-[11px] rounded-md [&_svg]:size-3",
        sm: "h-7 px-2.5 text-xs [&_svg]:size-3.5",
        default: "h-8 px-3 text-[13px] [&_svg]:size-4",
        lg: "h-10 px-4 text-sm rounded-xl [&_svg]:size-4",
        icon: "h-8 w-8 [&_svg]:size-4",
        "icon-sm": "h-7 w-7 rounded-md [&_svg]:size-3.5",
        "icon-xs": "h-6 w-6 rounded-md [&_svg]:size-3",
      },
    },
    defaultVariants: { variant: "secondary", size: "default" },
  },
);

export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement>, VariantProps<typeof buttonVariants> {
  loading?: boolean;
}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { className, variant, size, loading = false, disabled, children, type = "button", ...props },
  ref,
) {
  return (
    <button ref={ref} type={type} className={cn(buttonVariants({ variant, size }), className)} disabled={disabled || loading} {...props}>
      {loading ? <span className="size-3.5 animate-spin rounded-full border-[1.5px] border-current border-t-transparent" aria-hidden /> : null}
      {children}
    </button>
  );
});

export { buttonVariants };
