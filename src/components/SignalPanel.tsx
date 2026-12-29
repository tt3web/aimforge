import { ArrowUpRight, Gauge, Radio, SlidersHorizontal } from "lucide-react";
import { Card, SectionLabel } from "@/ui/card";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { NumberTicker } from "@/ui/misc";
import { RingGauge, Sparkline } from "./charts";
import { EnginePill } from "./atoms";
import { useEngineStore } from "@/stores/engine";
import { useAppStore } from "@/stores/app";
import { usePresets, useSessions } from "@/lib/queries";
import { formatDuration } from "@/lib/utils";
import { relativeTimeText, t } from "@/i18n";

export function SignalPanel() {
  const telemetry = useEngineStore((s) => s.telemetry);
  const status = useEngineStore((s) => s.status);
  const navigate = useAppStore((s) => s.navigate);
  const presets = usePresets().data ?? [];
  const sessions = useSessions().data ?? [];
  const preset = presets.find((p) => p.id === (telemetry.presetId ?? status.presetId)) ?? null;
  const total = telemetry.signaturesTotal || status.signaturesTotal;
  const ok = telemetry.signaturesTotal ? telemetry.signaturesOk : status.signaturesOk;
  const coverage = total > 0 ? ok / total : 0;
  const targets = telemetry.targets;
  const enemies = targets.filter((t) => t.enemy && t.visible);
  const inFov = enemies.filter((t) => t.inFov).length;
  const lockedIndex = telemetry.targetIndex;
  const gaugeTone = total === 0 ? "accent" : coverage === 1 ? "ok" : "warn";

  return (
    <div className="flex flex-col gap-3">
      <Card className="overflow-hidden">
        <div className="flex items-center justify-between gap-2 px-4 pt-3.5">
          <SectionLabel>{t("shell.signal.engineTelemetry")}</SectionLabel>
          <EnginePill status={status} compact />
        </div>
        <div className="flex items-center gap-4 px-4 pb-1 pt-3">
          <RingGauge value={total === 0 ? 0 : coverage * 100} size={92} stroke={7} tone={gaugeTone} aria-label={t("shell.signal.signatureHealthAria", { pct: Math.round(coverage * 100) })}>
            <NumberTicker value={total === 0 ? 0 : coverage * 100} className="text-[19px] font-semibold tabular-nums tracking-[-0.03em] text-fg" />
            <span className="mt-0.5 text-[9px] font-semibold uppercase tracking-[0.12em] text-faint">{t("shell.signal.sigHealth")}</span>
          </RingGauge>
          <div className="grid min-w-0 flex-1 grid-cols-2 gap-x-3 gap-y-3">
            <Stat label={t("shell.signal.targets")} value={String(targets.length)} hint={t("shell.signal.enemiesHint", { count: enemies.length })} />
            <Stat
              label={t("shell.signal.locked")}
              value={lockedIndex === null ? "—" : `#${lockedIndex}`}
              hint={inFov > 0 ? t("shell.signal.inFovHint", { count: inFov }) : t("shell.signal.noneInFov")}
            />
            <Stat label={t("shell.signal.tick")} value={telemetry.running ? `${telemetry.tickMs.toFixed(2)}` : "—"} unit="ms" hint={telemetry.running ? `${telemetry.tickHz} Hz` : t("shell.signal.idleHint")} />
            <Stat
              label={t("shell.signal.uptime")}
              value={telemetry.running ? formatDuration(telemetry.uptimeMs) : "—"}
              hint={telemetry.running ? t("shell.signal.ticksHint", { count: telemetry.tick.toLocaleString() }) : t("shell.signal.noRun")}
            />
          </div>
        </div>
        <div className="px-4 pb-2 pt-3">
          <div className="mb-1.5 flex items-center justify-between">
            <span className="text-[10.5px] font-medium text-muted">{t("shell.signal.tickTime")}</span>
            <span className="font-mono text-[10.5px] text-faint">
              {telemetry.running ? `p95 ${telemetry.p95TickMs.toFixed(2)} ms` : t("shell.signal.awaitingRun")}
            </span>
          </div>
          <Sparkline values={telemetry.sample} tone={telemetry.running ? "cyan" : "accent"} height={52} max={1} emptyLabel={t("shell.signal.sparkEmpty")} />
        </div>
        <div className="grid grid-cols-3 divide-x divide-line border-t border-line bg-surface-2/40 text-center">
          <FooterStat label={t("shell.signal.dropped")} value={telemetry.droppedFrames} />
          <FooterStat label={t("shell.signal.readErr")} value={telemetry.readErrors} danger={telemetry.readErrors > 0} />
          <FooterStat label={t("shell.signal.packets")} value={telemetry.sentPackets} />
        </div>
      </Card>

      <Card className="overflow-hidden">
        <div className="flex items-center justify-between gap-2 px-4 pb-2.5 pt-3.5">
          <SectionLabel>{t("shell.signal.aimProfile")}</SectionLabel>
          {telemetry.running && preset ? (
            <Badge variant="ok" className="gap-1">
              <Radio className="size-2.5" />
              {t("shell.atoms.live")}
            </Badge>
          ) : null}
        </div>
        {preset ? (
          <>
            <div className="px-4">
              <p className="truncate text-[13px] font-medium text-fg">{preset.name}</p>
              <p className="mt-0.5 truncate font-mono text-[10.5px] text-faint">
                {preset.build} · {preset.aim.bone} · {preset.output.hz} Hz
              </p>
            </div>
            <div className="space-y-2.5 px-4 pb-3 pt-3">
              <Meter label={t("shell.signal.smoothing")} display={preset.aim.smoothing.toFixed(2)} ratio={preset.aim.smoothing / 0.98} tone="accent" />
              <Meter label="FOV" display={`${preset.aim.fovPx} px`} ratio={preset.aim.fovPx / 480} tone="cyan" />
              <Meter label={t("shell.signal.maxStep")} display={`${preset.aim.maxStep.toFixed(1)} px`} ratio={preset.aim.maxStep / 80} tone="accent" />
              <Meter label={t("shell.signal.predict")} display={`${preset.aim.predictMs} ms`} ratio={preset.aim.predictMs / 120} tone="cyan" />
            </div>
            <div className="border-t border-line px-3 py-2.5">
              <Button variant="ghost" size="sm" className="w-full justify-between text-muted hover:text-fg" onClick={() => navigate("presets", { presetId: preset.id })}>
                <span className="flex items-center gap-2">
                  <SlidersHorizontal className="size-3.5" />
                  {t("shell.signal.openInEditor")}
                </span>
                <ArrowUpRight className="size-3.5" />
              </Button>
            </div>
          </>
        ) : (
          <div className="px-4 pb-4 pt-1">
            <p className="text-xs leading-relaxed text-muted">{t("shell.signal.noPreset")}</p>
            <Button variant="secondary" size="sm" className="mt-3 w-full justify-center" onClick={() => navigate("presets")}>
              <SlidersHorizontal className="size-3.5" />
              {t("shell.signal.browsePresets")}
            </Button>
          </div>
        )}
      </Card>

      <Card className="overflow-hidden">
        <div className="flex items-center justify-between px-4 pb-2 pt-3.5">
          <SectionLabel>{t("shell.signal.recentRuns")}</SectionLabel>
          <button type="button" onClick={() => navigate("sessions")} className="text-[10.5px] font-medium text-accent-2 transition-opacity hover:opacity-80">
            {t("shell.signal.allSessions")}
          </button>
        </div>
        <div className="pb-1.5">
          {sessions.length === 0 ? (
            <p className="px-4 pb-3 text-xs leading-relaxed text-muted">{t("shell.signal.noSessions")}</p>
          ) : (
            sessions.slice(0, 3).map((session) => (
              <button
                key={session.id}
                type="button"
                onClick={() => navigate("sessions")}
                className="flex w-full items-center gap-3 px-4 py-2 text-left transition-colors hover:bg-surface-2"
              >
                <span className={`size-1.5 shrink-0 rounded-full ${session.status === "completed" ? "bg-ok" : session.status === "running" ? "bg-accent-2" : session.status === "failed" ? "bg-danger" : "bg-warn"}`} />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[12px] font-medium text-fg">{session.presetName}</span>
                  <span className="block truncate font-mono text-[10px] text-faint">
                    {relativeTimeText(session.startedAt)} · {formatDuration(session.durationMs)} · {t("shell.signal.locksHint", { count: session.targetLocks })}
                  </span>
                </span>
                <Gauge className="size-3.5 shrink-0 text-faint" />
              </button>
            ))
          )}
        </div>
      </Card>
    </div>
  );
}

