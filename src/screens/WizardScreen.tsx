import { useEffect, useMemo, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowLeft,
  ArrowRight,
  Boxes,
  Check,
  CircleDot,
  Cpu,
  Eye,
  FileSearch,
  Layers,
  Play,
  RefreshCw,
  Search,
  ShieldCheck,
  Sparkles,
  X,
} from "lucide-react";
import { toast } from "sonner";
import { BrandMark } from "@/layout/Sidebar";
import { AobTokens, OffsetInput } from "@/components/editor-inputs";
import { RingGauge } from "@/components/charts";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Field, Input } from "@/ui/input";
import { Segmented } from "@/ui/controls";
import { EmptyState, Kbd } from "@/ui/misc";
import { api } from "@/lib/ipc";
import { useBootstrap } from "@/lib/queries";
import { useAppStore } from "@/stores/app";
import { useEditorStore } from "@/stores/editor";
import { aobTokenError, tokenizeAob, validatePreset, type ModuleOption, type Preset, type ProcessOption, type SignatureKind, type SignatureTestResult } from "@/schemas";
import { clone, cn, formatBytes, matchesQuery, uid } from "@/lib/utils";
import { t } from "@/i18n";

const STEP_KEYS = ["welcome", "process", "module", "signature", "review"] as const;
const RUN_COUNT = 3;

