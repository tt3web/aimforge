import { Activity, AlertTriangle, CircleSlash, Cpu, Eye, Loader2, Radio, ScanEye, ShieldAlert, WifiOff } from "lucide-react";
import { Badge } from "@/ui/badge";
import { Kbd, StatusDot } from "@/ui/misc";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/ui/overlays";
import { PROVIDER_META, type EngineStatus, type Health, type Provider } from "@/schemas";
import { cn } from "@/lib/utils";
import { relativeTimeText, t } from "@/i18n";

export function ModeBadge({ mode, className }: { mode: Provider; className?: string }) {
  const variant = mode === "mem" ? "default" : mode === "cv" ? "cyan" : "warn";
  return (
    <Badge variant={variant} className={cn("px-1.5 py-[3px] text-[9.5px] tracking-[0.1em]", className)} title={t(`common.provider.${mode}.description`)}>
      {PROVIDER_META[mode].label}
    </Badge>
  );
}

export const HEALTH_META: Record<Health, { label: string; tone: "ok" | "warn" | "danger" | "muted"; color: string }> = {
  ok: {
    get label() {
      return t("shell.health.ok");
    },
    tone: "ok",
    color: "text-ok",
  },
  degraded: {
    get label() {
      return t("shell.health.degraded");
    },
    tone: "warn",
    color: "text-warn",
  },
  broken: {
    get label() {
      return t("shell.health.broken");
    },
    tone: "danger",
    color: "text-danger",
  },
  unknown: {
    get label() {
      return t("shell.health.unknown");
    },
    tone: "muted",
    color: "text-faint",
  },
};

export function HealthDot({ health, pulse = false, className }: { health: Health; pulse?: boolean; className?: string }) {
  const meta = HEALTH_META[health];
  return <StatusDot tone={meta.tone === "muted" ? "muted" : meta.tone} pulse={pulse && health === "ok"} className={className} />;
}

export function VerifiedStamp({ iso, health, now }: { iso: string | null; health: Health; now?: number }) {
  return (
    <span className={cn("inline-flex items-center gap-1.5 font-mono text-[10.5px] tracking-tight", HEALTH_META[health].color)}>
      <HealthDot health={health} />
      {iso ? t("shell.atoms.verified", { when: relativeTimeText(iso, now) }) : t("shell.atoms.neverVerified")}
    </span>
  );
}

export function HotkeyHint({ keys, label }: { keys: string; label: string }) {
  return (
    <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[11px] text-muted">
      <Kbd>{keys}</Kbd>
      <span>{label}</span>
    </span>
  );
}

interface PillMeta {
  label: string;
  tone: "ok" | "warn" | "danger" | "accent" | "cyan" | "muted";
  icon: React.ReactNode;
  pulse: boolean;
}

export function enginePillMeta(status: EngineStatus): PillMeta {
  switch (status.kind) {
    case "connected":
      return { label: status.running ? t("shell.atoms.connectedLive") : t("shell.atoms.connected"), tone: "ok", icon: <Radio className="size-3" />, pulse: true };
    case "signature_broken":
      return { label: t("shell.atoms.signatureBroken"), tone: "danger", icon: <ShieldAlert className="size-3" />, pulse: false };
    case "game_not_found":
      return { label: t("shell.atoms.gameNotFound"), tone: "warn", icon: <WifiOff className="size-3" />, pulse: false };
    case "model_missing":
      return { label: t("shell.atoms.modelMissing"), tone: "warn", icon: <ScanEye className="size-3" />, pulse: false };
    case "searching":
      return { label: t("shell.atoms.searching"), tone: "cyan", icon: <Loader2 className="size-3 animate-spin" />, pulse: false };
    case "error":
      return { label: t("shell.atoms.engineError"), tone: "danger", icon: <AlertTriangle className="size-3" />, pulse: false };
    case "idle":
    default:
      return { label: t("common.idle"), tone: "muted", icon: <CircleSlash className="size-3" />, pulse: false };
  }
}

const PILL_CLASSES: Record<PillMeta["tone"], string> = {
  ok: "border-ok/25 bg-ok/[0.08] text-[#7cebc4]",
  warn: "border-warn/25 bg-warn/[0.08] text-warn",
  danger: "border-danger/30 bg-danger/[0.09] text-danger",
  accent: "border-accent/30 bg-accent/[0.1] text-[#b6a4ff]",
  cyan: "border-accent-2/25 bg-accent-2/[0.08] text-accent-2",
  muted: "border-line bg-surface-2 text-muted",
};

export function EnginePill({ status, className, compact = false }: { status: EngineStatus; className?: string; compact?: boolean }) {
  const meta = enginePillMeta(status);
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <div
          role="status"
          aria-live="polite"
          className={cn(
            "inline-flex h-7 select-none items-center gap-1.5 rounded-full border px-2.5 text-[11.5px] font-medium transition-colors duration-200",
            PILL_CLASSES[meta.tone],
            className,
          )}
        >
          <StatusDot tone={meta.tone === "muted" ? "muted" : meta.tone} pulse={meta.pulse} />
          <span className="[&_svg]:size-3">{compact ? null : meta.icon}</span>
          <span className="whitespace-nowrap">{meta.label}</span>
        </div>
      </TooltipTrigger>
      <TooltipContent side="bottom" className="max-w-[320px]">
        <p className="font-medium text-fg">{meta.label}</p>
        {status.message ? <p className="mt-0.5 text-muted">{status.message}</p> : null}
        {status.processName ? (
          <p className="mt-1 font-mono text-[10.5px] text-faint">
            {status.processName}
            {status.simulated ? t("shell.atoms.simulatedSuffix") : status.pid ? ` · pid ${status.pid}` : ""}
          </p>
        ) : (
          <p className="mt-0.5 text-muted">{t("shell.atoms.nothingAttached")}</p>
        )}
        {status.signaturesTotal > 0 ? (
          <p className="mt-1 text-[10.5px] text-faint">
            {t("shell.atoms.signaturesResolved", { ok: status.signaturesOk, total: status.signaturesTotal })}
          </p>
        ) : null}
      </TooltipContent>
    </Tooltip>
  );
}

export function LiveBadge({ running }: { running: boolean }) {
  if (!running) return null;
  return (
    <Badge variant="ok" className="gap-1">
      <Activity className="size-2.5" />
      {t("shell.atoms.live")}
    </Badge>
  );
}

export function TargetGlyph({ enemy, dead, hidden }: { enemy: boolean; dead: boolean; hidden: boolean }) {
  if (dead) return <Cpu className="size-3 text-faint" />;
  if (hidden) return <Eye className="size-3 text-faint" />;
  return <StatusDot tone={enemy ? "danger" : "ok"} className={enemy ? "" : "opacity-80"} />;
}
