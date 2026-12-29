import { useCallback, useEffect, useRef, useState } from "react";
import { Activity, Crosshair, Loader2, Play, RefreshCw, SlidersHorizontal, TriangleAlert } from "lucide-react";
import { ScreenHeader } from "@/components/ScreenHeader";
import { EntityStream } from "@/components/EntityStream";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Card, SectionLabel } from "@/ui/card";
import { Slider } from "@/ui/controls";
import { Field, Input } from "@/ui/input";
import { Skeleton, StatusDot } from "@/ui/misc";
import { useApplyGame, useApplyOverview, useBootstrap, useSaveSettings } from "@/lib/queries";
import type { ApplyState } from "@/lib/ipc";
import { SettingsSchema, type Settings } from "@/schemas";
import { cn } from "@/lib/utils";
import { t } from "@/i18n";

const STATE_KEY: Record<ApplyState, string> = {
  green: "apply.stateGreen",
  yellow: "apply.stateYellow",
  red: "apply.stateRed",
};

const STATE_TONE: Record<ApplyState, "ok" | "warn" | "danger"> = {
  green: "ok",
  yellow: "warn",
  red: "danger",
};

interface RowOverride {
  state?: ApplyState;
  message?: string;
  error?: string;
}

function TuningSlider({
  id,
  label,
  value,
  display,
  min,
  max,
  step,
  onChange,
}: {
  id: string;
  label: string;
  value: number;
  display: string;
  min: number;
  max: number;
  step: number;
  onChange: (value: number) => void;
}) {
  return (
    <div>
      <div className="mb-1.5 flex items-center justify-between gap-2">
        <label htmlFor={id} className="text-[11px] font-medium text-muted">
          {label}
        </label>
        <span className="font-mono text-[11px] tabular-nums text-fg">{display}</span>
      </div>
      <Slider id={id} aria-label={label} value={value} min={min} max={max} step={step} onValueChange={onChange} />
    </div>
  );
}

