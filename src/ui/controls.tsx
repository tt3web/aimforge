import * as React from "react";
import * as SelectPrimitive from "@radix-ui/react-select";
import * as SliderPrimitive from "@radix-ui/react-slider";
import * as SwitchPrimitive from "@radix-ui/react-switch";
import { Check, ChevronDown } from "lucide-react";
import { motion } from "motion/react";
import { cn } from "@/lib/utils";
import { t } from "@/i18n";

/* ------------------------------------------------------------------ */
/*  Select                                                             */
/* ------------------------------------------------------------------ */

export interface SelectOption<T extends string = string> {
  value: T;
  label: string;
  disabled?: boolean;
}

export interface SelectProps<T extends string = string> {
  value: T;
  onValueChange: (value: T) => void;
  options: ReadonlyArray<SelectOption<T>>;
  placeholder?: string;
  className?: string;
  mono?: boolean;
  id?: string;
  disabled?: boolean;
  invalid?: boolean;
  triggerRef?: React.Ref<HTMLButtonElement>;
  "aria-label"?: string;
}

export function Select<T extends string = string>({
  value,
  onValueChange,
  options,
  placeholder,
  className,
  mono,
  id,
  disabled,
  invalid,
  triggerRef,
  "aria-label": ariaLabel,
}: SelectProps<T>) {
  return (
    <SelectPrimitive.Root value={value} onValueChange={(v) => onValueChange(v as T)} disabled={disabled}>
      <SelectPrimitive.Trigger
        ref={triggerRef}
        id={id}
        aria-label={ariaLabel}
        className={cn(
          "flex h-8 w-full items-center justify-between gap-2 rounded-lg border border-line bg-surface-2 px-2.5 text-left text-[13px] text-fg outline-none transition-[border-color,box-shadow]",
          "hover:border-line-strong focus-visible:border-accent/70 focus-visible:ring-2 focus-visible:ring-accent/15 data-[state=open]:border-accent/60",
          "disabled:opacity-50",
          invalid && "border-danger/60",
          mono && "font-mono text-xs",
          className,
        )}
      >
        <SelectPrimitive.Value placeholder={<span className="text-faint">{placeholder ?? t("shell.select.placeholder")}</span>} />
        <SelectPrimitive.Icon>
          <ChevronDown className="size-3.5 text-faint" />
        </SelectPrimitive.Icon>
      </SelectPrimitive.Trigger>
      <SelectPrimitive.Portal>
        <SelectPrimitive.Content
          position="popper"
          sideOffset={6}
          className="glass-strong z-[80] max-h-72 min-w-[var(--radix-select-trigger-width)] overflow-hidden rounded-xl border border-line-strong p-1 shadow-pop data-[state=open]:animate-fade-up"
        >
          <SelectPrimitive.Viewport>
            {options.map((option) => (
              <SelectPrimitive.Item
                key={option.value}
                value={option.value}
                disabled={option.disabled}
                className={cn(
                  "relative flex h-7 cursor-pointer select-none items-center rounded-md px-2 pr-7 text-[12.5px] text-fg outline-none",
                  "data-[highlighted]:bg-surface-2 data-[highlighted]:text-fg data-[disabled]:pointer-events-none data-[disabled]:opacity-40 data-[state=checked]:text-fg",
                )}
              >
                <SelectPrimitive.ItemText>{option.label}</SelectPrimitive.ItemText>
                <SelectPrimitive.ItemIndicator className="absolute right-2">
                  <Check className="size-3.5 text-accent-2" />
                </SelectPrimitive.ItemIndicator>
              </SelectPrimitive.Item>
            ))}
          </SelectPrimitive.Viewport>
        </SelectPrimitive.Content>
      </SelectPrimitive.Portal>
    </SelectPrimitive.Root>
  );
}

/* ------------------------------------------------------------------ */
/*  Slider                                                             */
/* ------------------------------------------------------------------ */

export interface SliderProps {
  value: number;
  onValueChange: (value: number) => void;
  min?: number;
  max?: number;
  step?: number;
  disabled?: boolean;
  className?: string;
  id?: string;
  "aria-label"?: string;
  accent?: "accent" | "cyan";
}

