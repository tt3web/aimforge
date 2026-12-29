import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AlertTriangle, ArrowRight, Check, Copy, Download, Ellipsis, Plus, RotateCcw, Save, SlidersHorizontal, Trash2, Wand2 } from "lucide-react";
import { toast } from "sonner";
import { ScreenHeader } from "@/components/ScreenHeader";
import { Button } from "@/ui/button";
import { Badge } from "@/ui/badge";
import { Select } from "@/ui/controls";
import { Dialog, DialogBody, DialogContent, DialogFooter, DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from "@/ui/overlays";
import { EmptyState, Skeleton } from "@/ui/misc";
import { IdentityColumn } from "./preset-editor/IdentityColumn";
import { MemoryColumn } from "./preset-editor/MemoryColumn";
import { AimColumn } from "./preset-editor/AimColumn";
import type { ValidationIssue, VerifyState } from "./preset-editor/shared";
import { useAppStore } from "@/stores/app";
import { useEngineStore } from "@/stores/engine";
import { isEditorDirty, useEditorStore } from "@/stores/editor";
import { useDeletePreset, useDuplicatePreset, usePresets, useSavePreset } from "@/lib/queries";
import { api } from "@/lib/ipc";
import { validatePreset, type Preset } from "@/schemas";
import { diffValues } from "@/lib/diff";
import { cn } from "@/lib/utils";
import { t } from "@/i18n";
import { localizeIssueMessage } from "@/i18n/issues";

interface PendingSwitch {
  target: Preset;
}

export function PresetEditorScreen() {
  const presetsQuery = usePresets();
  const presets = useMemo(() => presetsQuery.data ?? [], [presetsQuery.data]);
  const editorPresetId = useAppStore((s) => s.editorPresetId);
  const setEditorPresetId = useAppStore((s) => s.setEditorPresetId);
  const navigate = useAppStore((s) => s.navigate);
  const openWizard = useAppStore((s) => s.openWizard);
  const status = useEngineStore((s) => s.status);
  const baseline = useEditorStore((s) => s.baseline);
  const draft = useEditorStore((s) => s.draft);
  const load = useEditorStore((s) => s.load);
  const update = useEditorStore((s) => s.update);
  const saved = useEditorStore((s) => s.saved);
  const discard = useEditorStore((s) => s.discard);
  const save = useSavePreset();
  const duplicate = useDuplicatePreset();
  const removePreset = useDeletePreset();

  const target = useMemo(() => presets.find((p) => p.id === editorPresetId) ?? presets[0] ?? null, [presets, editorPresetId]);
  const dirty = useMemo(() => isEditorDirty(baseline, draft), [baseline, draft]);
  const validation = useMemo(() => (draft ? validatePreset(draft) : { ok: true as const }), [draft]);
  const issues: ValidationIssue[] = validation.ok ? [] : validation.issues;
  const diff = useMemo(() => (baseline && draft ? diffValues(baseline, draft) : []), [baseline, draft]);

  const [pendingSwitch, setPendingSwitch] = useState<PendingSwitch | null>(null);
  const [diffOpen, setDiffOpen] = useState(false);
  const [verify, setVerify] = useState<VerifyState>({ status: "idle", report: null, error: null, at: null });
  const draftRef = useRef(draft);
  draftRef.current = draft;
  const verifySeq = useRef(0);

  /* ---------------- load + guarded preset switching ---------------- */
  useEffect(() => {
    if (!target) return;
    if (!draft) {
      load(target);
      return;
    }
    if (draft.id === target.id) return;
    if (!dirty) {
      load(target);
      return;
    }
    setPendingSwitch({ target });
  }, [target, draft, dirty, load]);

  /* ---------------- live verification (debounced, stale-safe) ---------------- */
  const verifyKey = draft ? JSON.stringify([draft.id, draft.provider, draft.process, draft.module, draft.sigset, draft.chains]) : "";
  const runVerify = useCallback(async () => {
    const current = draftRef.current;
    if (!current) return;
    const mine = ++verifySeq.current;
    setVerify((v) => ({ ...v, status: "verifying", error: null }));
    try {
      const report = await api.presetVerify(current);
      if (mine === verifySeq.current) setVerify({ status: "done", report, error: null, at: Date.now() });
    } catch (error) {
      if (mine === verifySeq.current) setVerify({ status: "error", report: null, error: error instanceof Error ? error.message : String(error), at: Date.now() });
    }
  }, []);

  useEffect(() => {
    if (!draft) return;
    const timer = window.setTimeout(() => {
      void runVerify();
    }, 480);
    return () => window.clearTimeout(timer);
  }, [verifyKey, runVerify]);

  /* ---------------- keyboard + unload guards ---------------- */
  useEffect(() => {
    if (!dirty) return;
    const handler = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", handler);
    return () => window.removeEventListener("beforeunload", handler);
  }, [dirty]);

  const requestSave = useCallback(() => {
    const current = draftRef.current;
    if (!current) return;
    if (!dirty) {
      toast.info(t("presets.toastNothingToSave"));
      return;
    }
    if (!validation.ok) {
      toast.error(t("presets.toastFieldsNeedAttention", { count: issues.length }), { description: issues.slice(0, 2).map((i) => `${i.path}: ${localizeIssueMessage(i.message)}`).join(" · ") });
      return;
    }
    setDiffOpen(true);
  }, [dirty, validation, issues]);

  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
        event.preventDefault();
        requestSave();
      }
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [requestSave]);

  async function confirmSave() {
    if (!draft) return;
    const result = await save.mutateAsync(draft);
    saved(result.preset);
    setDiffOpen(false);
  }

  async function handleNewPreset() {
    if (!draft) return;
    if (dirty) {
      toast.info(t("presets.toastSaveOrDiscardTitle"), { description: t("presets.toastSaveOrDiscardDesc") });
      return;
    }
    const copy = await duplicate.mutateAsync(draft.id);
    load(copy);
    setEditorPresetId(copy.id);
  }

  async function handleExport() {
    if (!draft) return;
    try {
      const res = await api.exportPreset(draft.id);
      toast.success(t("presets.toastExported"), { description: res.path });
    } catch (error) {
      toast.error(t("presets.toastExportFailed"), { description: error instanceof Error ? error.message : String(error) });
    }
  }

  async function handleDelete() {
    if (!draft) return;
    const current = draft;
    const removed = await removePreset.mutateAsync(current.id).catch(() => false);
    if (removed) {
      useEditorStore.setState({ presetId: null, baseline: null, draft: null });
      const next = presets.find((p) => p.id !== current.id);
      if (next) {
        load(next);
        setEditorPresetId(next.id);
      }
    }
  }

  /* ---------------- render ---------------- */
  if (presetsQuery.isLoading) {
    return (
      <div className="flex h-full flex-col px-5 pb-5 pt-4">
        <div className="pb-4">
          <Skeleton className="h-3 w-20" />
          <Skeleton className="mt-3 h-6 w-48" />
          <Skeleton className="mt-3 h-3 w-[420px]" />
        </div>
        <div className="grid min-h-0 flex-1 grid-cols-3 gap-3.5">
          <Skeleton className="h-full rounded-2xl" />
          <Skeleton className="h-full rounded-2xl" />
          <Skeleton className="h-full rounded-2xl" />
        </div>
      </div>
    );
  }

  if (!target && !draft) {
    return (
      <div className="flex h-full flex-col px-5 pb-5 pt-4">
        <ScreenHeader kicker={t("presets.kicker")} title={t("presets.title")} />
        <EmptyState
          className="mt-10"
          icon={<SlidersHorizontal />}
          title={t("presets.emptyTitle")}
          description={t("presets.emptyDesc")}
          action={
            <Button variant="default" onClick={() => openWizard(true)}>
              <Wand2 className="size-3.5" />
              {t("presets.runWizard")}
            </Button>
          }
        />
      </div>
    );
  }

  if (!draft) {
    return (
      <div className="flex h-full flex-col px-5 pb-5 pt-4">
        <ScreenHeader kicker={t("presets.kicker")} title={t("presets.title")} />
        <div className="grid min-h-0 flex-1 grid-cols-3 gap-3.5">
          <Skeleton className="h-full rounded-2xl" />
          <Skeleton className="h-full rounded-2xl" />
          <Skeleton className="h-full rounded-2xl" />
        </div>
      </div>
    );
  }

  const live = status.running && status.presetId === draft.id;
  const health = (() => {
    if (draft.provider === "cv") return { ok: true, text: t("presets.healthCv") };
    if (verify.status === "done" && verify.report) return verify.report.ok ? { ok: true, text: t("presets.healthVerified") } : { ok: false, text: t("presets.verifyFailed") };
    if (verify.status === "verifying") return { ok: true, text: t("presets.healthVerifying") };
    return { ok: true, text: t("presets.healthDraft") };
  })();

  const presetOptions = presets.map((p) => ({ value: p.id, label: `${p.name} · ${p.build}` }));
  const columnIssues = (prefixes: string[]) => issues.filter((issue) => prefixes.some((p) => issue.path === p || issue.path.startsWith(`${p}.`))).length;

  return (
    <div className="flex h-full min-h-0 flex-col px-5 pb-5 pt-4">
      <ScreenHeader
        kicker={t("presets.kicker")}
        title={t("presets.title")}
        subtitle={t("presets.subtitle")}
        actions={
          <>
            <Select
              aria-label={t("presets.choosePreset")}
              value={draft.id}
              onValueChange={(id) => setEditorPresetId(id)}
              options={presetOptions}
              className="w-[250px]"
            />
            <Button variant="ghost" size="icon" aria-label={t("presets.newFromThisAria")} title={t("presets.duplicateAsNew")} onClick={() => void handleNewPreset()} loading={duplicate.isPending}>
              {duplicate.isPending ? null : <Plus className="size-4" />}
            </Button>
            {live ? (
              <Badge variant="ok" className="gap-1">
                <span className="size-1.5 animate-pulse-dot rounded-full bg-ok" />
                {t("presets.liveBadge")}
              </Badge>
            ) : null}
            {dirty ? (
              <Badge variant="warn" className="gap-1">
                <span className="size-1.5 rounded-full bg-warn" />
                {t("presets.unsavedChanges")}
              </Badge>
            ) : (
              <Badge variant={health.ok ? "muted" : "danger"} className="gap-1">
                {health.text}
              </Badge>
            )}
            <Button variant="secondary" onClick={discard} disabled={!dirty}>
              <RotateCcw className="size-3.5" />
              {t("presets.discard")}
            </Button>
            <Button variant="default" onClick={requestSave} disabled={!dirty || !validation.ok} loading={save.isPending} title={t("presets.saveTitle")}>
              <Save className="size-3.5" />
              {t("common.save")}
            </Button>
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="secondary" size="icon" aria-label={t("presets.moreActions")}>
                  <Ellipsis className="size-4" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent>
                <DropdownMenuLabel>{t("presets.menuPreset", { build: draft.build })}</DropdownMenuLabel>
                <DropdownMenuItem onSelect={() => void handleExport()}>
                  <Download />
                  {t("presets.exportJson")}
                </DropdownMenuItem>
                <DropdownMenuItem onSelect={() => void handleNewPreset()}>
                  <Copy />
                  {t("common.duplicate")}
                </DropdownMenuItem>
                <DropdownMenuSeparator />
                <DropdownMenuItem onSelect={() => navigate("sessions")}>
                  <ArrowRight />
                  {t("presets.viewSessionLogs")}
                </DropdownMenuItem>
                <DropdownMenuItem danger onSelect={() => void handleDelete()}>
                  <Trash2 />
                  {t("presets.deletePreset")}
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </>
        }
      />

      {!validation.ok ? (
        <div className="mb-3 flex items-start gap-2 rounded-xl border border-danger/25 bg-danger/[0.06] px-3 py-2" role="alert">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-danger" />
          <div className="min-w-0 text-[11.5px] leading-relaxed">
            <span className="font-medium text-danger">
              {issues.length === 1 ? t("presets.issueToFixOne") : t("presets.issuesToFix", { count: issues.length })}
            </span>
            <span className="text-[#fca5a5]">
              {" — "}
              {issues
                .slice(0, 3)
                .map((i) => `${i.path}: ${localizeIssueMessage(i.message)}`)
                .join(" · ")}
              {issues.length > 3 ? ` · ${t("presets.moreIssues", { count: issues.length - 3 })}` : ""}
            </span>
          </div>
        </div>
      ) : null}

      <div className="min-h-0 flex-1 overflow-x-auto overflow-y-hidden">
        <div className="grid h-full min-w-[1030px] grid-cols-[minmax(272px,0.9fr)_minmax(336px,1.06fr)_minmax(368px,1.14fr)] gap-3.5">
          <section className="flex min-h-0 flex-col" aria-label={t("presets.colIdentityAria")}>
            <ColumnCaption letter="A" title={t("presets.colIdentity")} count={columnIssues(["name", "game", "build", "process", "module", "provider", "output", "hotkeys"])} />
            <div className="scroll-thin min-h-0 flex-1 overflow-y-auto overflow-x-hidden pr-1.5">
              <IdentityColumn draft={draft} issues={issues} onChange={update} />
            </div>
          </section>
          <section className="flex min-h-0 flex-col" aria-label={t("presets.colMemoryAria")}>
            <ColumnCaption letter="B" title={t("presets.colMemory")} count={columnIssues(["sigset", "chains", "layout", "bones"])} />
            <div className="scroll-thin min-h-0 flex-1 overflow-y-auto overflow-x-hidden pr-1.5">
              <MemoryColumn draft={draft} issues={issues} onChange={update} verify={verify} onReverify={() => void runVerify()} />
            </div>
          </section>
          <section className="flex min-h-0 flex-col" aria-label={t("presets.colAim")}>
            <ColumnCaption letter="C" title={t("presets.colAim")} count={columnIssues(["aim"])} />
            <div className="scroll-thin min-h-0 flex-1 overflow-y-auto overflow-x-hidden pr-1.5">
              <AimColumn draft={draft} issues={issues} onChange={update} live={live} />
            </div>
          </section>
        </div>
      </div>

      {/* Diff-before-save dialog */}
      <Dialog open={diffOpen} onOpenChange={(open) => !save.isPending && setDiffOpen(open)}>
        <DialogContent
          title={t("presets.diffTitle")}
          description={diff.length === 1 ? t("presets.diffDescOne", { build: draft.build }) : t("presets.diffDescMany", { count: diff.length, build: draft.build })}
          className="w-[min(660px,calc(100vw-32px))]"
        >
          <DialogBody className="max-h-[52vh]">
            {diff.length === 0 ? (
              <p className="py-6 text-center text-xs text-muted">{t("presets.diffNone")}</p>
            ) : (
              <ul className="space-y-1.5">
                {diff.slice(0, 60).map((entry) => (
                  <li key={entry.path} className="rounded-lg border border-line bg-surface-2/40 px-2.5 py-2">
                    <div className="break-all font-mono text-[10.5px] leading-snug text-muted">{entry.path}</div>
                    <div className="mt-1 flex flex-wrap items-center gap-1.5 font-mono text-[11px] leading-snug">
                      <span className="max-w-full break-all rounded bg-danger/10 px-1.5 py-0.5 text-[#fca5a5] line-through decoration-danger/30">{entry.before}</span>
                      <ArrowRight className="size-3 shrink-0 text-faint" />
                      <span className="max-w-full break-all rounded bg-ok/10 px-1.5 py-0.5 text-[#86efac]">{entry.after}</span>
                    </div>
                  </li>
                ))}
                {diff.length > 60 ? <li className="pt-1 text-center text-[11px] text-faint">{t("presets.diffMoreUnchanged", { count: diff.length - 60 })}</li> : null}
              </ul>
            )}
          </DialogBody>
          <DialogFooter>
            <Button variant="secondary" onClick={() => setDiffOpen(false)} disabled={save.isPending}>
              {t("presets.keepEditing")}
            </Button>
            <Button variant="default" onClick={() => void confirmSave()} loading={save.isPending} disabled={diff.length === 0}>
              <Check className="size-3.5" />
              {diff.length > 0
                ? diff.length === 1
                  ? t("presets.saveChangesOne")
                  : t("presets.saveChangesMany", { count: diff.length })
                : t("presets.savePreset")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* Dirty-state guard when switching presets */}
      <Dialog open={pendingSwitch !== null} onOpenChange={(open) => !open && setPendingSwitch(null)}>
        <DialogContent
          title={t("presets.discardTitle")}
          description={pendingSwitch ? t("presets.discardDesc", { current: draft.name, next: pendingSwitch.target.name }) : undefined}
          className="w-[min(470px,calc(100vw-32px))]"
        >
          <DialogFooter className="mt-1">
            <Button
              variant="secondary"
              onClick={() => {
                setEditorPresetId(draft.id);
                setPendingSwitch(null);
              }}
            >
              {t("presets.keepEditing")}
            </Button>
            <Button
              variant="danger"
              onClick={() => {
                if (pendingSwitch) {
                  load(pendingSwitch.target);
                  setEditorPresetId(pendingSwitch.target.id);
                }
                setPendingSwitch(null);
              }}
            >
              {t("presets.discardAndOpen", {
                name: pendingSwitch
                  ? `“${pendingSwitch.target.name.length > 22 ? `${pendingSwitch.target.name.slice(0, 22)}…` : pendingSwitch.target.name}”`
                  : t("presets.presetWord"),
              })}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}

function ColumnCaption({ letter, title, count }: { letter: string; title: string; count: number }) {
  return (
    <div className="mb-2 flex items-center gap-2 px-0.5">
      <span className="flex size-[18px] items-center justify-center rounded-md border border-line bg-surface-2 font-mono text-[9.5px] font-medium text-accent-2">{letter}</span>
      <span className="text-[10px] font-semibold uppercase tracking-[0.16em] text-faint">{title}</span>
      {count > 0 ? (
        <span className={cn("ml-auto inline-flex h-[18px] min-w-[18px] items-center justify-center rounded-md border px-1 font-mono text-[9.5px]", "border-danger/30 bg-danger/10 text-danger")}>{count}</span>
      ) : null}
    </div>
  );
}
