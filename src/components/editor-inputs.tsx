import { useEffect, useState } from "react";
import { X } from "lucide-react";
import { Input } from "@/ui/input";
import { Badge } from "@/ui/badge";
import { cn, offsetPlain, parseOffset } from "@/lib/utils";
import { tokenizeAob, type ChainRole } from "@/schemas";
import { t } from "@/i18n";

/** Hex/decimal offset field. Commits parsed integers on blur or Enter. */
export function OffsetInput({
  value,
  onChange,
  className,
  ariaLabel,
  invalid,
  disabled,
  id,
}: {
  value: number;
  onChange: (value: number) => void;
  className?: string;
  ariaLabel?: string;
  invalid?: boolean;
  disabled?: boolean;
  id?: string;
}) {
  const [text, setText] = useState(() => offsetPlain(value));
  const [localInvalid, setLocalInvalid] = useState(false);

  useEffect(() => {
    setText(offsetPlain(value));
    setLocalInvalid(false);
  }, [value]);

  const commit = () => {
    const parsed = parseOffset(text);
    if (parsed === null) {
      setLocalInvalid(true);
      return;
    }
    setLocalInvalid(false);
    setText(offsetPlain(parsed));
    if (parsed !== value) onChange(parsed);
  };

  return (
    <Input
      id={id}
      aria-label={ariaLabel}
      value={text}
      mono
      invalid={invalid || localInvalid}
      disabled={disabled}
      spellCheck={false}
      autoComplete="off"
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          commit();
          (e.target as HTMLInputElement).blur();
        } else if (e.key === "Escape") {
          setText(offsetPlain(value));
          setLocalInvalid(false);
        }
      }}
      className={cn("h-8 text-right text-[12px]", className)}
    />
  );
}

/** Colourised AOB tokens: exact bytes in fg, wildcards in cyan, nibble wildcards in warn. */
export function AobTokens({ pattern, className }: { pattern: string; className?: string }) {
  const tokens = tokenizeAob(pattern);
  if (tokens.length === 0) return null;
  return (
    <div className={cn("flex flex-wrap gap-x-1 gap-y-0.5 font-mono text-[10px] leading-none", className)} aria-hidden>
      {tokens.map((token, i) => {
        const cls = /^[0-9a-fA-F]{2}$/.test(token) ? "text-fg/80" : token.includes("?") ? "text-accent-2" : "text-danger";
        return (
          <span key={i} className={cls}>
            {token}
          </span>
        );
      })}
    </div>
  );
}

const ROLE_TONE: Record<ChainRole, "default" | "cyan" | "ok" | "muted"> = {
  entityList: "default",
  localPlayer: "cyan",
  viewMatrix: "ok",
  custom: "muted",
};

export function RoleBadge({ role }: { role: ChainRole }) {
  const label =
    role === "entityList"
      ? t("shell.role.entityList")
      : role === "localPlayer"
        ? t("shell.role.localPlayer")
        : role === "viewMatrix"
          ? t("shell.role.viewMatrix")
          : t("shell.role.custom");
  return (
    <Badge variant={ROLE_TONE[role]} className="shrink-0 text-[9px] tracking-[0.08em]">
      {label}
    </Badge>
  );
}

/** A small sub-card header with a remove button, used for signature and chain rows. */
export function ItemHeader({
  children,
  onRemove,
  removeLabel,
  className,
}: {
  children: React.ReactNode;
  onRemove: () => void;
  removeLabel: string;
  className?: string;
}) {
  return (
    <div className={cn("flex items-center justify-between gap-2", className)}>
      <div className="flex min-w-0 flex-1 items-center gap-2">{children}</div>
      <button
        type="button"
        aria-label={removeLabel}
        title={removeLabel}
        onClick={onRemove}
        className="flex size-6 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-danger/10 hover:text-danger"
      >
        <X className="size-3.5" />
      </button>
    </div>
  );
}

export function MonoChip({ children, className, title }: { children: React.ReactNode; className?: string; title?: string }) {
  return (
    <span className={cn("inline-flex h-5 max-w-full items-center truncate rounded border border-line bg-surface-2 px-1.5 font-mono text-[10px] text-muted", className)} title={title}>
      {children}
    </span>
  );
}