export function WizardScreen() {
  const closeWizard = useAppStore((s) => s.closeWizard);
  const navigate = useAppStore((s) => s.navigate);
  const setEditorPresetId = useAppStore((s) => s.setEditorPresetId);
  const forced = useAppStore((s) => s.wizardForced);
  const bootstrap = useBootstrap();
  const qc = useQueryClient();
  const loadEditor = useEditorStore((s) => s.load);
  const catalog = bootstrap.data?.catalog ?? [];
  const presets = bootstrap.data?.presets ?? [];
  const settings = bootstrap.data?.settings ?? null;

  const [step, setStep] = useState(0);
  const [processes, setProcesses] = useState<ProcessOption[]>(bootstrap.data?.processes ?? []);
  const [processLoading, setProcessLoading] = useState(false);
  const [processQuery, setProcessQuery] = useState("");
  const [selectedProcess, setSelectedProcess] = useState<ProcessOption | null>(null);

  const [modules, setModules] = useState<ModuleOption[]>([]);
  const [modulesLoading, setModulesLoading] = useState(false);
  const [moduleError, setModuleError] = useState<string | null>(null);
  const [selectedModule, setSelectedModule] = useState<ModuleOption | null>(null);

  const [pattern, setPattern] = useState("");
  const [kind, setKind] = useState<SignatureKind>("rip32");
  const [xrefText, setXrefText] = useState("3");
  const [addend, setAddend] = useState(0);
  const [testBusy, setTestBusy] = useState(false);
  const [testRuns, setTestRuns] = useState<SignatureTestResult[]>([]);
  const [patternError, setPatternError] = useState<string | null>(null);

  const [presetName, setPresetName] = useState("");
  const [gameTitle, setGameTitle] = useState("");
  const [build, setBuild] = useState("");
  const [creating, setCreating] = useState(false);
  const [skipping, setSkipping] = useState(false);

  const sandboxPreset = useMemo(() => presets.find((p) => p.process.toLowerCase() === "range9.exe") ?? presets[0] ?? null, [presets]);
  const matchedGame = useMemo(() => (selectedProcess ? catalog.find((g) => g.process.toLowerCase() === selectedProcess.name.toLowerCase()) : null), [catalog, selectedProcess]);
  // Template for prefill and for the generated preset: the preset that
  // already targets the chosen process (Arena, Range 9, …), else Range 9.
  const matchedPreset = useMemo(() => (selectedProcess ? presets.find((p) => p.process.toLowerCase() === selectedProcess.name.toLowerCase()) ?? null : null), [presets, selectedProcess]);
  const templatePreset = matchedPreset ?? sandboxPreset;
  const tokens = tokenizeAob(pattern);
  const xref = xrefText.trim() === "" ? null : Number.parseInt(xrefText, 10);
  const xrefInvalid = kind === "rip32" && (xref === null || !Number.isFinite(xref) || xref < 0 || xref + 4 > tokens.length);

  const testResult = testRuns.length > 0 ? testRuns[testRuns.length - 1] : null;
  const allRunsOk = testRuns.length === RUN_COUNT && testRuns.every((run) => run.ok);
  const resolvedAddresses = new Set(testRuns.map((run) => run.resolvedHex ?? ""));
  const testStable = allRunsOk && resolvedAddresses.size === 1 && Boolean(testRuns[0]?.resolvedHex);

  async function refreshProcesses() {
    setProcessLoading(true);
    try {
      setProcesses(await api.processList());
    } catch (error) {
      toast.error(t("wizard.process.loadError"), { description: error instanceof Error ? error.message : String(error) });
    } finally {
      setProcessLoading(false);
    }
  }

  // Prefill the first signature from the preset that targets the chosen
  // process (Arena, Range 9, …).
  useEffect(() => {
    if (!selectedProcess) return;
    if (pattern !== "") return;
    const first = templatePreset?.sigset[0];
    if (first) {
      setPattern(first.pattern);
      setKind(first.kind);
      setXrefText(first.xrefOffset === null ? "" : String(first.xrefOffset));
      setAddend(first.addend);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedProcess]);

  useEffect(() => {
    if (step !== 2 || !selectedProcess) return;
    let cancelled = false;
    setModulesLoading(true);
    setModuleError(null);
    setSelectedModule(null);
    api
      .moduleList(selectedProcess.pid, selectedProcess.name)
      .then((list) => {
        if (cancelled) return;
        setModules(list);
        const preferred = list.find((m) => m.name.toLowerCase() === selectedProcess.name.toLowerCase()) ?? list[0] ?? null;
        setSelectedModule(preferred);
        if (list.length === 0) setModuleError(t("wizard.module.emptyDescription"));
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        setModules([]);
        setModuleError(error instanceof Error ? error.message : String(error));
      })
      .finally(() => {
        if (!cancelled) setModulesLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [step, selectedProcess]);

  useEffect(() => {
    if (step !== 4) return;
    const base = matchedGame?.title ?? matchedPreset?.game ?? selectedProcess?.name.replace(/\.exe$/i, "") ?? "Novo";
    setPresetName((v) => v || t("wizard.review.defaultName", { name: base }));
    setGameTitle((v) => v || matchedGame?.title || matchedPreset?.game || selectedProcess?.name.replace(/\.exe$/i, "") || "");
    setBuild((v) => v || matchedGame?.build || matchedPreset?.build || "1.0.0");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [step]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      void skip();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings, skipping]);

  const filteredProcesses = useMemo(() => {
    const list = processes.filter((p) => matchesQuery(processQuery, p.name, p.exe, p.note));
    return [...list].sort((a, b) => Number(b.simulated) - Number(a.simulated) || a.name.localeCompare(b.name));
  }, [processes, processQuery]);

  async function skip() {
    if (skipping) return;
    setSkipping(true);
    try {
      if (settings) {
        await api.settingsSet({ ...settings, firstRunDone: true, onboardedAt: new Date().toISOString() });
        await qc.invalidateQueries();
      }
      closeWizard();
    } catch (error) {
      toast.error(t("wizard.toast.saveError"), { description: error instanceof Error ? error.message : String(error) });
    } finally {
      setSkipping(false);
    }
  }

  async function runTest3x() {
    if (!selectedProcess || !selectedModule || testBusy) return;
    const tokenError = aobTokenError(pattern);
    if (tokenError) {
      setPatternError(tokenError);
      return;
    }
    if (xrefInvalid) {
      setPatternError(t("wizard.sig.xrefRange", { max: Math.max(0, tokens.length - 4), len: tokens.length }));
      return;
    }
    setPatternError(null);
    setTestBusy(true);
    setTestRuns([]);
    try {
      const runs: SignatureTestResult[] = [];
      for (let i = 0; i < RUN_COUNT; i += 1) {
        const result = await api.signatureTest({
          process: selectedProcess.name,
          module: selectedModule.name,
          pattern: pattern.trim(),
          kind,
          xrefOffset: kind === "rip32" ? xref : null,
          addend,
        });
        runs.push(result);
        setTestRuns([...runs]);
        // Fail loud and early: one bad read ends the streak.
        if (!result.ok) break;
      }
      const last = runs[runs.length - 1];
      if (last && !last.ok) {
        toast.info(t("wizard.sig.noMatchToast"), { description: last.error ?? t("wizard.sig.noMatchToastBody") });
      } else if (runs.length === RUN_COUNT) {
        const addresses = new Set(runs.map((run) => run.resolvedHex ?? ""));
        if (addresses.size !== 1 || !runs[0]?.resolvedHex) toast.warning(t("wizard.sig.unstable"));
        else toast.success(t("wizard.sig.stable"));
      }
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      setPatternError(message);
      setTestRuns([]);
    } finally {
      setTestBusy(false);
    }
  }

  function setSignature(next: { pattern?: string; kind?: SignatureKind; xref?: string; addend?: number }) {
    if (next.pattern !== undefined) setPattern(next.pattern);
    if (next.kind !== undefined) {
      setKind(next.kind);
      if (next.kind === "rip32" && xrefText.trim() === "") setXrefText("3");
    }
    if (next.xref !== undefined) setXrefText(next.xref);
    if (next.addend !== undefined) setAddend(next.addend);
    setTestRuns([]);
    setPatternError(null);
  }

  async function finish() {
    if (creating || !selectedProcess || !selectedModule || !testStable || !templatePreset) return;
    setCreating(true);
    try {
      const now = new Date().toISOString();
      const template = clone(templatePreset);
      const sink = settings?.defaultSink ?? "sendinput";
      const port = settings?.defaultPort ?? "";
      const hz = settings?.defaultHz ?? 125;
      const portOk =
        sink === "sendinput" ||
        sink === "sendinputAbsolute" ||
        sink === "virtual" ||
        (sink === "serial" ? /^COM\d+(@\d+)?$/i.test(port.trim()) : /^[A-Za-z0-9.\-]+:\d{1,5}$/.test(port.trim()));
      const output = portOk ? { sink, port, hz } : { sink: "virtual" as const, port: "", hz };
      const next: Preset = {
        ...template,
        id: uid("preset"),
        gameId: matchedGame?.id ?? matchedPreset?.gameId ?? `custom_${selectedProcess.name.replace(/\.exe$/i, "").toLowerCase().replace(/[^a-z0-9]+/g, "_")}`,
        name: presetName.trim().slice(0, 64) || "Primeiro preset",
        game: gameTitle.trim() || matchedGame?.title || matchedPreset?.game || selectedProcess.name.replace(/\.exe$/i, ""),
        build: build.trim() || "1.0.0",
        provider: template.provider,
        process: selectedProcess.name,
        module: selectedModule.name,
        sigset: template.sigset.map((sigDef, i) => (i === 0 ? { ...sigDef, label: "Primeira assinatura", pattern: pattern.trim(), kind, xrefOffset: kind === "rip32" ? xref : null, addend } : sigDef)),
        output,
        createdAt: now,
        updatedAt: now,
      };
      const validation = validatePreset(next);
      if (!validation.ok) {
        toast.error(t("wizard.toast.presetInvalid"), { description: validation.issues[0]?.message });
        return;
      }
      const res = await api.presetSave(next);
      if (settings) {
        await api.settingsSet({ ...settings, firstRunDone: true, onboardedAt: now, activeGameId: next.gameId, activePresetId: res.preset.id });
      }
      await qc.invalidateQueries();
      loadEditor(res.preset);
      closeWizard();
      setEditorPresetId(res.preset.id);
      navigate("presets", { presetId: res.preset.id });
      toast.success(t("wizard.toast.createdTitle"), { description: t("wizard.toast.createdBody", { name: res.preset.name, build: res.preset.build }) });
    } catch (error) {
      toast.error(t("wizard.toast.createError"), { description: error instanceof Error ? error.message : String(error) });
    } finally {
      setCreating(false);
    }
  }

  const canNext =
    step === 0
      ? true
      : step === 1
        ? Boolean(selectedProcess)
        : step === 2
          ? Boolean(selectedModule)
          : step === 3
            ? testStable
            : !creating;

  return (
    <div className="relative flex h-full flex-col overflow-hidden bg-bg">
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0"
        style={{
          background:
            "radial-gradient(900px 520px at 78% -12%, rgba(124,92,255,0.22), transparent 60%), radial-gradient(700px 420px at 6% 108%, rgba(34,211,238,0.10), transparent 60%)",
        }}
      />
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0 opacity-[0.35]"
        style={{ backgroundImage: "radial-gradient(rgba(255,255,255,0.08) 1px, transparent 1px)", backgroundSize: "22px 22px", maskImage: "radial-gradient(700px 520px at 50% 40%, black, transparent 78%)" }}
      />

      <header className="relative z-10 flex items-center gap-3 px-6 pb-2 pt-5">
        <BrandMark size={26} />
        <span className="text-[12px] font-semibold uppercase tracking-[0.22em] text-fg">AIMFORGE</span>
        <span className="text-[11px] text-faint">{t("wizard.setupTag")}</span>
        <div className="ml-auto flex items-center gap-3">
          <span className="hidden items-center gap-1.5 text-[11px] text-faint md:flex">
            <Kbd>Esc</Kbd> {t("wizard.skipHint")}
          </span>
          <Button variant="ghost" size="sm" onClick={() => void skip()} loading={skipping}>
            <X className="size-3.5" />
            {forced ? t("wizard.closeWizard") : t("wizard.skipSetup")}
          </Button>
        </div>
      </header>

      {step > 0 ? (
        <div className="relative z-10 mx-auto w-full max-w-[780px] px-6 pt-2">
          <div className="flex items-center gap-1.5">
            {STEP_KEYS.slice(1).map((key, i) => {
              const index = i + 1;
              const done = step > index;
              const active = step === index;
              return (
                <div key={key} className="flex flex-1 items-center gap-1.5">
                  <span
                    className={cn(
                      "flex size-[22px] shrink-0 items-center justify-center rounded-full border font-mono text-[10px] transition-colors",
                      done ? "border-ok/40 bg-ok/15 text-ok" : active ? "border-accent bg-accent text-white shadow-[0_0_0_4px_rgba(124,92,255,0.18)]" : "border-line bg-surface text-faint",
                    )}
                  >
                    {done ? <Check className="size-3" /> : index}
                  </span>
                  <span className={cn("hidden text-[11px] font-medium sm:inline", active ? "text-fg" : done ? "text-muted" : "text-faint")}>{t(`wizard.steps.${key}`)}</span>
                  {i < STEP_KEYS.length - 2 ? <span className={cn("ml-1 h-px flex-1 rounded-full", done ? "bg-ok/40" : "bg-line")} /> : null}
                </div>
              );
            })}
          </div>
        </div>
      ) : null}

      <main className="scroll-thin relative z-10 min-h-0 flex-1 overflow-y-auto px-6 pb-8 pt-4">
        <div className="mx-auto w-full max-w-[780px]">
          <AnimatePresence mode="wait" initial={false}>
            <motion.div
              key={step}
              className={step === 0 ? "flex min-h-[calc(100vh-190px)] flex-col justify-center" : undefined}
              initial={{ opacity: 0, x: 18 }}
              animate={{ opacity: 1, x: 0 }}
              exit={{ opacity: 0, x: -14 }}
              transition={{ duration: 0.2, ease: [0.165, 0.84, 0.44, 1] }}
            >
              {step === 0 ? (
                <div className="flex flex-col items-center text-center">
                  <div className="relative mb-5">
                    <div className="absolute inset-0 rounded-[26px] bg-accent/30 blur-2xl" />
                    <div className="relative flex size-[68px] items-center justify-center rounded-[22px] border border-line-strong bg-surface-2 shadow-pop">
                      <BrandMark size={40} />
                    </div>
                  </div>
                  <Badge variant="default" className="mb-3 gap-1.5">
                    <Sparkles className="size-2.5" />
                    {t("wizard.welcome.badge")}
                  </Badge>
                  <h1 className="max-w-[560px] text-balance text-[30px] font-semibold leading-[1.1] tracking-[-0.03em] text-fg">{t("wizard.welcome.title")}</h1>
                  <p className="mt-3 max-w-[580px] text-balance text-[13px] leading-relaxed text-muted">{t("wizard.welcome.body")}</p>
                  <div className="mt-7 grid w-full grid-cols-1 gap-2.5 text-left sm:grid-cols-3">
                    {[
                      { icon: <FileSearch className="size-4" />, title: t("wizard.welcome.card1Title"), text: t("wizard.welcome.card1Text") },
                      { icon: <ShieldCheck className="size-4" />, title: t("wizard.welcome.card2Title"), text: t("wizard.welcome.card2Text") },
                      { icon: <Eye className="size-4" />, title: t("wizard.welcome.card3Title"), text: t("wizard.welcome.card3Text") },
                    ].map((f) => (
                      <div key={f.title} className="rounded-2xl border border-line bg-surface/70 p-3.5">
                        <span className="mb-2 flex size-8 items-center justify-center rounded-lg border border-line bg-surface-2 text-accent-2">{f.icon}</span>
                        <div className="text-[12.5px] font-semibold text-fg">{f.title}</div>
                        <p className="mt-1 text-[11px] leading-relaxed text-muted">{f.text}</p>
                      </div>
                    ))}
                  </div>
                  <div className="mt-8 flex items-center gap-3">
                    <Button variant="default" size="lg" onClick={() => setStep(1)}>
                      {t("wizard.welcome.start")}
                      <ArrowRight className="size-4" />
                    </Button>
                    <Button variant="ghost" size="lg" onClick={() => void skip()} loading={skipping}>
                      {t("wizard.welcome.skip")}
                    </Button>
                  </div>
                </div>
              ) : null}

              {step === 1 ? (
                <WizardCard step="01" title={t("wizard.process.title")} description={t("wizard.process.description")}>
                  <div className="mb-3 flex items-center gap-2">
                    <div className="relative flex-1">
                      <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-faint" />
                      <Input
                        value={processQuery}
                        onChange={(e) => setProcessQuery(e.target.value)}
                        placeholder={t("wizard.process.filterPlaceholder")}
                        aria-label={t("wizard.process.filterAria")}
                        className="h-9 pl-8"
                        autoFocus
                      />
                    </div>
                    <Button variant="secondary" size="icon" aria-label={t("wizard.process.refreshAria")} onClick={() => void refreshProcesses()} loading={processLoading}>
                      {processLoading ? null : <RefreshCw className="size-3.5" />}
                    </Button>
                  </div>
                  <div className="relative">
                    <div className="scroll-thin max-h-[318px] space-y-1.5 overflow-y-auto pr-1">
                      {processLoading && processes.length === 0 ? (
                        <div className="space-y-1.5">
                          {Array.from({ length: 5 }, (_, i) => (
                            <div key={i} className="h-12 animate-pulse rounded-xl border border-line bg-surface-2/50" />
                          ))}
                        </div>
                      ) : filteredProcesses.length === 0 ? (
                        <EmptyState
                          className="border-solid bg-surface-2/30 px-4 py-6"
                          icon={<Search />}
                          title={t("wizard.process.emptyTitle")}
                          description={t("wizard.process.emptyDescription")}
                          action={
                            <Button variant="secondary" size="sm" onClick={() => setProcessQuery("")}>
                              {t("wizard.process.clearFilter")}
                            </Button>
                          }
                        />
                      ) : (
                        filteredProcesses.map((proc) => {
                          const active = selectedProcess?.name === proc.name && selectedProcess.pid === proc.pid;
                          return (
                            <button
                              key={`${proc.name}-${proc.pid}`}
                              type="button"
                              role="radio"
                              aria-checked={active}
                              onClick={() => {
                                setSelectedProcess(proc);
                                setSelectedModule(null);
                                setTestRuns([]);
                              }}
                              className={cn(
                                "flex w-full items-center gap-3 rounded-xl border px-3 py-2.5 text-left transition-[border-color,background-color] duration-150",
                                active ? "border-accent/60 bg-accent/[0.08] shadow-[0_0_0_1px_rgba(124,92,255,0.25)]" : "border-line bg-surface-2/40 hover:border-line-strong hover:bg-surface-2/70",
                              )}
                            >
                              <span className={cn("flex size-8 shrink-0 items-center justify-center rounded-lg border font-mono text-[10px]", active ? "border-accent/40 bg-accent/15 text-[#c3b5ff]" : "border-line bg-surface text-faint")}>
                                {proc.simulated ? <Play className="size-3.5" /> : proc.name.slice(0, 2).toUpperCase()}
                              </span>
                              <span className="min-w-0 flex-1">
                                <span className="flex items-center gap-2">
                                  <span className="truncate font-mono text-[12.5px] text-fg">{proc.name}</span>
                                  {proc.simulated ? <Badge variant="ok">{t("wizard.process.simulatedBadge")}</Badge> : <span className="font-mono text-[10.5px] text-faint">pid {proc.pid}</span>}
                                </span>
                                <span className="mt-0.5 block truncate text-[10.5px] text-faint">{proc.note ?? proc.exe ?? t("wizard.process.running")}</span>
                              </span>
                              {active ? <Check className="size-4 shrink-0 text-accent-2" /> : null}
                            </button>
                          );
                        })
                      )}
                    </div>
                    <div aria-hidden className="pointer-events-none absolute inset-x-0 bottom-0 h-9 rounded-b-xl bg-gradient-to-t from-[#15151d] to-transparent" />
                  </div>
                  {selectedProcess && !selectedProcess.simulated ? (
                    <p className="mt-3 rounded-lg border border-line bg-surface-2/50 px-2.5 py-2 text-[11px] leading-relaxed text-muted">
                      {matchedGame ? (
                        matchedGame.signatureHealth === "ok" ? (
                          <>{t("wizard.process.matchedOk", { title: matchedGame.title, build: matchedGame.build })}</>
                        ) : (
                          <>{t("wizard.process.matchedWarn", { title: matchedGame.title, build: matchedGame.build, note: matchedGame.signatureNote ?? "" })}</>
                        )
                      ) : (
                        <>{t("wizard.process.notMatched")}</>
                      )}
                    </p>
                  ) : null}
                </WizardCard>
              ) : null}

              {step === 2 ? (
                <WizardCard step="02" title={t("wizard.module.title")} description={t("wizard.module.description")}>
                  {modulesLoading ? (
                    <div className="space-y-1.5">
                      {Array.from({ length: 4 }, (_, i) => (
                        <div key={i} className="h-14 animate-pulse rounded-xl border border-line bg-surface-2/50" />
                      ))}
                    </div>
                  ) : moduleError && modules.length === 0 ? (
                    <EmptyState
                      className="border-solid"
                      icon={<Layers />}
                      title={t("wizard.module.errorTitle")}
                      description={moduleError}
                      action={
                        <Button variant="secondary" size="sm" onClick={() => setStep(1)}>
                          {t("wizard.module.pickAnother")}
                        </Button>
                      }
                    />
                  ) : modules.length === 0 ? (
                    <EmptyState
                      className="border-solid"
                      icon={<Layers />}
                      title={t("wizard.module.emptyTitle")}
                      description={t("wizard.module.emptyDescription")}
                      action={
                        <Button variant="secondary" size="sm" onClick={() => setStep(1)}>
                          {t("wizard.module.pickAnother")}
                        </Button>
                      }
                    />
                  ) : (
                    <div role="radiogroup" aria-label={t("wizard.module.title")} className="scroll-thin max-h-[300px] space-y-1.5 overflow-y-auto pr-1">
                      {modules.map((mod) => {
                        const active = selectedModule?.name === mod.name && selectedModule.baseHex === mod.baseHex;
                        return (
                          <button
                            key={`${mod.name}-${mod.baseHex}`}
                            type="button"
                            role="radio"
                            aria-checked={active}
                            onClick={() => setSelectedModule(mod)}
                            className={cn(
                              "flex w-full items-center gap-3 rounded-xl border px-3 py-2.5 text-left transition-[border-color,background-color] duration-150",
                              active ? "border-accent/60 bg-accent/[0.08] shadow-[0_0_0_1px_rgba(124,92,255,0.25)]" : "border-line bg-surface-2/40 hover:border-line-strong hover:bg-surface-2/70",
                            )}
                          >
                            <span className={cn("flex size-8 shrink-0 items-center justify-center rounded-lg border", active ? "border-accent/40 bg-accent/15 text-[#c3b5ff]" : "border-line bg-surface text-faint")}>
                              <Boxes className="size-3.5" />
                            </span>
                            <span className="min-w-0 flex-1">
                              <span className="flex items-center gap-2">
                                <span className="truncate font-mono text-[12.5px] text-fg">{mod.name}</span>
                                {mod.name.toLowerCase() === selectedProcess?.name.toLowerCase() ? <Badge variant="default">{t("wizard.module.mainModule")}</Badge> : null}
                              </span>
                              <span className="mt-0.5 flex items-center gap-2 font-mono text-[10.5px] text-muted">
                                <span className="text-accent-2">{mod.baseHex}</span>
                                <span>·</span>
                                <span>{formatBytes(mod.size)}</span>
                                <span className="hidden truncate sm:inline" title={mod.path}>
                                  · {mod.path}
                                </span>
                              </span>
                            </span>
                            {active ? <Check className="size-4 shrink-0 text-accent-2" /> : null}
                          </button>
                        );
                      })}
                    </div>
                  )}
                </WizardCard>
              ) : null}

              {step === 3 ? (
                <WizardCard step="03" title={t("wizard.sig.title")} description={t("wizard.sig.description")}>
                  <div className="grid grid-cols-1 gap-4 lg:grid-cols-[minmax(0,1.05fr)_minmax(0,0.95fr)]">
                    <div className="space-y-3">
                      <Field label={t("wizard.sig.patternLabel")} htmlFor="wiz-pattern" error={patternError ?? (pattern.trim() && aobTokenError(pattern)) ?? null} hint={t("wizard.sig.patternHint")}>
                        <Input
                          id="wiz-pattern"
                          mono
                          value={pattern}
                          onChange={(e) => setSignature({ pattern: e.target.value })}
                          placeholder="48 8B 05 ?? ?? ?? ?? 48 85 C0"
                          invalid={Boolean(patternError) || Boolean(pattern.trim() && aobTokenError(pattern))}
                          spellCheck={false}
                          autoComplete="off"
                          autoFocus
                        />
                      </Field>
                      {pattern.trim() && !aobTokenError(pattern) ? (
                        <div className="rounded-lg border border-line bg-[#0d0d13] px-2.5 py-2">
                          <AobTokens pattern={pattern} className="gap-x-1.5 gap-y-1 text-[11px]" />
                        </div>
                      ) : null}
                      {templatePreset && templatePreset.sigset.length > 0 ? (
                        <div>
                          <div className="mb-1.5 text-[10px] font-semibold uppercase tracking-[0.14em] text-faint">{t("wizard.sig.presetSigs")}</div>
                          <div className="flex flex-wrap gap-1.5">
                            {templatePreset.sigset.map((s) => (
                              <button
                                key={s.id}
                                type="button"
                                onClick={() => setSignature({ pattern: s.pattern, kind: s.kind, xref: s.xrefOffset === null ? "" : String(s.xrefOffset), addend: s.addend })}
                                className="inline-flex h-6 items-center gap-1.5 rounded-md border border-line bg-surface-2 px-2 text-[10.5px] text-muted transition-colors hover:border-accent/40 hover:text-fg"
                              >
                                <CircleDot className="size-3 text-accent-2" />
                                {s.label}
                              </button>
                            ))}
                          </div>
                        </div>
                      ) : null}
                      <div className="grid grid-cols-[1fr_92px_96px] gap-2.5">
                        <Field label={t("wizard.sig.modeLabel")} htmlFor="wiz-kind">
                          <Segmented<SignatureKind>
                            layoutGroup="wizard-kind"
                            aria-label={t("wizard.sig.modeLabel")}
                            className="w-full"
                            value={kind}
                            onChange={(k) => setSignature({ kind: k })}
                            options={[
                              { value: "rip32", label: t("wizard.sig.modeRip") },
                              { value: "direct", label: t("wizard.sig.modeDirect") },
                            ]}
                          />
                        </Field>
                        <Field label={t("wizard.sig.xrefLabel")} htmlFor="wiz-xref" error={kind === "rip32" && xrefInvalid ? t("wizard.sig.xrefOverrun") : undefined}>
                          <Input
                            id="wiz-xref"
                            type="number"
                            min={0}
                            max={Math.max(0, tokens.length - 4)}
                            value={xrefText}
                            onChange={(e) => setSignature({ xref: e.target.value })}
                            disabled={kind !== "rip32"}
                            invalid={xrefInvalid}
                            className="px-1.5 text-center font-mono text-[11.5px]"
                          />
                        </Field>
                        <Field label={t("wizard.sig.addendLabel")} htmlFor="wiz-addend">
                          <OffsetInput id="wiz-addend" value={addend} onChange={(v) => setSignature({ addend: v })} ariaLabel={t("wizard.sig.addendAria")} className="px-1.5 text-[11px]" />
                        </Field>
                      </div>
                      <Button variant="default" onClick={() => void runTest3x()} loading={testBusy} disabled={Boolean(aobTokenError(pattern)) || xrefInvalid}>
                        <Play className="size-3.5" />
                        {t("wizard.sig.test")}
                      </Button>
                    </div>

                    <div className="rounded-2xl border border-line bg-surface-2/40 p-3.5">
                      {testRuns.length === 0 ? (
                        <div className="flex h-full min-h-[190px] flex-col items-center justify-center text-center">
                          <div className="mb-2.5 flex size-10 items-center justify-center rounded-xl border border-line bg-surface text-faint">
                            <FileSearch className="size-4" />
                          </div>
                          <p className="text-[12.5px] font-medium text-fg">{t("wizard.sig.emptyTitle")}</p>
                          <p className="mt-1 max-w-[260px] text-[11px] leading-relaxed text-muted">
                            {matchedPreset ? t("wizard.sig.emptyBodySim") : t("wizard.sig.emptyBody")}
                          </p>
                        </div>
                      ) : (
                        <div>
                          <div className="space-y-1.5">
                            {Array.from({ length: RUN_COUNT }, (_, i) => {
                              const run = testRuns[i];
                              return (
                                <div key={i} className="flex items-center gap-2 rounded-lg border border-line bg-surface px-2.5 py-1.5 font-mono text-[10.5px]">
                                  <span className="text-faint">{t("wizard.sig.run", { n: i + 1 })}</span>
                                  {run ? (
                                    run.ok ? (
                                      <>
                                        <Check className="size-3 shrink-0 text-ok" />
                                        <span className="text-ok">{t("wizard.sig.runOk")}</span>
                                        <span className="ml-auto truncate text-accent-2">{run.resolvedHex ?? t("wizard.sig.noResolved")}</span>
                                      </>
                                    ) : (
                                      <>
                                        <X className="size-3 shrink-0 text-danger" />
                                        <span className="text-[#fca5a5]">{t("wizard.sig.runFail")}</span>
                                      </>
                                    )
                                  ) : (
                                    <span className="text-faint">{testBusy ? "…" : t("wizard.sig.runPending")}</span>
                                  )}
                                </div>
                              );
                            })}
                          </div>

                          {testRuns.length === RUN_COUNT && allRunsOk ? (
                            testStable ? (
                              <div className="mt-3 flex items-center gap-2 rounded-lg border border-ok/30 bg-ok/10 px-2.5 py-2 text-[11.5px] font-medium text-ok">
                                <Check className="size-3.5 shrink-0" />
                                {t("wizard.sig.stable")}
                              </div>
                            ) : (
                              <div className="mt-3 flex items-center gap-2 rounded-lg border border-warn/30 bg-warn/10 px-2.5 py-2 text-[11.5px] font-medium text-warn">
                                <X className="size-3.5 shrink-0" />
                                {t("wizard.sig.unstable")}
                              </div>
                            )
                          ) : testBusy ? (
                            <p className="mt-3 text-[11px] text-faint">{t("wizard.sig.needThree")}</p>
                          ) : testRuns.length > 0 && testRuns.length < RUN_COUNT ? (
                            <p className="mt-3 text-[11px] text-[#fca5a5]">{t("wizard.sig.needThree")}</p>
                          ) : null}

                          {testResult ? (
                            testResult.ok ? (
                              <div className="mt-3">
                                <div className="flex items-center gap-3">
                                  <RingGauge value={Math.round(testResult.confidence * 100)} size={62} stroke={6} tone={testResult.matchCount === 1 ? "ok" : "warn"} aria-label={`${t("wizard.sig.confidenceAria", { value: Math.round(testResult.confidence * 100) })}`}>
                                    <span className="font-mono text-[13px] font-semibold text-fg">{Math.round(testResult.confidence * 100)}%</span>
                                  </RingGauge>
                                  <div className="min-w-0">
                                    <div className="text-[12.5px] font-semibold text-fg">
                                      {testResult.matchCount === 1 ? t("wizard.sig.uniqueTitle") : t("wizard.sig.multiTitle", { n: testResult.matchCount })}
                                    </div>
                                    <p className="mt-0.5 text-[11px] leading-relaxed text-muted">{testResult.matchCount === 1 ? t("wizard.sig.uniqueBody") : t("wizard.sig.multiBody")}</p>
                                  </div>
                                </div>
                                <div className="mt-3 space-y-1.5">
                                  {testResult.matches.slice(0, 3).map((m) => (
                                    <div key={m.matchAddressHex} className="rounded-lg border border-line bg-surface px-2.5 py-2">
                                      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 font-mono text-[11px]">
                                        <span className="text-fg">{m.matchAddressHex}</span>
                                        <span className="text-faint">→</span>
                                        {m.resolvedHex ? <span className="text-accent-2">{m.resolvedHex}</span> : <span className="text-faint">{t("wizard.sig.noResolved")}</span>}
                                      </div>
                                      {m.disp !== null ? (
                                        <div className="mt-0.5 font-mono text-[10px] text-faint">
                                          {t("wizard.sig.disp")} {m.disp < 0 ? "-" : "+"}0x{Math.abs(m.disp).toString(16).toUpperCase()}
                                        </div>
                                      ) : null}
                                    </div>
                                  ))}
                                  {testResult.matchCount > 3 ? <div className="text-center font-mono text-[10px] text-faint">{t("wizard.sig.more", { n: testResult.matchCount - 3 })}</div> : null}
                                </div>
                              </div>
                            ) : (
                              <div className="mt-3">
                                <div className="flex items-center gap-2">
                                  <Badge variant="danger">{t("wizard.sig.noMatch")}</Badge>
                                  <span className="font-mono text-[10px] text-faint">{testResult.tookMs.toFixed(2)} ms</span>
                                </div>
                                <p className="mt-2 text-[12px] leading-relaxed text-[#fca5a5]">{testResult.error ?? t("wizard.sig.noMatchFallback")}</p>
                                <p className="mt-2 text-[11px] leading-relaxed text-muted">{t("wizard.sig.noMatchHint")}</p>
                              </div>
                            )
                          ) : null}
                        </div>
                      )}
                    </div>
                  </div>
                </WizardCard>
              ) : null}

              {step === 4 ? (
                <WizardCard step="04" title={t("wizard.review.title")} description={t("wizard.review.description")}>
                  <div className="grid grid-cols-1 gap-4 lg:grid-cols-[minmax(0,0.95fr)_minmax(0,1.05fr)]">
                    <div className="space-y-3">
                      <Field label={t("wizard.review.nameLabel")} htmlFor="wiz-name" error={presetName.trim() === "" ? t("wizard.review.nameRequired") : null}>
                        <Input id="wiz-name" value={presetName} onChange={(e) => setPresetName(e.target.value)} maxLength={64} autoFocus />
                      </Field>
                      <div className="grid grid-cols-[1fr_110px] gap-2.5">
                        <Field label={t("wizard.review.gameLabel")} htmlFor="wiz-game">
                          <Input id="wiz-game" value={gameTitle} onChange={(e) => setGameTitle(e.target.value)} />
                        </Field>
                        <Field label={t("wizard.review.buildLabel")} htmlFor="wiz-build">
                          <Input id="wiz-build" mono value={build} onChange={(e) => setBuild(e.target.value)} maxLength={32} />
                        </Field>
                      </div>
                      <div className="rounded-xl border border-line bg-surface-2/40 p-3">
                        <div className="text-[10px] font-semibold uppercase tracking-[0.14em] text-faint">{t("wizard.review.outputTitle")}</div>
                        <p className="mt-1 text-[11.5px] leading-relaxed text-muted">
                          {settings?.defaultSink === "serial" || settings?.defaultSink === "udp"
                            ? t("wizard.review.outputLinePort", { sink: settings.defaultSink, port: settings.defaultPort || "—" })
                            : t("wizard.review.outputLine", { sink: settings?.defaultSink ?? "sendinput" })}
                          {settings?.defaultSink === "serial" || settings?.defaultSink === "udp" ? (settings?.defaultPort ? "" : t("wizard.review.outputFallback")) : ""}
                          {t("wizard.review.outputHz", { hz: settings?.defaultHz ?? 125 })}
                        </p>
                      </div>
                    </div>
                    <div className="space-y-2">
                      <SummaryRow
                        icon={<Cpu className="size-3.5" />}
                        label={t("wizard.review.process")}
                        value={selectedProcess?.name ?? "—"}
                        sub={selectedProcess ? (selectedProcess.simulated ? t("wizard.process.simulatedBadge") : `pid ${selectedProcess.pid}`) : null}
                      />
                      <SummaryRow icon={<Layers className="size-3.5" />} label={t("wizard.review.module")} value={selectedModule?.name ?? "—"} sub={selectedModule ? `${selectedModule.baseHex} · ${formatBytes(selectedModule.size)}` : null} />
                      <SummaryRow
                        icon={<CircleDot className="size-3.5" />}
                        label={t("wizard.review.firstSig")}
                        value={pattern.trim()}
                        sub={testResult ? t("wizard.review.firstSigSub", { n: testResult.matchCount, addr: testResult.resolvedHex ?? "—" }) : null}
                        mono
                      />
                      <SummaryRow icon={<Sparkles className="size-3.5" />} label={t("wizard.review.provider")} value="MEM" sub={t("wizard.review.providerSub")} />
                      <p className="flex items-start gap-2 pt-1 text-[10.5px] leading-relaxed text-faint">
                        <ShieldCheck className="mt-0.5 size-3.5 shrink-0 text-ok" />
                        {t("wizard.review.readOnlyNote")}
                      </p>
                    </div>
                  </div>
                </WizardCard>
              ) : null}
            </motion.div>
          </AnimatePresence>
        </div>
      </main>

      {step > 0 ? (
        <footer className="relative z-10 border-t border-line bg-[#0b0b10]/70 px-6 py-3.5 backdrop-blur-xl">
          <div className="mx-auto flex w-full max-w-[780px] items-center justify-between gap-3">
            <Button variant="secondary" onClick={() => setStep((s) => Math.max(0, s - 1))} disabled={creating}>
              <ArrowLeft className="size-3.5" />
              {t("wizard.footer.back")}
            </Button>
            <div className="hidden items-center gap-2 text-[11px] text-faint md:flex">
              {t("wizard.footer.step", { n: step, label: t(`wizard.footer.step.${STEP_KEYS[step]}`) })}
            </div>
            {step < 4 ? (
              <Button variant="default" onClick={() => setStep((s) => Math.min(4, s + 1))} disabled={!canNext}>
                {t("wizard.footer.continue")}
                <ArrowRight className="size-3.5" />
              </Button>
            ) : (
              <Button variant="default" onClick={() => void finish()} loading={creating} disabled={!canNext || presetName.trim() === ""}>
                <Check className="size-3.5" />
                {t("wizard.review.create")}
              </Button>
            )}
          </div>
        </footer>
      ) : null}
    </div>
  );
}

function WizardCard({ step, title, description, children }: { step: string; title: string; description: string; children: React.ReactNode }) {
  return (
    <div className="glass rounded-[20px] border border-line-strong p-5 shadow-pop sm:p-6">
      <div className="mb-4">
        <div className="mb-2 flex items-center gap-2">
          <span className="flex size-7 items-center justify-center rounded-lg border border-accent/35 bg-accent/10 font-mono text-[11px] font-medium text-[#c3b5ff]">{step}</span>
          <span className="text-[10px] font-semibold uppercase tracking-[0.18em] text-faint">{t("wizard.cardTag")}</span>
        </div>
        <h2 className="text-[21px] font-semibold leading-tight tracking-[-0.02em] text-fg">{title}</h2>
        <p className="mt-1.5 max-w-[660px] text-[12px] leading-relaxed text-muted">{description}</p>
      </div>
      {children}
    </div>
  );
}

function SummaryRow({ icon, label, value, sub, mono }: { icon: React.ReactNode; label: string; value: string; sub: string | null; mono?: boolean }) {
  return (
    <div className="flex items-start gap-2.5 rounded-xl border border-line bg-surface-2/40 px-3 py-2.5">
      <span className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-md border border-line bg-surface text-accent-2">{icon}</span>
      <div className="min-w-0 flex-1">
        <div className="text-[9.5px] font-semibold uppercase tracking-[0.14em] text-faint">{label}</div>
        <div className={cn("mt-0.5 break-all text-[12px] text-fg", mono && "font-mono text-[11px]")}>{value}</div>
        {sub ? <div className="mt-0.5 break-all font-mono text-[10px] text-faint">{sub}</div> : null}
      </div>
    </div>
  );
}
