import { Activity, ArrowUpRight, Crosshair, Gauge, MousePointer2, Radar as RadarIcon } from "lucide-react";
import { Card, SectionLabel } from "@/ui/card";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Field } from "@/ui/input";
import { Select, Slider } from "@/ui/controls";
import { AimPreview } from "@/components/AimPreview";
import { useAppStore } from "@/stores/app";
import { usePrefersReducedMotion } from "@/lib/hooks";
import type { AimConfig } from "@/schemas";
import { issueFor, type ColumnProps } from "./shared";
import { t } from "@/i18n";

function SliderRow({
  id,
  label,
  value,
  display,
  min,
  max,
  step,
  onChange,
  accent = "accent",
}: {
  id: string;
  label: string;
  value: number;
  display: string;
  min: number;
  max: number;
  step: number;
  onChange: (value: number) => void;
  accent?: "accent" | "cyan";
}) {
  return (
    <div className="grid grid-cols-[96px_minmax(0,1fr)_66px] items-center gap-2.5">
      <label htmlFor={id} className="text-[11.5px] font-medium text-muted">
        {label}
      </label>
      <Slider id={id} aria-label={label} value={value} min={min} max={max} step={step} onValueChange={onChange} accent={accent} />
      <span className="text-right font-mono text-[11px] tabular-nums text-fg">{display}</span>
    </div>
  );
}

function Derived({ icon, label, value }: { icon: React.ReactNode; label: string; value: string }) {
  return (
    <div className="flex min-w-0 items-center gap-2 rounded-lg border border-line bg-surface-2/50 px-2 py-1.5">
      <span className="flex size-6 shrink-0 items-center justify-center rounded-md border border-line bg-surface text-muted [&_svg]:size-3">{icon}</span>
      <span className="min-w-0">
        <span className="block text-[9.5px] font-semibold uppercase tracking-[0.1em] text-faint">{label}</span>
        <span className="block truncate font-mono text-[11px] text-fg">{value}</span>
      </span>
    </div>
  );
}

