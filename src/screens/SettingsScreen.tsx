import { useEffect, useMemo, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Bot, Check, Copy, Database, Eye, Keyboard, Palette, RotateCcw, Save, Send, TriangleAlert, Wand2 } from "lucide-react";
import { toast } from "sonner";
import { ScreenHeader } from "@/components/ScreenHeader";
import { Card, SectionLabel } from "@/ui/card";
import { LANGUAGES, t } from "@/i18n";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Field, Input } from "@/ui/input";
import { Segmented, Select, Slider, Switch } from "@/ui/controls";
import { Dialog, DialogContent, DialogFooter } from "@/ui/overlays";
import { Kbd } from "@/ui/misc";
import { useAppStore } from "@/stores/app";
import { useEngineStore } from "@/stores/engine";
import { useBootstrap, useSaveSettings } from "@/lib/queries";
import { api } from "@/lib/ipc";
import { SettingsSchema, type Settings, type SinkKind } from "@/schemas";
import { cn } from "@/lib/utils";

const SINKS: Array<{ value: SinkKind; labelKey: string; hintKey: string }> = [
  { value: "sendinput", labelKey: "settings.sinkSendinput", hintKey: "settings.sinkHintSendinput" },
  { value: "sendinputAbsolute", labelKey: "settings.sinkSendinputAbsolute", hintKey: "settings.sinkHintSendinputAbsolute" },
  { value: "serial", labelKey: "settings.sinkSerial", hintKey: "settings.sinkHintSerial" },
  { value: "udp", labelKey: "settings.sinkUdp", hintKey: "settings.sinkHintUdp" },
  { value: "virtual", labelKey: "settings.sinkVirtual", hintKey: "settings.sinkHintVirtual" },
  { value: "hid", labelKey: "settings.sinkHid", hintKey: "settings.sinkHintHid" },
];

const FALLBACK_SINK: { value: SinkKind; labelKey: string; hintKey: string } = {
  value: "sendinput",
  labelKey: "settings.sinkSendinput",
  hintKey: "settings.sinkHintSendinput",
};

