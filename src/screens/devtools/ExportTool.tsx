import { useMemo, useState } from "react";
import { Check, Copy, Download, FileJson, ShieldCheck, TriangleAlert } from "lucide-react";
import { toast } from "sonner";
import { Card, SectionLabel } from "@/ui/card";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Select } from "@/ui/controls";
import { api } from "@/lib/ipc";
import { validatePreset, type Preset } from "@/schemas";
import { formatBytes } from "@/lib/utils";
import { t } from "@/i18n";

export function ExportTool({ presets }: { presets: Preset[] }) {
  const [presetId, setPresetId] = useState(presets[0]?.id ?? "");
  const [busy, setBusy] = useState(false);
  const preset = useMemo(() => presets.find((p) => p.id === presetId) ?? presets[0] ?? null, [presets, presetId]);
  const json = useMemo(() => (preset ? JSON.stringify(preset, null, 2) : ""), [preset]);
  const validation = useMemo(() => (preset ? validatePreset(preset) : { ok: true as const }), [preset]);
  const optionList = presets.map((p) => ({ value: p.id, label: `${p.game} — ${p.name} · build ${p.build}` }));
  const bytes = new TextEncoder().encode(json).length;

  async function exportFile() {
    if (!preset || busy) return;
    setBusy(true);
    try {
      const res = await api.exportPreset(preset.id);
      toast.success(t("devtools.exportToastExported"), { description: `${res.path} · ${formatBytes(res.bytes)}` });
    } catch (err) {
      toast.error(t("devtools.exportToastFailed"), { description: err instanceof Error ? err.message : String(err) });
    } finally {
      setBusy(false);
    }
  }

  async function copyJson() {
    if (!json) return;
    try {
      await navigator.clipboard.writeText(json);
      toast.success(t("devtools.exportJsonCopied"));
    } catch {
      toast.error(t("devtools.clipboardUnavailable"));
    }
  }

  return (
    <div className="grid h-full min-h-0 grid-cols-[360px_minmax(0,1fr)] gap-3.5">
      <div className="scroll-thin min-h-0 space-y-3 overflow-y-auto pr-1">
        <Card>
          <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
            <SectionLabel>{t("devtools.tabExport")}</SectionLabel>
            <FileJson className="size-3.5 text-faint" />
          </div>
          <div className="space-y-3 px-4 pb-4">
            <div>
              <label htmlFor="export-preset" className="mb-1.5 block text-[11px] font-medium text-muted">
                {t("devtools.exportPresetLabel")}
              </label>
              <Select id="export-preset" value={preset?.id ?? ""} onValueChange={setPresetId} options={optionList} />
            </div>
            {preset ? (
              <div className="rounded-xl border border-line bg-surface-2/40 p-3">
                <div className="flex items-center justify-between gap-2">
                  <span className="truncate text-[12.5px] font-medium text-fg">{preset.name}</span>
                  <Badge variant={preset.provider === "cv" ? "cyan" : preset.provider === "hybrid" ? "warn" : "default"}>{preset.provider}</Badge>
                </div>
                <div className="mt-1 font-mono text-[10.5px] text-faint">
                  {preset.process} · {preset.build}
                </div>
              </div>
            ) : (
              <p className="text-[11.5px] text-muted">{t("devtools.exportNone")}</p>
            )}
            <div className={`flex items-start gap-2 rounded-lg border px-2.5 py-2 ${validation.ok ? "border-ok/25 bg-ok/[0.05]" : "border-danger/25 bg-danger/[0.05]"}`}>
              {validation.ok ? <ShieldCheck className="mt-0.5 size-3.5 shrink-0 text-ok" /> : <TriangleAlert className="mt-0.5 size-3.5 shrink-0 text-danger" />}
              <div className="min-w-0">
                <p className={`text-[11.5px] font-medium ${validation.ok ? "text-[#86efac]" : "text-[#fca5a5]"}`}>
                  {validation.ok
                    ? t("devtools.exportValid", { version: preset?.schemaVersion ?? 1 })
                    : validation.issues.length === 1
                      ? t("devtools.exportIssueOne")
                      : t("devtools.exportIssueMany", { count: validation.issues.length })}
                </p>
                {!validation.ok ? (
                  <ul className="mt-1 space-y-0.5 text-[10.5px] text-[#fca5a5]">
                    {validation.issues.slice(0, 4).map((issue, i) => (
                      <li key={i}>
                        {issue.path}: {issue.message}
                      </li>
                    ))}
                  </ul>
                ) : (
                  <p className="mt-0.5 text-[10.5px] leading-relaxed text-muted">{t("devtools.exportValidDesc")}</p>
                )}
              </div>
            </div>
            <div className="flex items-center gap-2">
              <Button variant="default" className="flex-1" onClick={() => void exportFile()} loading={busy} disabled={!preset || !validation.ok}>
                <Download className="size-3.5" />
                {t("devtools.exportBtn")}
              </Button>
              <Button variant="secondary" size="icon" aria-label={t("devtools.exportCopyAria")} title={t("devtools.exportCopyTitle")} onClick={() => void copyJson()} disabled={!preset}>
                <Copy className="size-3.5" />
              </Button>
            </div>
          </div>
        </Card>

        {preset ? (
          <Card>
            <div className="px-4 pb-2 pt-3.5">
              <SectionLabel>{t("devtools.exportShipsTitle")}</SectionLabel>
            </div>
            <ul className="space-y-2 px-4 pb-4">
              {[
                [t("devtools.exportItemIdentity"), `${preset.name} · ${preset.game} · build ${preset.build}`],
                [t("devtools.exportItemProvider"), `${preset.provider.toUpperCase()} · ${preset.process} / ${preset.module}`],
                [
                  t("devtools.exportItemSignatures"),
                  preset.sigset.length === 1 ? t("devtools.exportSigOne") : t("devtools.exportSigMany", { count: preset.sigset.length }),
                ],
                [
                  t("devtools.exportItemChains"),
                  `${preset.chains.length === 1 ? t("devtools.exportChainOne") : t("devtools.exportChainMany", { count: preset.chains.length })} · ${
                    preset.chains.reduce((n, c) => n + c.steps.length, 0) === 1
                      ? t("devtools.exportStepOne")
                      : t("devtools.exportStepMany", { count: preset.chains.reduce((n, c) => n + c.steps.length, 0) })
                  }`,
                ],
                [
                  t("devtools.exportItemLayout"),
                  t("devtools.exportLayoutValue", {
                    stride: preset.layout.stride.toString(16).toUpperCase(),
                    slots: preset.layout.entityCount,
                    boneStride: preset.layout.boneStride,
                  }),
                ],
                [t("devtools.exportItemBones"), preset.bones.map((b) => `${b.name}:${b.index}`).join(" · ")],
                [
                  t("devtools.exportItemAim"),
                  t("devtools.exportAimValue", {
                    smoothing: preset.aim.smoothing,
                    fov: preset.aim.fovPx,
                    step: preset.aim.maxStep,
                    deadzone: preset.aim.deadzonePx,
                    predict: preset.aim.predictMs,
                  }),
                ],
                [t("devtools.exportItemOutput"), `${preset.output.sink}${preset.output.port ? ` @ ${preset.output.port}` : ""} · ${preset.output.hz} Hz`],
              ].map(([label, value]) => (
                <li key={label} className="flex items-start gap-2.5">
                  <span className="mt-0.5 flex size-4 shrink-0 items-center justify-center rounded-full border border-ok/30 bg-ok/10 text-ok">
                    <Check className="size-2.5" />
                  </span>
                  <span className="min-w-0 text-[11.5px] leading-relaxed">
                    <span className="font-medium text-fg">{label}.</span> <span className="break-words font-mono text-[10.5px] text-muted">{value}</span>
                  </span>
                </li>
              ))}
            </ul>
          </Card>
        ) : null}
      </div>

      <Card className="flex min-h-0 flex-col overflow-hidden">
        <div className="flex items-center gap-3 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2">
            <FileJson className="size-4 text-accent-2" />
            <span className="text-[13px] font-semibold text-fg">{t("devtools.exportJsonPreview")}</span>
          </div>
          <Badge variant="muted" className="font-mono normal-case tracking-normal">
            {preset ? `${preset.id}.json` : "—"}
          </Badge>
          <span className="ml-auto font-mono text-[10px] text-faint">
            {t("devtools.exportSizeLines", { bytes: formatBytes(bytes), lines: json.split("\n").length })}
          </span>
        </div>
        <div className="scroll-thin min-h-0 flex-1 overflow-auto bg-[#0b0b11]">
          <pre className="min-w-max px-4 py-3 font-mono text-[11px] leading-[1.65] text-[#c9c9d6]">{json || t("devtools.exportNothing")}</pre>
        </div>
        <div className="border-t border-line px-4 py-2.5 font-mono text-[10px] text-faint">{t("devtools.exportFooter", { version: preset?.schemaVersion ?? 1 })}</div>
      </Card>
    </div>
  );
}