export function ApplyScreen() {
  const overview = useApplyOverview();
  const bootstrap = useBootstrap();
  const applyGameMutation = useApplyGame();
  const [applying, setApplying] = useState<Record<string, boolean>>({});
  const [rowOverrides, setRowOverrides] = useState<Record<string, RowOverride>>({});
  // `undefined` = follow the engine snapshot until the first apply result arrives.
  const [runningGameId, setRunningGameId] = useState<string | null | undefined>(undefined);

  const games = overview.data?.games ?? [];
  const loading = overview.isLoading && !overview.data;
  const overviewError = overview.error ? (overview.error instanceof Error ? overview.error.message : String(overview.error)) : null;
  const engine = bootstrap.data?.engine ?? null;
  const activeRunningGameId = runningGameId !== undefined ? runningGameId : engine?.running ? engine.gameId : null;

  async function handleApply(gameId: string) {
    if (applying[gameId]) return;
    setApplying((prev) => ({ ...prev, [gameId]: true }));
    setRowOverrides((prev) => ({ ...prev, [gameId]: { ...prev[gameId], error: undefined } }));
    try {
      const result = await applyGameMutation.mutateAsync(gameId);
      setRowOverrides((prev) => ({ ...prev, [gameId]: { state: result.state, message: result.message } }));
      setRunningGameId(result.running ? gameId : null);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      setRowOverrides((prev) => ({ ...prev, [gameId]: { ...prev[gameId], error: t("apply.applyFailed", { message }) } }));
    } finally {
      setApplying((prev) => {
        if (!prev[gameId]) return prev;
        const next = { ...prev };
        delete next[gameId];
        return next;
      });
    }
  }

  return (
    <div className="flex h-full min-h-0 flex-col px-5 pb-5 pt-4">
      <ScreenHeader kicker={t("apply.kicker")} title={t("apply.title")} subtitle={t("apply.subtitle")} />

      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto pr-1">
        <div className="flex w-full max-w-[960px] flex-col gap-3.5 pb-4">
          {overviewError ? (
            <Card className="border-danger/25 bg-danger/[0.04]" role="alert">
              <div className="flex items-start gap-2.5 px-4 py-3">
                <TriangleAlert className="mt-0.5 size-4 shrink-0 text-danger" />
                <div className="min-w-0 flex-1">
                  <p className="text-[12px] font-medium text-fg">{t("apply.overviewTitle")}</p>
                  <p className="mt-0.5 break-words text-[11px] leading-relaxed text-[#fca5a5]">{overviewError}</p>
                </div>
                <Button variant="secondary" size="sm" onClick={() => void overview.refetch()} loading={overview.isFetching}>
                  <RefreshCw className="size-3.5" />
                  {t("apply.retry")}
                </Button>
              </div>
            </Card>
          ) : null}

          {overviewError && games.length === 0 ? null : (
            <Card>
              <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
                <div className="flex items-center gap-2">
                  <Crosshair className="size-3.5 text-faint" />
                  <SectionLabel>{t("apply.gamesLabel")}</SectionLabel>
                </div>
                {games.length > 0 ? (
                  <Badge variant="muted" className="font-mono text-[9.5px] normal-case tracking-normal">
                    {games.length}
                  </Badge>
                ) : null}
              </div>

              {loading ? (
                <div className="divide-y divide-line border-t border-line">
                  {Array.from({ length: 5 }, (_, index) => (
                    <div key={index} className="flex items-center justify-between gap-3 px-4 py-3">
                      <div className="min-w-0 flex-1 space-y-1.5">
                        <Skeleton className="h-3 w-40" />
                        <Skeleton className="h-2.5 w-64 max-w-full" />
                      </div>
                      <Skeleton className="h-8 w-[104px]" />
                    </div>
                  ))}
                </div>
              ) : games.length === 0 ? (
                <p className="border-t border-line px-4 py-8 text-center text-[12px] text-muted">{t("apply.emptyGames")}</p>
              ) : (
                <ul className="divide-y divide-line border-t border-line">
                  {games.map((game) => {
                    const override = rowOverrides[game.gameId];
                    const state = override?.state ?? game.state;
                    const applyingRow = Boolean(applying[game.gameId]);
                    const isRunning = activeRunningGameId === game.gameId;
                    const detail = override?.error ?? override?.message ?? game.detail;
                    const stateLabel = t(STATE_KEY[state]);
                    const label = isRunning ? t("apply.running") : state === "green" ? t("apply.start") : t("apply.apply");
                    return (
                      <li key={game.gameId} className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-3 px-4 py-3">
                        <div className="min-w-0">
                          <div className="flex min-w-0 items-center gap-2">
                            <span role="img" aria-label={t("apply.stateAria", { state: stateLabel })} title={stateLabel} className="inline-flex shrink-0">
                              <StatusDot tone={STATE_TONE[state]} pulse={isRunning || applyingRow} />
                            </span>
                            <span className="truncate text-[13px] font-semibold tracking-[-0.01em] text-fg">{game.title}</span>
                            <span className="max-w-[45%] shrink-0 truncate font-mono text-[10.5px] text-faint" title={game.process}>
                              {game.process}
                            </span>
                          </div>
                          <div aria-live="polite" className={cn("mt-1 flex min-w-0 items-center gap-1.5 text-[11px] leading-snug", override?.error ? "text-danger" : "text-muted")}>
                            {applyingRow ? (
                              <>
                                <Loader2 className="size-3 shrink-0 animate-spin text-accent-2" aria-hidden />
                                <span className="truncate">{t("apply.applying")}</span>
                              </>
                            ) : (
                              <span className="truncate" title={detail}>
                                {detail}
                              </span>
                            )}
                          </div>
                        </div>
                        <Button
                          variant={isRunning ? "ok" : state === "green" ? "default" : "secondary"}
                          size="default"
                          className="min-w-[104px]"
                          disabled={applyingRow}
                          onClick={() => void handleApply(game.gameId)}
                        >
                          {isRunning ? <Activity className="size-3.5" /> : state === "green" ? <Play className="size-3.5" /> : <Crosshair className="size-3.5" />}
                          {label}
                        </Button>
                      </li>
                    );
                  })}
                </ul>
              )}
            </Card>
          )}

          <EntityStream />

          <TuningCard />
        </div>
      </div>
    </div>
  );
}