export function SettingsScreen() {
  const bootstrap = useBootstrap();
  const serverSettings = bootstrap.data?.settings ?? null;
  const info = bootstrap.data?.info ?? null;
  const save = useSaveSettings();
  const qc = useQueryClient();
  const openWizard = useAppStore((s) => s.openWizard);
  const setEngineStatus = useEngineStore((s) => s.setStatus);
  const [draft, setDraft] = useState<Settings | null>(serverSettings);
  const [baseline, setBaseline] = useState<Settings | null>(serverSettings);
  const [resetOpen, setResetOpen] = useState(false);
  const [resetting, setResetting] = useState(false);

  useEffect(() => {
    if (serverSettings && !draft) {
      setDraft(serverSettings);
      setBaseline(serverSettings);
    }
  }, [serverSettings, draft]);

  const dirty = useMemo(() => Boolean(draft && baseline) && JSON.stringify(draft) !== JSON.stringify(baseline), [draft, baseline]);
  const validation = useMemo(() => (draft ? SettingsSchema.safeParse(draft) : null), [draft]);
  const invalid = validation ? !validation.success : false;

  const set = (patch: Partial<Settings>) => setDraft((d) => (d ? { ...d, ...patch } : d));

  async function commit() {
    if (!draft) return;
    const parsed = SettingsSchema.safeParse(draft);
    if (!parsed.success) {
      toast.error(t("settings.toastInvalid"), { description: parsed.error.issues[0]?.message });
      return;
    }
    const next = await save.mutateAsync(parsed.data);
    setDraft(next);
    setBaseline(next);
    toast.success(t("settings.toastSavedTitle"), { description: t("settings.toastSavedBody") });
  }

  async function resetDemo() {
    setResetting(true);
    try {
      const fresh = await api.resetDemoData();
      setDraft(fresh.settings);
      setBaseline(fresh.settings);
      setEngineStatus(fresh.engine);
      await qc.invalidateQueries();
      setResetOpen(false);
      toast.success(t("settings.toastRestoredTitle"), { description: t("settings.toastRestoredBody") });
    } catch (err) {
      toast.error(t("settings.toastResetFail"), { description: err instanceof Error ? err.message : String(err) });
    } finally {
      setResetting(false);
    }
  }

  async function copyPath(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      toast.success(t("settings.toastCopied"), { description: text });
    } catch {
      toast.error(t("settings.toastClipboard"));
    }
  }

  if (!draft) {
    return (
      <div className="flex h-full flex-col px-5 pb-5 pt-4">
        <ScreenHeader kicker={t("settings.kicker")} title={t("settings.title")} />
        <div className="grid max-w-[1060px] grid-cols-2 gap-3.5">
          <div className="h-64 animate-pulse rounded-2xl border border-line bg-surface" />
          <div className="h-64 animate-pulse rounded-2xl border border-line bg-surface" />
        </div>
      </div>
    );
  }

  const cvConfigured = draft.cvModelPath.trim().length > 0;
  const sinkMeta = SINKS.find((entry) => entry.value === draft.defaultSink) ?? FALLBACK_SINK;
  const portDisabled = draft.defaultSink === "sendinput" || draft.defaultSink === "sendinputAbsolute" || draft.defaultSink === "virtual" || draft.defaultSink === "hid";
  const portHint = draft.defaultSink === "serial" ? t("settings.portSerial") : draft.defaultSink === "udp" ? t("settings.portUdp") : t("settings.portUnused");
  const portPlaceholder = draft.defaultSink === "serial" ? "COM3@115200" : draft.defaultSink === "udp" ? "127.0.0.1:27015" : "—";

  return (
    <div className="flex h-full min-h-0 flex-col px-5 pb-5 pt-4">
      <ScreenHeader
        kicker={t("settings.kicker")}
        title={t("settings.title")}
        subtitle={t("settings.subtitle")}
        actions={
          <>
            {dirty ? (
              <Badge variant="warn" className="gap-1">
                <span className="size-1.5 rounded-full bg-warn" />
                {t("settings.unsaved")}
              </Badge>
            ) : (
              <Badge variant="muted" className="gap-1">
                <Check className="size-2.5" />
                {t("settings.saved")}
              </Badge>
            )}
            <Button variant="secondary" onClick={() => draft && baseline && setDraft(baseline)} disabled={!dirty}>
              <RotateCcw className="size-3.5" />
              {t("settings.revert")}
            </Button>
            <Button variant="default" onClick={() => void commit()} disabled={!dirty || invalid} loading={save.isPending}>
              <Save className="size-3.5" />
              {t("settings.save")}
            </Button>
          </>
        }
      />

      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto pr-1">
        <div className="grid max-w-[1080px] grid-cols-1 gap-3.5 pb-4 lg:grid-cols-2">
          <div className="flex flex-col gap-3.5">
            <Card>
              <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
                <div className="flex items-center gap-2">
                  <Palette className="size-3.5 text-faint" />
                  <SectionLabel>{t("settings.appearanceLabel")}</SectionLabel>
                </div>
              </div>
              <div className="space-y-3.5 px-4 pb-4">
                <Field label={t("common.language")} hint={t("common.languageHint")}>
                  <Segmented<Settings["language"]>
                    layoutGroup="set-language"
                    aria-label={t("common.language")}
                    className="w-full"
                    value={draft.language}
                    onChange={(language) => set({ language })}
                    options={LANGUAGES.map((entry) => ({ value: entry.value, label: entry.label }))}
                  />
                </Field>
                <Field label={t("settings.motionLabel")} hint={t("settings.motionHint")}>
                  <Segmented<Settings["reduceMotion"]>
                    layoutGroup="set-motion"
                    aria-label={t("settings.motionAria")}
                    className="w-full"
                    value={draft.reduceMotion}
                    onChange={(reduceMotion) => set({ reduceMotion })}
                    options={[
                      { value: "system", label: t("settings.motionSystem") },
                      { value: "on", label: t("settings.motionReduce") },
                      { value: "off", label: t("settings.motionFull") },
                    ]}
                  />
                </Field>
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="text-[12px] font-medium text-fg">{t("settings.compactTitle")}</div>
                    <div className="text-[10.5px] text-faint">{t("settings.compactHint")}</div>
                  </div>
                  <Switch checked={draft.density === "compact"} onCheckedChange={(v) => set({ density: v ? "compact" : "comfortable" })} aria-label={t("settings.compactAria")} />
                </div>
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="text-[12px] font-medium text-fg">{t("settings.hintsTitle")}</div>
                    <div className="text-[10.5px] text-faint">{t("settings.hintsHint")}</div>
                  </div>
                  <Switch checked={draft.showHotkeyHints} onCheckedChange={(showHotkeyHints) => set({ showHotkeyHints })} aria-label={t("settings.hintsAria")} />
                </div>
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="text-[12px] font-medium text-fg">{t("settings.trayTitle")}</div>
                    <div className="text-[10.5px] text-faint">{t("settings.trayHint")}</div>
                  </div>
                  <Switch checked={draft.startMinimized} onCheckedChange={(startMinimized) => set({ startMinimized })} aria-label={t("settings.trayAria")} />
                </div>
              </div>
            </Card>

            <Card>
              <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
                <div className="flex items-center gap-2">
                  <Keyboard className="size-3.5 text-faint" />
                  <SectionLabel>{t("settings.engineLabel")}</SectionLabel>
                </div>
              </div>
              <div className="space-y-3.5 px-4 pb-4">
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="text-[12px] font-medium text-fg">{t("settings.globalTitle")}</div>
                    <div className="text-[10.5px] text-faint">{t("settings.globalHint")}</div>
                  </div>
                  <Switch checked={draft.globalHotkeysEnabled} onCheckedChange={(globalHotkeysEnabled) => set({ globalHotkeysEnabled })} aria-label={t("settings.globalAria")} />
                </div>
                <div className="grid grid-cols-2 gap-2.5 xl:grid-cols-3">
                  <Field label={t("settings.hkArm")} htmlFor="set-hk-toggle">
                    <Input id="set-hk-toggle" mono value={draft.hotkeys.toggle} onChange={(e) => set({ hotkeys: { ...draft.hotkeys, toggle: e.target.value } })} />
                  </Field>
                  <Field label={t("settings.hkPanic")} htmlFor="set-hk-panic">
                    <Input id="set-hk-panic" mono value={draft.hotkeys.panic} onChange={(e) => set({ hotkeys: { ...draft.hotkeys, panic: e.target.value } })} />
                  </Field>
                  <Field label={t("settings.hkBone")} htmlFor="set-hk-bone">
                    <Input id="set-hk-bone" mono value={draft.hotkeys.cycleBone} onChange={(e) => set({ hotkeys: { ...draft.hotkeys, cycleBone: e.target.value } })} />
                  </Field>
                  <Field label={t("settings.hkHold")} htmlFor="set-hk-hold" hint={t("settings.hkHoldHint")}>
                    <Input id="set-hk-hold" mono value={draft.hotkeys.holdAim} placeholder="mouse5" onChange={(e) => set({ hotkeys: { ...draft.hotkeys, holdAim: e.target.value } })} />
                  </Field>
                  <Field label={t("settings.hkOverlay")} htmlFor="set-hk-overlay" hint={t("settings.hkOverlayHint")}>
                    <Input id="set-hk-overlay" mono value={draft.hotkeys.overlayToggle} placeholder="F9" onChange={(e) => set({ hotkeys: { ...draft.hotkeys, overlayToggle: e.target.value } })} />
                  </Field>
                </div>
                <Field label={t("settings.retentionLabel")} htmlFor="set-retention" hint={t("settings.retentionHint")}>
                  <Select
                    id="set-retention"
                    value={String(draft.sessionRetention)}
                    onValueChange={(v) => set({ sessionRetention: Number(v) })}
                    className="w-[160px]"
                    options={[0, 10, 25, 50, 100, 250].map((n) => ({
                      value: String(n),
                      label: n === 0 ? t("settings.retentionAll") : t("settings.retentionLast", { n }),
                    }))}
                  />
                </Field>
              </div>
            </Card>

            <Card>
              <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
                <div className="flex items-center gap-2">
                  <Send className="size-3.5 text-faint" />
                  <SectionLabel>{t("settings.outputLabel")}</SectionLabel>
                </div>
                <Badge variant="muted">{t("settings.outputBadge")}</Badge>
              </div>
              <div className="space-y-3.5 px-4 pb-4">
                <Field label={t("settings.defaultSink")} hint={t(sinkMeta.hintKey)}>
                  <Segmented<SinkKind>
                    layoutGroup="set-sink"
                    aria-label={t("settings.defaultSinkAria")}
                    className="w-full"
                    value={draft.defaultSink}
                    onChange={(defaultSink) => set({ defaultSink })}
                    options={SINKS.map((entry) => ({ value: entry.value, label: t(entry.labelKey) }))}
                  />
                </Field>
                <div className="grid grid-cols-[1fr_130px] gap-2.5">
                  <Field label={t("settings.portLabel")} htmlFor="set-port" hint={portHint}>
                    <Input id="set-port" mono value={draft.defaultPort} onChange={(e) => set({ defaultPort: e.target.value })} disabled={portDisabled} placeholder={portPlaceholder} />
                  </Field>
                  <Field label={t("settings.tickRate")} htmlFor="set-hz">
                    <Select
                      id="set-hz"
                      value={String(draft.defaultHz)}
                      onValueChange={(v) => set({ defaultHz: Number(v) })}
                      options={[60, 125, 250, 500, 1000].map((hz) => ({ value: String(hz), label: `${hz} Hz` }))}
                    />
                  </Field>
                </div>
              </div>
            </Card>
          </div>

          <div className="flex flex-col gap-3.5">
            <Card>
              <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
                <div className="flex items-center gap-2">
                  <Eye className="size-3.5 text-faint" />
                  <SectionLabel>{t("settings.cvLabel")}</SectionLabel>
                </div>
                <Badge variant={cvConfigured ? "cyan" : "muted"}>{cvConfigured ? t("settings.cvConfigured") : t("settings.cvNotConfigured")}</Badge>
              </div>
              <div className="space-y-3.5 px-4 pb-4">
                <Field label={t("settings.cvModelPath")} htmlFor="set-model" hint={t("settings.cvModelHint")}>
                  <Input id="set-model" mono value={draft.cvModelPath} onChange={(e) => set({ cvModelPath: e.target.value })} placeholder="C:\\Aimforge\\models\\detector.onnx" spellCheck={false} />
                </Field>
                <div>
                  <div className="mb-1.5 flex items-center justify-between">
                    <label htmlFor="set-conf" className="text-[11px] font-medium text-muted">
                      {t("settings.cvThreshold")}
                    </label>
                    <span className="font-mono text-[11px] text-fg">{draft.cvConfidence.toFixed(2)}</span>
                  </div>
                  <Slider id="set-conf" aria-label={t("settings.cvThresholdAria")} value={draft.cvConfidence} min={0.05} max={0.95} step={0.01} accent="cyan" onValueChange={(v) => set({ cvConfidence: Math.round(v * 100) / 100 })} />
                  <div className="mt-1 flex justify-between font-mono text-[9.5px] text-faint">
                    <span>{t("settings.cvPermissive")}</span>
                    <span>{t("settings.cvStrict")}</span>
                  </div>
                </div>
                <p className="rounded-lg border border-accent-2/20 bg-accent-2/[0.04] px-2.5 py-2 text-[10.5px] leading-relaxed text-[#a5e9f5]">{t("settings.cvNote")}</p>
              </div>
            </Card>

            <Card>
              <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
                <div className="flex items-center gap-2">
                  <Database className="size-3.5 text-faint" />
                  <SectionLabel>{t("settings.dataLabel")}</SectionLabel>
                </div>
                <Badge variant="muted" className="font-mono normal-case tracking-normal">
                  v{info?.version ?? "0.1.0"}
                </Badge>
              </div>
              <div className="space-y-2.5 px-4 pb-4">
                <InfoRow label={t("settings.env")} value={info?.environment === "web-preview" ? t("settings.envBrowser") : `Electron ${info?.runtimeVersion ?? ""} · ${info?.platform ?? ""}`} />
                <InfoRow label={t("settings.sqlite")} value={info?.dbPath ?? "—"} mono onCopy={() => info && void copyPath(info.dbPath)} />
                <InfoRow label={t("settings.dataFolder")} value={info?.dataDir ?? "—"} mono onCopy={() => info && void copyPath(info.dataDir)} />
                <div className="flex flex-wrap items-center gap-2 pt-1.5">
                  <Button variant="secondary" size="sm" onClick={() => openWizard(true)}>
                    <Wand2 className="size-3.5" />
                    {t("settings.runWizard")}
                  </Button>
                  <Button variant="secondary" size="sm" className="border-danger/25 text-danger hover:bg-danger/10" onClick={() => setResetOpen(true)}>
                    <RotateCcw className="size-3.5" />
                    {t("settings.resetDemo")}
                  </Button>
                </div>
                <p className="flex items-start gap-2 pt-1 text-[10.5px] leading-relaxed text-faint">
                  <Bot className="mt-0.5 size-3.5 shrink-0" />
                  {t("settings.dataNote")}
                </p>
              </div>
            </Card>

            <Card>
              <div className="px-4 pb-2 pt-3.5">
                <SectionLabel>{t("settings.shortcutsLabel")}</SectionLabel>
              </div>
              <ul className="space-y-1.5 px-4 pb-4 text-[11.5px] text-muted">
                {[
                  [
                    <>
                      <Kbd>Ctrl</Kbd> <Kbd>K</Kbd>
                    </>,
                    t("settings.scPalette"),
                  ],
                  [
                    <>
                      <Kbd>Ctrl</Kbd> <Kbd>1</Kbd>…<Kbd>7</Kbd>
                    </>,
                    t("settings.scJump"),
                  ],
                  [
                    <>
                      <Kbd>Ctrl</Kbd> <Kbd>S</Kbd>
                    </>,
                    t("settings.scSave"),
                  ],
                  [
                    <>
                      <Kbd>{draft.hotkeys.toggle}</Kbd>
                    </>,
                    t("settings.scToggle"),
                  ],
                  [
                    <>
                      <Kbd>{draft.hotkeys.panic}</Kbd>
                    </>,
                    t("settings.scPanic"),
                  ],
                  [
                    <>
                      <Kbd>{draft.hotkeys.cycleBone}</Kbd>
                    </>,
                    t("settings.scBone"),
                  ],
                  [
                    <>
                      <Kbd>{draft.hotkeys.holdAim || "—"}</Kbd>
                    </>,
                    t("settings.scHold"),
                  ],
                  [
                    <>
                      <Kbd>{draft.hotkeys.overlayToggle || "—"}</Kbd>
                    </>,
                    t("settings.scOverlay"),
                  ],
                ].map(([keys, text], i) => (
                  <li key={i} className="flex items-center justify-between gap-3">
                    <span className="flex shrink-0 items-center gap-1 font-mono text-fg/80">{keys}</span>
                    <span className="text-right text-muted">{text}</span>
                  </li>
                ))}
              </ul>
            </Card>
          </div>
        </div>
      </div>

      <Dialog open={resetOpen} onOpenChange={(open) => !resetting && setResetOpen(open)}>
        <DialogContent title={t("settings.resetTitle")} description={t("settings.resetBody")} className="w-[min(500px,calc(100vw-32px))]">
          <DialogFooter className="mt-2">
            <Button variant="secondary" onClick={() => setResetOpen(false)} disabled={resetting}>
              {t("common.cancel")}
            </Button>
            <Button variant="danger" onClick={() => void resetDemo()} loading={resetting}>
              <TriangleAlert className="size-3.5" />
              {t("settings.resetConfirm")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}

function InfoRow({ label, value, mono, onCopy }: { label: string; value: string; mono?: boolean; onCopy?: () => void }) {
  return (
    <div className="flex items-start justify-between gap-3 rounded-lg border border-line bg-surface-2/40 px-2.5 py-2">
      <span className="shrink-0 text-[10.5px] font-semibold uppercase tracking-[0.1em] text-faint">{label}</span>
      <span className={cn("min-w-0 flex-1 truncate text-right text-[11px] text-muted", mono && "font-mono text-[10.5px]")} title={value}>
        {value}
      </span>
      {onCopy ? (
        <button type="button" aria-label={t("settings.copyAria", { label })} onClick={onCopy} className="flex size-5 shrink-0 items-center justify-center rounded text-faint transition-colors hover:bg-surface hover:text-fg">
          <Copy className="size-3" />
        </button>
      ) : null}
    </div>
  );
}
