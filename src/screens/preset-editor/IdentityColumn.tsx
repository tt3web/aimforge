import { Binary, Cpu, Eye, Keyboard, Layers, MonitorSmartphone, Radio, SplitSquareHorizontal, Usb } from "lucide-react";
import { Card, SectionLabel } from "@/ui/card";
import { Field, Input } from "@/ui/input";
import { Badge } from "@/ui/badge";
import { Segmented, Select } from "@/ui/controls";
import { Kbd } from "@/ui/misc";
import { PROVIDER_META, type OutputConfig, type Preset, type Provider, type SinkKind } from "@/schemas";
import { t } from "@/i18n";
import { CommonChains, CommonSigs, type ColumnProps, issueFor } from "./shared";
import { cn } from "@/lib/utils";

const PROVIDERS: Array<{ value: Provider; icon: typeof Cpu; short: string; extraKey: string }> = [
  { value: "mem", icon: Cpu, short: "MEM", extraKey: "presets.providerMemExtra" },
  { value: "cv", icon: Eye, short: "CV", extraKey: "presets.providerCvExtra" },
  { value: "hybrid", icon: SplitSquareHorizontal, short: "HYBRID", extraKey: "presets.providerHybridExtra" },
];

const SINK_LABEL_KEY: Record<SinkKind, string> = {
  sendinput: "presets.sinkSendinput",
  sendinputAbsolute: "presets.sinkSendinputAbsolute",
  serial: "presets.sinkSerial",
  udp: "presets.sinkUdp",
  virtual: "presets.sinkVirtual",
  hid: "presets.sinkHid",
  angle: "presets.sinkAngle",
};

const SINK_HINT_KEY: Record<SinkKind, string> = {
  sendinput: "presets.sinkHintSendinput",
  sendinputAbsolute: "presets.sinkHintSendinputAbsolute",
  serial: "presets.sinkHintSerial",
  udp: "presets.sinkHintUdp",
  virtual: "presets.sinkHintVirtual",
  hid: "presets.sinkHintHid",
  angle: "presets.sinkHintAngle",
};

const SINKS: Array<{ value: SinkKind; icon: typeof Radio }> = [
  { value: "sendinput", icon: MonitorSmartphone },
  { value: "serial", icon: Usb },
  { value: "udp", icon: Radio },
  { value: "virtual", icon: Binary },
];

export function sinkSummary(output: OutputConfig): string {
  const prefix =
    output.sink === "udp"
      ? `→ ${output.port || "host:port"}`
      : output.sink === "serial"
        ? `→ \\\\.\\${output.port || "COMx"}`
        : output.sink === "sendinput"
          ? t("presets.sinkQueue")
          : output.sink === "angle"
            ? t("presets.sinkAngles")
            : t("presets.sinkLoopback");
  const packet =
    output.sink === "udp"
      ? t("presets.sinkUdpPacket")
      : output.sink === "serial"
        ? t("presets.sinkSerialReport")
        : output.sink === "sendinput"
          ? t("presets.sinkRelativeMove")
          : output.sink === "angle"
            ? t("presets.sinkAnglePatch")
            : t("presets.sinkRecordedOnly");
  return `${prefix} · ${packet} · ${output.hz} Hz`;
}

const HZ_OPTIONS = ["60", "125", "250", "500", "1000"].map((v) => ({ value: v, label: `${v} Hz` }));