function Stat({ label, value, unit, hint }: { label: string; value: string; unit?: string; hint?: string }) {
  return (
    <div className="min-w-0">
      <div className="text-[9.5px] font-semibold uppercase tracking-[0.12em] text-faint">{label}</div>
      <div className="mt-0.5 flex items-baseline gap-1">
        <span className="font-mono text-[15px] font-medium leading-none tracking-tight text-fg">{value}</span>
        {unit ? <span className="font-mono text-[10px] text-faint">{unit}</span> : null}
      </div>
      {hint ? <div className="mt-0.5 truncate text-[10px] text-faint">{hint}</div> : null}
    </div>
  );
}

function FooterStat({ label, value, danger }: { label: string; value: number; danger?: boolean }) {
  return (
    <div className="px-1 py-2">
      <div className="text-[9px] font-semibold uppercase tracking-[0.12em] text-faint">{label}</div>
      <div className={`mt-0.5 font-mono text-[13px] leading-none ${danger ? "text-danger" : "text-fg"}`}>{value.toLocaleString()}</div>
    </div>
  );
}

function Meter({ label, display, ratio, tone }: { label: string; display: string; ratio: number; tone: "accent" | "cyan" }) {
  const pct = Math.max(4, Math.min(100, ratio * 100));
  return (
    <div>
      <div className="mb-1 flex items-center justify-between text-[11px]">
        <span className="text-muted">{label}</span>
        <span className="font-mono text-[11px] text-fg">{display}</span>
      </div>
      <div className="h-[5px] overflow-hidden rounded-full bg-[#1d1d27]">
        <div className={`h-full rounded-full ${tone === "accent" ? "bg-gradient-to-r from-accent to-[#a48fff]" : "bg-gradient-to-r from-accent-2 to-[#67e8f9]"}`} style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}