export function AimColumn({ draft, issues, onChange, live }: ColumnProps & { live: boolean }) {
  const navigate = useAppStore((s) => s.navigate);
  const reduce = usePrefersReducedMotion();
  const setAim = (patch: Partial<AimConfig>) => onChange({ ...draft, aim: { ...draft.aim, ...patch } });
  const aim = draft.aim;
  const gain = 1 - aim.smoothing;
  const ticksToCenter = Math.max(1, Math.ceil(Math.log(0.05) / Math.log(Math.max(0.02, 1 - gain))));
  const boneOptions = draft.bones.map((b) => ({ value: b.name, label: `${b.name} · idx ${b.index}` }));
  const boneMissing = !draft.bones.some((b) => b.name === aim.bone);
  const aimIssues = (prefix: string) => issueFor(issues, prefix) ?? issueFor(issues, "aim.bone");

  return (
    <div className="flex flex-col gap-3 pb-2">
      <Card>
        <div className="flex items-center justify-end px-4 pb-2 pt-3">
          <Badge variant="muted" className="font-mono text-[9px] normal-case tracking-normal">
            {draft.output.hz} ticks/s
          </Badge>
        </div>
        <div className="space-y-3.5 px-4 pb-4">
          <Field label={t("presets.fieldTargetBone")} htmlFor="aim-bone" error={issueFor(issues, "aim.bone") ?? (boneMissing ? t("presets.boneMissing", { bone: aim.bone }) : undefined)}>
            <Select
              id="aim-bone"
              value={boneMissing ? "" : aim.bone}
              onValueChange={(bone) => setAim({ bone })}
              options={boneOptions}
              placeholder={t("presets.pickBone")}
              invalid={boneMissing}
              className="h-8"
            />
          </Field>

          <div className="h-px bg-line" />

          <div className="space-y-2.5">
            <SliderRow
              id="aim-smoothing"
              label={t("presets.sliderSmoothing")}
              value={aim.smoothing}
              display={aim.smoothing.toFixed(2)}
              min={0}
              max={0.98}
              step={0.01}
              onChange={(smoothing) => setAim({ smoothing: Math.round(smoothing * 100) / 100 })}
            />
            <SliderRow
              id="aim-fov"
              label={t("presets.sliderFov")}
              value={aim.fovPx}
              display={`${Math.round(aim.fovPx)} px`}
              min={10}
              max={480}
              step={5}
              onChange={(fovPx) => setAim({ fovPx })}
              accent="cyan"
            />
            <SliderRow
              id="aim-step"
              label={t("presets.sliderMaxStep")}
              value={aim.maxStep}
              display={`${aim.maxStep.toFixed(1)} px`}
              min={0.5}
              max={80}
              step={0.5}
              onChange={(maxStep) => setAim({ maxStep })}
            />
            <SliderRow
              id="aim-deadzone"
              label={t("presets.sliderDeadzone")}
              value={aim.deadzonePx}
              display={`${aim.deadzonePx.toFixed(1)} px`}
              min={0}
              max={24}
              step={0.5}
              onChange={(deadzonePx) => setAim({ deadzonePx })}
              accent="cyan"
            />
            <SliderRow
              id="aim-predict"
              label={t("presets.sliderPredict")}
              value={aim.predictMs}
              display={`${Math.round(aim.predictMs)} ms`}
              min={0}
              max={120}
              step={5}
              onChange={(predictMs) => setAim({ predictMs })}
            />
          </div>

          {["aim.smoothing", "aim.fovPx", "aim.maxStep", "aim.deadzonePx", "aim.predictMs"].map((path) => {
            const message = issueFor(issues, path);
            return message ? (
              <p key={path} className="text-[10.5px] text-danger">
                {message}
              </p>
            ) : null;
          })}

          {aimIssues("aim") ? null : (
            <div className="grid grid-cols-3 gap-2">
              <Derived icon={<Gauge />} label={t("presets.derivedGain")} value={`${Math.round(gain * 100)}%`} />
              <Derived icon={<MousePointer2 />} label={t("presets.derivedToCenter")} value={t("presets.ticksValue", { count: ticksToCenter })} />
              <Derived icon={<Crosshair />} label={t("presets.derivedFovDiameter")} value={`${Math.round(aim.fovPx * 2)} px`} />
            </div>
          )}
        </div>
      </Card>

      <Card>
        <div className="flex items-center justify-between gap-2 px-4 pb-2.5 pt-3.5">
          <div className="flex items-center gap-2">
            <SectionLabel>{t("presets.sectionLivePreview")}</SectionLabel>
            <Badge variant={reduce ? "muted" : "cyan"} className="gap-1">
              <Activity className="size-2.5" />
              {reduce ? t("presets.reducedMotion") : t("presets.fpsBadge")}
            </Badge>
          </div>
          <span className="font-mono text-[10px] text-faint">{t("presets.previewSpace")}</span>
        </div>
        <div className="px-4 pb-3">
          <AimPreview aim={aim} />
          <p className="mt-2.5 text-[11px] leading-relaxed text-muted">
            {t("presets.previewStep1")}<span className="font-mono text-fg/80">predict</span>{t("presets.previewStep2")}{" "}
            <span className="font-mono text-fg/80">1 − smoothing</span>{t("presets.previewStep3")}{" "}
            <span className="font-mono text-fg/80">maxStep</span>{t("presets.previewStep4")}
          </p>
        </div>
        {live ? (
          <div className="flex items-center justify-between gap-2 border-t border-line bg-ok/[0.04] px-4 py-2.5">
            <span className="flex items-center gap-2 text-[11.5px] text-[#8ff0cd]">
              <RadarIcon className="size-3.5" />
              {t("presets.liveNote")}
            </span>
            <Button variant="ghost" size="xs" className="text-muted hover:text-fg" onClick={() => navigate("radar")}>
              {t("presets.openRadar")}
              <ArrowUpRight className="size-3" />
            </Button>
          </div>
        ) : null}
      </Card>

      <Card>
        <div className="px-4 pb-2 pt-3.5">
          <SectionLabel>{t("presets.sectionPipeline")}</SectionLabel>
        </div>
        <ol className="space-y-2 px-4 pb-4">
          {([
            ["presets.pipeReadTitle", "presets.pipeReadBody"],
            ["presets.pipeProjectTitle", "presets.pipeProjectBody"],
            ["presets.pipeSelectTitle", "presets.pipeSelectBody"],
            ["presets.pipeCorrectTitle", "presets.pipeCorrectBody"],
          ] as const).map(([titleKey, bodyKey], i) => (
            <li key={titleKey} className="flex items-start gap-2.5">
              <span className="mt-px flex size-[18px] shrink-0 items-center justify-center rounded-md border border-line bg-surface-2 font-mono text-[9.5px] text-accent-2">{i + 1}</span>
              <span className="text-[11.5px] leading-relaxed text-muted">
                <span className="font-medium text-fg">{t(titleKey)}.</span> {t(bodyKey)}
              </span>
            </li>
          ))}
        </ol>
      </Card>
    </div>
  );
}