export function IdentityColumn({ draft, issues, onChange }: ColumnProps) {
  const set = (patch: Partial<Preset>) => onChange({ ...draft, ...patch });
  const setOutput = (patch: Partial<OutputConfig>) => onChange({ ...draft, output: { ...draft.output, ...patch } });
  const providerMeta = PROVIDER_META[draft.provider];
  const portNeeded = draft.output.sink === "serial" || draft.output.sink === "udp";
  const portLabel = !portNeeded ? t("presets.portUnused") : draft.output.sink === "serial" ? t("presets.portCom") : t("presets.portEndpoint");
  const portPlaceholder = !portNeeded ? t("presets.portNotRequired") : draft.output.sink === "serial" ? "COM3@115200" : "127.0.0.1:27015";
  const hzOptions = HZ_OPTIONS.some((o) => o.value === String(draft.output.hz)) ? HZ_OPTIONS : [...HZ_OPTIONS, { value: String(draft.output.hz), label: `${draft.output.hz} Hz` }];

  return (
    <div className="flex flex-col gap-3 pb-2">
      <Card>
        <div className="flex items-center justify-between px-4 pb-2 pt-3.5">
          <SectionLabel>{t("presets.sectionIdentity")}</SectionLabel>
          <Badge variant="muted" className="font-mono text-[9px] normal-case tracking-normal">
            schema v{draft.schemaVersion}
          </Badge>
        </div>
        <div className="space-y-3 px-4 pb-4">
          <Field label={t("presets.fieldName")} htmlFor="pe-name" error={issueFor(issues, "name")}>
            <Input id="pe-name" value={draft.name} onChange={(e) => set({ name: e.target.value })} placeholder={t("presets.namePlaceholder")} invalid={Boolean(issueFor(issues, "name"))} />
          </Field>
          <div className="grid grid-cols-[1fr_112px] gap-2.5">
            <Field label={t("presets.fieldGame")} htmlFor="pe-game" error={issueFor(issues, "game")}>
              <Input id="pe-game" value={draft.game} onChange={(e) => set({ game: e.target.value })} />
            </Field>
            <Field label={t("presets.fieldBuild")} htmlFor="pe-build" error={issueFor(issues, "build")}>
              <Input id="pe-build" value={draft.build} mono onChange={(e) => set({ build: e.target.value })} placeholder="2.4.1" />
            </Field>
          </div>
          <Field label={t("presets.fieldProcess")} htmlFor="pe-process" hint={t("presets.fieldProcessHint")} error={issueFor(issues, "process")}>
            <Input id="pe-process" value={draft.process} mono onChange={(e) => set({ process: e.target.value })} placeholder="GameClient.exe" invalid={Boolean(issueFor(issues, "process"))} />
          </Field>
          <Field label={t("presets.fieldModule")} htmlFor="pe-module" hint={t("presets.fieldModuleHint")} error={issueFor(issues, "module")}>
            <Input id="pe-module" value={draft.module} mono onChange={(e) => set({ module: e.target.value })} placeholder="GameClient.exe" invalid={Boolean(issueFor(issues, "module"))} />
          </Field>
          <div className="flex items-center justify-between gap-2 rounded-lg border border-line bg-surface-2/60 px-2.5 py-2">
            <span className="text-[10.5px] text-faint">{t("presets.fieldPresetId")}</span>
            <span className="truncate font-mono text-[10.5px] text-muted" title={draft.id}>
              {draft.id}
            </span>
          </div>
        </div>
      </Card>

      <Card>
        <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
          <SectionLabel>{t("presets.sectionProvider")}</SectionLabel>
          <Badge variant={draft.provider === "cv" ? "cyan" : draft.provider === "hybrid" ? "warn" : "default"}>{providerMeta.label}</Badge>
        </div>
        <div className="px-4 pb-4">
          <div role="radiogroup" aria-label={t("presets.sectionProvider")} className="grid grid-cols-3 gap-2">
            {PROVIDERS.map((option) => {
              const Icon = option.icon;
              const active = draft.provider === option.value;
              return (
                <button
                  key={option.value}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  onClick={() => set({ provider: option.value })}
                  className={cn(
                    "flex flex-col items-start gap-1.5 rounded-xl border px-2.5 py-2.5 text-left transition-[border-color,background-color,box-shadow] duration-150",
                    active ? "border-accent/60 bg-accent/[0.09] shadow-[0_0_0_1px_rgba(124,92,255,0.25)]" : "border-line bg-surface-2/50 hover:border-line-strong hover:bg-surface-2",
                  )}
                >
                  <span className={cn("flex size-7 items-center justify-center rounded-lg border", active ? "border-accent/40 bg-accent/15 text-[#c3b5ff]" : "border-line bg-surface text-muted")}>
                    <Icon className="size-3.5" />
                  </span>
                  <span className={cn("text-[11.5px] font-semibold uppercase tracking-[0.08em]", active ? "text-fg" : "text-muted")}>{option.short}</span>
                  <span className="text-[10px] leading-tight text-faint">{t(option.extraKey)}</span>
                </button>
              );
            })}
          </div>
          <p className="mt-3 rounded-lg border border-line bg-surface-2/50 px-2.5 py-2 text-[11px] leading-relaxed text-muted">
            {draft.provider === "cv" ? (
              <>
                <span className="font-medium text-accent-2">{t("presets.providerCvTitle")}</span> {t("presets.providerCvBody")}
              </>
            ) : draft.provider === "hybrid" ? (
              <>
                <span className="font-medium text-warn">{t("presets.providerHybridTitle")}</span> {t("presets.providerHybridBody")} {" "}
                {draft.sigset.length === 1 ? t("presets.sigCountOne") : t("presets.sigCountMany", { count: draft.sigset.length })} · {draft.chains.length === 1 ? t("presets.chainCountOne") : t("presets.chainCountMany", { count: draft.chains.length })}.
              </>
            ) : (
              <>
                <span className="font-medium text-[#c3b5ff]">{t("presets.providerMemTitle")}</span>{" "}
                {t("presets.providerMemBody", {
                  sigs: CommonSigs(draft) === 1 ? t("presets.sigCountOne") : t("presets.sigCountMany", { count: CommonSigs(draft) }),
                  chains: CommonChains(draft) === 1 ? t("presets.chainCountOne") : t("presets.chainCountMany", { count: CommonChains(draft) }),
                })}
              </>
            )}
          </p>
        </div>
      </Card>

      <Card>
        <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
          <SectionLabel>{t("presets.sectionSink")}</SectionLabel>
          <Layers className="size-3.5 text-faint" />
        </div>
        <div className="space-y-3 px-4 pb-4">
          <Segmented<SinkKind>
            layoutGroup="output-sink"
            aria-label={t("presets.sectionSink")}
            className="grid w-full grid-cols-4"
            value={draft.output.sink}
            onChange={(sink) => setOutput({ sink })}
            options={SINKS.map((s) => ({
              value: s.value,
              label: (
                <span className="flex items-center gap-1.5">
                  <s.icon className="size-3" />
                  {t(SINK_LABEL_KEY[s.value])}
                </span>
              ),
            }))}
          />
          <p className="text-[11px] leading-relaxed text-muted">{t(SINK_HINT_KEY[draft.output.sink])}</p>
          <div className="grid grid-cols-[1fr_104px] gap-2.5">
            <Field label={portLabel} htmlFor="pe-port" error={issueFor(issues, "output.port")}>
              <Input
                id="pe-port"
                mono
                value={draft.output.port}
                disabled={!portNeeded}
                onChange={(e) => setOutput({ port: e.target.value })}
                placeholder={portPlaceholder}
                invalid={Boolean(issueFor(issues, "output.port"))}
              />
            </Field>
            <Field label={t("presets.fieldTickRate")} htmlFor="pe-hz">
              <Select
                id="pe-hz"
                value={String(draft.output.hz)}
                onValueChange={(v) => setOutput({ hz: Number(v) })}
                options={hzOptions}
              />
            </Field>
          </div>
          <div className="flex items-center gap-2 rounded-lg border border-line bg-[#0d0d13] px-2.5 py-2 font-mono text-[10.5px] text-muted">
            <span className="size-1.5 rounded-full bg-accent-2" />
            {sinkSummary(draft.output)}
          </div>
        </div>
      </Card>

      <Card>
        <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
          <SectionLabel>{t("presets.sectionHotkeys")}</SectionLabel>
          <Keyboard className="size-3.5 text-faint" />
        </div>
        <div className="grid grid-cols-3 gap-2.5 px-4 pb-3">
          <Field label={t("presets.hotkeyToggle")} htmlFor="hk-toggle">
            <Input id="hk-toggle" mono value={draft.hotkeys.toggle} onChange={(e) => set({ hotkeys: { ...draft.hotkeys, toggle: e.target.value } })} />
          </Field>
          <Field label={t("presets.hotkeyPanic")} htmlFor="hk-panic">
            <Input id="hk-panic" mono value={draft.hotkeys.panic} onChange={(e) => set({ hotkeys: { ...draft.hotkeys, panic: e.target.value } })} />
          </Field>
          <Field label={t("presets.hotkeyNextBone")} htmlFor="hk-bone">
            <Input id="hk-bone" mono value={draft.hotkeys.cycleBone} onChange={(e) => set({ hotkeys: { ...draft.hotkeys, cycleBone: e.target.value } })} />
          </Field>
        </div>
        <p className="px-4 pb-4 text-[11px] leading-relaxed text-faint">
          {t("presets.hotkeysLead")} <Kbd>{draft.hotkeys.toggle}</Kbd> {t("presets.hotkeysToggle")} <Kbd>{draft.hotkeys.panic}</Kbd> {t("presets.hotkeysPanic")}{" "}
          <Kbd>{draft.hotkeys.cycleBone}</Kbd> {t("presets.hotkeysBone")}
        </p>
      </Card>
    </div>
  );
}

export type { Preset };