export function Slider({ value, onValueChange, min = 0, max = 100, step = 1, disabled, className, accent = "accent", id, "aria-label": ariaLabel }: SliderProps) {
  return (
    <SliderPrimitive.Root
      className={cn("relative flex h-5 w-full touch-none select-none items-center data-[disabled]:opacity-40", className)}
      value={[value]}
      min={min}
      max={max}
      step={step}
      disabled={disabled}
      onValueChange={(v) => {
        const next = v[0];
        if (typeof next === "number") onValueChange(next);
      }}
    >
      <SliderPrimitive.Track className="relative h-[5px] w-full grow overflow-hidden rounded-full bg-[#22222c]">
        <SliderPrimitive.Range
          className={cn("absolute h-full rounded-full", accent === "accent" ? "bg-gradient-to-r from-accent to-[#9d85ff]" : "bg-gradient-to-r from-accent-2 to-[#67e8f9]")}
        />
      </SliderPrimitive.Track>
      <SliderPrimitive.Thumb
        id={id}
        aria-label={ariaLabel}
        className={cn(
          "block size-[15px] rounded-full border-[3px] bg-white shadow-[0_2px_8px_rgba(0,0,0,0.5)] outline-none transition-transform duration-150 hover:scale-110 focus-visible:ring-2 focus-visible:ring-accent/50 active:scale-95",
          accent === "accent" ? "border-accent" : "border-accent-2",
        )}
      />
    </SliderPrimitive.Root>
  );
}

/* ------------------------------------------------------------------ */
/*  Switch                                                             */
/* ------------------------------------------------------------------ */

export function Switch({
  checked,
  onCheckedChange,
  disabled,
  id,
  "aria-label": ariaLabel,
}: {
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  disabled?: boolean;
  id?: string;
  "aria-label"?: string;
}) {
  return (
    <SwitchPrimitive.Root
      id={id}
      aria-label={ariaLabel}
      checked={checked}
      onCheckedChange={onCheckedChange}
      disabled={disabled}
      className={cn(
        "peer inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full border border-transparent p-[2px] outline-none transition-colors duration-150",
        "focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-45",
        "data-[state=checked]:bg-accent data-[state=unchecked]:bg-[#2b2b38]",
      )}
    >
      <SwitchPrimitive.Thumb className="pointer-events-none block size-[13px] rounded-full bg-white shadow transition-transform duration-150 data-[state=checked]:translate-x-[14px] data-[state=unchecked]:translate-x-0" />
    </SwitchPrimitive.Root>
  );
}

/* ------------------------------------------------------------------ */
/*  Segmented control with a sliding indicator                         */
/* ------------------------------------------------------------------ */

export interface SegmentedOption<T extends string> {
  value: T;
  label: React.ReactNode;
  disabled?: boolean;
}

export function Segmented<T extends string>({
  value,
  onChange,
  options,
  className,
  size = "md",
  layoutGroup,
  "aria-label": ariaLabel,
}: {
  value: T;
  onChange: (value: T) => void;
  options: ReadonlyArray<SegmentedOption<T>>;
  className?: string;
  size?: "sm" | "md";
  layoutGroup: string;
  "aria-label"?: string;
}) {
  return (
    <div role="tablist" aria-label={ariaLabel} className={cn("inline-flex items-center gap-0.5 rounded-lg border border-line bg-surface p-0.5", className)}>
      {options.map((option) => {
        const active = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            role="tab"
            aria-selected={active}
            disabled={option.disabled}
            onClick={() => onChange(option.value)}
            className={cn(
              "relative isolate inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-md px-2.5 font-medium transition-colors duration-150 disabled:opacity-40",
              size === "sm" ? "h-6 text-[11px]" : "h-7 text-xs",
              active ? "text-fg" : "text-muted hover:text-fg",
            )}
          >
            {active ? (
              <motion.span
                layoutId={`segmented-${layoutGroup}`}
                className="absolute inset-0 -z-10 rounded-md border border-line-strong bg-surface-2 shadow-[inset_0_1px_0_rgba(255,255,255,0.04)]"
                transition={{ type: "spring", bounce: 0.12, duration: 0.32 }}
              />
            ) : null}
            {option.label}
          </button>
        );
      })}
    </div>
  );
}
