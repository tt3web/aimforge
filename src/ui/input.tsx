import * as React from "react";
import * as LabelPrimitive from "@radix-ui/react-label";
import { cn } from "@/lib/utils";

export interface InputProps extends React.InputHTMLAttributes<HTMLInputElement> {
  invalid?: boolean;
  mono?: boolean;
}

export const Input = React.forwardRef<HTMLInputElement, InputProps>(function Input({ className, invalid, mono, ...props }, ref) {
  return (
    <input
      ref={ref}
      className={cn(
        "h-8 w-full rounded-lg border border-line bg-surface-2 px-2.5 text-[13px] text-fg outline-none transition-[border-color,box-shadow] duration-150 placeholder:text-faint",
        "hover:border-line-strong focus:border-accent/70 focus:ring-2 focus:ring-accent/15",
        "disabled:cursor-not-allowed disabled:opacity-50",
        invalid && "border-danger/60 focus:border-danger focus:ring-danger/15",
        mono && "font-mono text-xs tracking-tight",
        className,
      )}
      {...props}
    />
  );
});

export const Textarea = React.forwardRef<HTMLTextAreaElement, React.TextareaHTMLAttributes<HTMLTextAreaElement> & { invalid?: boolean; mono?: boolean }>(
  function Textarea({ className, invalid, mono, ...props }, ref) {
    return (
      <textarea
        ref={ref}
        className={cn(
          "w-full rounded-lg border border-line bg-surface-2 px-2.5 py-2 text-[13px] leading-relaxed text-fg outline-none transition-[border-color,box-shadow] placeholder:text-faint",
          "hover:border-line-strong focus:border-accent/70 focus:ring-2 focus:ring-accent/15",
          invalid && "border-danger/60 focus:border-danger focus:ring-danger/15",
          mono && "font-mono text-xs",
          className,
        )}
        {...props}
      />
    );
  },
);

export const Label = React.forwardRef<HTMLLabelElement, React.ComponentPropsWithoutRef<typeof LabelPrimitive.Root>>(function Label(
  { className, ...props },
  ref,
) {
  return <LabelPrimitive.Root ref={ref} className={cn("text-[11px] font-medium text-muted select-none", className)} {...props} />;
});

export function Field({
  label,
  hint,
  error,
  htmlFor,
  children,
  className,
  action,
}: {
  label: string;
  hint?: string | null;
  error?: string | null;
  htmlFor?: string;
  children: React.ReactNode;
  className?: string;
  action?: React.ReactNode;
}) {
  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      <div className="flex items-center justify-between gap-2">
        <Label htmlFor={htmlFor}>{label}</Label>
        {action}
      </div>
      {children}
      {error ? (
        <p className="text-[11px] leading-snug text-danger">{error}</p>
      ) : hint ? (
        <p className="text-[11px] leading-snug text-faint">{hint}</p>
      ) : null}
    </div>
  );
}