function TuningCard() {
  const bootstrap = useBootstrap();
  const serverSettings = bootstrap.data?.settings ?? null;
  const save = useSaveSettings();
  const [draft, setDraft] = useState<Settings | null>(serverSettings);
  const [hzText, setHzText] = useState(() => (serverSettings ? String(serverSettings.defaultHz) : ""));
  const [saveState, setSaveState] = useState<"saving" | "saved" | "error">("saved");
  const [saveError, setSaveError] = useState<string | null>(null);
  const draftRef = useRef<Settings | null>(serverSettings);
  const serverRef = useRef<Settings | null>(serverSettings);
  const timerRef = useRef<number | null>(null);
  const saveSeqRef = useRef(0);
  const mountedRef = useRef(true);

  useEffect(() => {
    serverRef.current = serverSettings;
    if (!serverSettings || draftRef.current) return;
    draftRef.current = serverSettings;
    setDraft(serverSettings);
    setHzText(String(serverSettings.defaultHz));
  }, [serverSettings]);

  const flush = useCallback(async () => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    const current = draftRef.current;
    const base = serverRef.current ?? current;
    if (!current || !base) return;
    // Start from the complete cached Settings and overwrite only the fields owned by Ajustes.
    const candidate: Settings = {
      ...base,
      manifestUrl: current.manifestUrl,
      aimTuning: { ...current.aimTuning },
      defaultHz: current.defaultHz,
      hotkeys: {
        ...base.hotkeys,
        toggle: current.hotkeys.toggle,
        holdAim: current.hotkeys.holdAim,
        panic: current.hotkeys.panic,
      },
    };
    const parsed = SettingsSchema.safeParse(candidate);
    if (!parsed.success) {
      if (mountedRef.current) {
        setSaveState("error");
        setSaveError(t("apply.invalid", { message: parsed.error.issues[0]?.message ?? "invalid settings" }));
      }
      return;
    }
    const seq = saveSeqRef.current + 1;
    saveSeqRef.current = seq;
    if (mountedRef.current) {
      setSaveState("saving");
      setSaveError(null);
    }
    try {
      const saved = await save.mutateAsync(parsed.data);
      if (!mountedRef.current || seq !== saveSeqRef.current) return;
      setSaveState("saved");
      setSaveError(null);
      // Never clobber edits made while the request was in flight.
      if (draftRef.current === current) {
        draftRef.current = saved;
        setDraft(saved);
        setHzText(String(saved.defaultHz));
      }
    } catch (error) {
      if (!mountedRef.current || seq !== saveSeqRef.current) return;
      setSaveState("error");
      setSaveError(error instanceof Error ? error.message : String(error));
    }
  }, [save]);

  const flushRef = useRef(flush);
  flushRef.current = flush;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
        // Leaving the screen inside the debounce window still persists the pending edit.
        void flushRef.current?.();
      }
    };
  }, []);

  const updateDraft = useCallback((updater: (current: Settings) => Settings) => {
    const current = draftRef.current;
    if (!current) return;
    const next = updater(current);
    draftRef.current = next;
    setDraft(next);
    setSaveState("saving");
    setSaveError(null);
    if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(() => {
      timerRef.current = null;
      void flushRef.current?.();
    }, 400);
  }, []);

  function setHotkey(key: "toggle" | "holdAim" | "panic", value: string) {
    updateDraft((current) => ({ ...current, hotkeys: { ...current.hotkeys, [key]: value } }));
  }

  function handleHzChange(value: string) {
    setHzText(value);
    if (!/^\d+$/.test(value.trim())) return;
    const parsed = Number(value);
    if (parsed >= 30 && parsed <= 1000) updateDraft((current) => ({ ...current, defaultHz: parsed }));
  }

  function commitHz() {
    const current = draftRef.current;
    if (!current) return;
    const raw = Number(hzText);
    const next = Number.isFinite(raw) ? Math.min(1000, Math.max(30, Math.trunc(raw))) : current.defaultHz;
    setHzText(String(next));
    if (next !== current.defaultHz) updateDraft((draft) => ({ ...draft, defaultHz: next }));
  }

  if (!draft) {
    return (
      <Card>
        <div className="flex items-center gap-2 px-4 pb-2.5 pt-3.5">
          <SlidersHorizontal className="size-3.5 text-faint" />
          <SectionLabel>{t("apply.tuningLabel")}</SectionLabel>
        </div>
        <div className="grid grid-cols-1 gap-x-6 gap-y-4 px-4 pb-4 sm:grid-cols-2">
          <Skeleton className="h-9" />
          <Skeleton className="h-9" />
          <Skeleton className="h-9" />
          <Skeleton className="h-9" />
        </div>
      </Card>
    );
  }

  const tuning = draft.aimTuning;
  const saveLabel = saveState === "saving" ? t("apply.saving") : saveState === "error" ? t("apply.saveFailed") : t("apply.saved");

  return (
    <Card>
      <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
        <div className="flex items-center gap-2">
          <SlidersHorizontal className="size-3.5 text-faint" />
          <SectionLabel>{t("apply.tuningLabel")}</SectionLabel>
        </div>
        <span
          className={cn(
            "inline-flex items-center gap-1.5 text-[10.5px]",
            saveState === "error" ? "text-danger" : saveState === "saving" ? "text-warn" : "text-faint",
          )}
          aria-live="polite"
        >
          <StatusDot tone={saveState === "error" ? "danger" : saveState === "saving" ? "warn" : "ok"} pulse={saveState === "saving"} />
          {saveLabel}
        </span>
      </div>

      <div className="px-4 pb-4">
        <div className="mb-3 flex items-center gap-2">
          <SectionLabel className="text-[9.5px]">{t("apply.aimSection")}</SectionLabel>
          <span className="h-px flex-1 bg-line" />
        </div>
        <div className="grid grid-cols-1 gap-x-6 gap-y-3.5 sm:grid-cols-2">
          <TuningSlider
            id="apply-smoothing"
            label={t("apply.smoothing")}
            value={tuning.smoothing}
            display={tuning.smoothing.toFixed(2)}
            min={0}
            max={0.9}
            step={0.01}
            onChange={(value) => updateDraft((current) => ({ ...current, aimTuning: { ...current.aimTuning, smoothing: Math.round(value * 100) / 100 } }))}
          />
          <TuningSlider
            id="apply-fov"
            label={t("apply.fov")}
            value={tuning.fovPx}
            display={`${Math.round(tuning.fovPx)} px`}
            min={20}
            max={960}
            step={5}
            onChange={(value) => updateDraft((current) => ({ ...current, aimTuning: { ...current.aimTuning, fovPx: Math.round(value) } }))}
          />
          <TuningSlider
            id="apply-max-step"
            label={t("apply.maxStep")}
            value={tuning.maxStep}
            display={`${Math.round(tuning.maxStep)} px`}
            min={1}
            max={120}
            step={1}
            onChange={(value) => updateDraft((current) => ({ ...current, aimTuning: { ...current.aimTuning, maxStep: Math.round(value) } }))}
          />
          <TuningSlider
            id="apply-predict"
            label={t("apply.predict")}
            value={tuning.predictMs}
            display={`${Math.round(tuning.predictMs)} ms`}
            min={0}
            max={120}
            step={1}
            onChange={(value) => updateDraft((current) => ({ ...current, aimTuning: { ...current.aimTuning, predictMs: Math.round(value) } }))}
          />
        </div>

        <div className="mb-3 mt-5 flex items-center gap-2">
          <SectionLabel className="text-[9.5px]">{t("apply.hotkeysSection")}</SectionLabel>
          <span className="h-px flex-1 bg-line" />
        </div>
        <div className="grid grid-cols-2 gap-2.5 lg:grid-cols-4">
          <Field label={t("apply.hotkeyToggle")} htmlFor="apply-hk-toggle">
            <Input id="apply-hk-toggle" mono maxLength={24} spellCheck={false} autoComplete="off" value={draft.hotkeys.toggle} onChange={(event) => setHotkey("toggle", event.target.value)} />
          </Field>
          <Field label={t("apply.hotkeyHold")} htmlFor="apply-hk-hold">
            <Input id="apply-hk-hold" mono maxLength={24} spellCheck={false} autoComplete="off" placeholder="mouse5" value={draft.hotkeys.holdAim} onChange={(event) => setHotkey("holdAim", event.target.value)} />
          </Field>
          <Field label={t("apply.hotkeyPanic")} htmlFor="apply-hk-panic">
            <Input id="apply-hk-panic" mono maxLength={24} spellCheck={false} autoComplete="off" value={draft.hotkeys.panic} onChange={(event) => setHotkey("panic", event.target.value)} />
          </Field>
          <Field label={t("apply.hz")} htmlFor="apply-hz">
            <Input
              id="apply-hz"
              mono
              type="number"
              inputMode="numeric"
              min={30}
              max={1000}
              step={1}
              value={hzText}
              onChange={(event) => handleHzChange(event.target.value)}
              onBlur={commitHz}
              onKeyDown={(event) => {
                if (event.key === "Enter") event.currentTarget.blur();
              }}
            />
          </Field>
        </div>

        {saveError ? (
          <p role="alert" className="mt-3 break-words rounded-lg border border-danger/25 bg-danger/[0.06] px-2.5 py-2 text-[11px] leading-snug text-[#fca5a5]">
            {saveError}
          </p>
        ) : null}
      </div>
    </Card>
  );
}
