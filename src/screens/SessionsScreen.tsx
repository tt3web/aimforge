import { useEffect, useMemo, useState } from "react";
import { Activity, Download, FileSearch, Play, ScrollText, Search, X } from "lucide-react";
import { toast } from "sonner";
import { ScreenHeader } from "@/components/ScreenHeader";
import { Card, SectionLabel } from "@/ui/card";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Input } from "@/ui/input";
import { Segmented, Select } from "@/ui/controls";
import { EmptyState, Skeleton, StatusDot } from "@/ui/misc";
import { useAppStore } from "@/stores/app";
import { useAttachGame, usePresets, useSessionDetail, useSessions, useStartRun } from "@/lib/queries";
import { api } from "@/lib/ipc";
import { cn, formatDuration, formatTime } from "@/lib/utils";
import { LOG_KINDS, type LogKind, type LogLevel, type SessionSummary } from "@/schemas";
import { getLanguage, relativeTimeText, t } from "@/i18n";

const STATUS_TONE: Record<SessionSummary["status"], "ok" | "cyan" | "danger" | "warn"> = {
  completed: "ok",
  running: "cyan",
  failed: "danger",
  aborted: "warn",
};

const LEVEL_TONE: Record<LogLevel, "muted" | "ok" | "warn" | "danger"> = {
  info: "muted",
  ok: "ok",
  warn: "warn",
  error: "danger",
};

const KIND_TONE: Record<LogKind, "default" | "cyan" | "ok" | "warn" | "danger" | "muted" | "outline"> = {
  signature: "default",
  chain: "cyan",
  read_error: "danger",
  dropped_frame: "warn",
  lifecycle: "ok",
  target: "muted",
  sink: "cyan",
  system: "outline",
};

const LEVELS: Array<{ value: "all" | LogLevel; labelKey: string }> = [
  { value: "all", labelKey: "sessions.levelAll" },
  { value: "ok", labelKey: "sessions.levelOk" },
  { value: "info", labelKey: "sessions.levelInfo" },
  { value: "warn", labelKey: "sessions.levelWarn" },
  { value: "error", labelKey: "sessions.levelError" },
];

const STATUS_KEY: Record<SessionSummary["status"], string> = {
  completed: "sessions.statusCompleted",
  running: "sessions.statusRunning",
  failed: "sessions.statusFailed",
  aborted: "sessions.statusAborted",
};

const KIND_KEY: Record<LogKind, string> = {
  signature: "sessions.kindSignature",
  chain: "sessions.kindChain",
  read_error: "sessions.kindReadError",
  dropped_frame: "sessions.kindDroppedFrame",
  lifecycle: "sessions.kindLifecycle",
  target: "sessions.kindTarget",
  sink: "sessions.kindSink",
  system: "sessions.kindSystem",
};

function stamp(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "--:--:--";
  return `${formatTime(iso)}.${String(d.getMilliseconds()).padStart(3, "0")}`;
}

export function SessionsScreen() {
  const sessionsQuery = useSessions();
  const sessions = useMemo(() => sessionsQuery.data ?? [], [sessionsQuery.data]);
  const presets = usePresets().data ?? [];
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const detail = useSessionDetail(selectedId);
  const navigate = useAppStore((s) => s.navigate);
  const attach = useAttachGame();
  const startRun = useStartRun();
  const [level, setLevel] = useState<"all" | LogLevel>("all");
  const [kind, setKind] = useState<"all" | LogKind>("all");
  const [query, setQuery] = useState("");

  useEffect(() => {
    if (!selectedId && sessions.length > 0) setSelectedId(sessions[0]?.id ?? null);
    if (selectedId && !sessions.some((s) => s.id === selectedId)) setSelectedId(sessions[0]?.id ?? null);
  }, [sessions, selectedId]);

  const record = detail.data ?? null;
  const logs = useMemo(() => {
    const list = record?.logs ?? [];
    const q = query.trim().toLowerCase();
    return list.filter((entry) => {
      if (level !== "all" && entry.level !== level) return false;
      if (kind !== "all" && entry.kind !== kind) return false;
      if (q && !`${entry.message} ${entry.detail ?? ""}`.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [record, level, kind, query]);

  const sandbox = presets.find((p) => p.process === "range9.exe") ?? null;
  const filtersActive = level !== "all" || kind !== "all" || query.trim() !== "";

  async function startSandbox() {
    if (!sandbox) return;
    const res = await attach.mutateAsync(sandbox.gameId);
    if (!res.ok) return;
    const run = await startRun.mutateAsync(sandbox.id);
    if (run.session) setSelectedId(run.session.id);
  }

  async function exportSession() {
    if (!selectedId) return;
    try {
      const res = await api.exportSession(selectedId);
      toast.success(t("sessions.toastExported"), { description: `${res.path} · ${(res.bytes / 1024).toFixed(1)} KiB` });
    } catch (err) {
      toast.error(t("sessions.toastExportFailed"), { description: err instanceof Error ? err.message : String(err) });
    }
  }

  return (
    <div className="flex h-full min-h-0 flex-col px-5 pb-5 pt-4">
      <ScreenHeader
        kicker={t("sessions.kicker")}
        title={t("sessions.title")}
        subtitle={t("sessions.subtitle")}
        actions={
          <>
            <Button variant="secondary" onClick={() => void exportSession()} disabled={!selectedId}>
              <Download className="size-3.5" />
              {t("sessions.exportSession")}
            </Button>
            <Button variant="default" onClick={() => void startSandbox()} loading={attach.isPending || startRun.isPending} disabled={!sandbox}>
              <Play className="size-3.5" />
              {t("sessions.newSandboxRun")}
            </Button>
          </>
        }
      />

      <div className="grid min-h-0 flex-1 grid-cols-[300px_minmax(0,1fr)] gap-3.5">
        <Card className="flex min-h-0 flex-col overflow-hidden">
          <div className="flex items-center justify-between px-4 pb-2 pt-3.5">
            <SectionLabel>{t("sessions.runs")}</SectionLabel>
            <span className="font-mono text-[10px] text-faint">{t("sessions.recorded", { count: sessions.length })}</span>
          </div>
          <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-1.5 pb-2">
            {sessionsQuery.isLoading ? (
              <div className="space-y-2 p-2">
                {Array.from({ length: 4 }, (_, i) => (
                  <Skeleton key={i} className="h-16 w-full rounded-xl" />
                ))}
              </div>
            ) : sessions.length === 0 ? (
              <div className="flex h-full items-center justify-center p-3">
                <EmptyState
                  className="border-solid bg-surface-2/30 px-4 py-6"
                  icon={<ScrollText />}
                  title={t("sessions.emptyTitle")}
                  description={t("sessions.emptyDesc")}
                  action={
                    <Button variant="default" size="sm" onClick={() => void startSandbox()} loading={attach.isPending || startRun.isPending} disabled={!sandbox}>
                      <Play className="size-3.5" />
                      {t("sessions.startSandbox")}
                    </Button>
                  }
                />
              </div>
            ) : (
              <ul className="space-y-1.5">
                {sessions.map((s) => {
                  const active = s.id === selectedId;
                  return (
                    <li key={s.id}>
                      <button
                        type="button"
                        onClick={() => setSelectedId(s.id)}
                        aria-current={active ? "true" : undefined}
                        className={cn(
                          "w-full rounded-xl border px-3 py-2.5 text-left transition-[border-color,background-color] duration-150",
                          active ? "border-accent/50 bg-accent/[0.07] shadow-[inset_2px_0_0_#7c5cff]" : "border-line bg-surface-2/30 hover:border-line-strong hover:bg-surface-2/60",
                        )}
                      >
                        <div className="flex items-center gap-2">
                          <StatusDot tone={STATUS_TONE[s.status]} pulse={s.status === "running"} />
                          <span className="truncate text-[12.5px] font-medium text-fg">{s.presetName}</span>
                          <Badge variant={STATUS_TONE[s.status] === "cyan" ? "cyan" : STATUS_TONE[s.status] === "ok" ? "ok" : STATUS_TONE[s.status] === "danger" ? "danger" : "warn"} className="ml-auto shrink-0 text-[9px]">
                            {t(STATUS_KEY[s.status])}
                          </Badge>
                        </div>
                        <div className="mt-1 flex items-center justify-between gap-2 pl-4">
                          <span className="truncate text-[10.5px] text-muted">{s.gameTitle}</span>
                          <span className="shrink-0 font-mono text-[10px] text-faint">{relativeTimeText(s.startedAt)}</span>
                        </div>
                        <div className="mt-2 flex flex-wrap items-center gap-x-2.5 gap-y-1 pl-4 font-mono text-[10px] text-faint">
                          <span>{formatDuration(s.durationMs)}</span>
                          <span>·</span>
                          <span>{t("sessions.ticks", { count: s.ticks.toLocaleString() })}</span>
                          <span>·</span>
                          <span>{t("sessions.locks", { count: s.targetLocks })}</span>
                          {s.readErrors > 0 ? (
                            <span className="text-danger">· {t("sessions.readErr", { count: s.readErrors })}</span>
                          ) : s.droppedFrames > 0 ? (
                            <span className="text-warn">· {t("sessions.dropped", { count: s.droppedFrames })}</span>
                          ) : null}
                        </div>
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
        </Card>

        <Card className="flex min-h-0 flex-col overflow-hidden">
          {!selectedId || !record ? (
            <div className="flex min-h-0 flex-1 items-center justify-center p-6">
              {detail.isLoading && selectedId ? (
                <div className="w-full max-w-[620px] space-y-3">
                  <Skeleton className="h-5 w-1/3" />
                  <Skeleton className="h-20 w-full rounded-xl" />
                  <Skeleton className="h-40 w-full rounded-xl" />
                </div>
              ) : (
                <EmptyState
                  className="w-full max-w-[560px] border-solid bg-surface-2/30"
                  icon={<FileSearch />}
                  title={t("sessions.selectRunTitle")}
                  description={t("sessions.selectRunDesc")}
                  action={
                    sessions.length === 0 ? (
                      <Button variant="default" onClick={() => void startSandbox()} loading={attach.isPending || startRun.isPending} disabled={!sandbox}>
                        <Play className="size-3.5" />
                        {t("sessions.startSandbox")}
                      </Button>
                    ) : undefined
                  }
                />
              )}
            </div>
          ) : (
            <>
              <div className="border-b border-line px-4 pb-3 pt-3.5">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                  <h2 className="text-[15px] font-semibold tracking-[-0.01em] text-fg">{record.presetName}</h2>
                  <Badge variant={STATUS_TONE[record.status] === "cyan" ? "cyan" : STATUS_TONE[record.status] === "ok" ? "ok" : STATUS_TONE[record.status] === "danger" ? "danger" : "warn"} className="gap-1">
                    {record.status === "running" ? <Activity className="size-2.5" /> : null}
                    {t(STATUS_KEY[record.status])}
                  </Badge>
                  <Badge variant="muted" className="font-mono normal-case tracking-normal">
                    {record.id}
                  </Badge>
                  <span className="ml-auto flex items-center gap-2">
                    <Button variant="ghost" size="xs" onClick={() => navigate("presets", { presetId: record.presetId })}>
                      {t("sessions.openPreset")}
                    </Button>
                    <Button variant="ghost" size="xs" onClick={() => void exportSession()}>
                      <Download className="size-3" />
                      {t("common.export")}
                    </Button>
                  </span>
                </div>
                <div className="mt-1 font-mono text-[10.5px] text-faint">
                  {record.gameTitle} · {t("sessions.metaBuild")} · {record.provider.toUpperCase()} · {t("sessions.metaSink", { sink: record.sink })} · {t("sessions.metaStarted", { when: relativeTimeText(record.startedAt) })} · {new Date(record.startedAt).toLocaleString(getLanguage(), { month: "short", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false })}
                </div>
                <div className="mt-3 grid grid-cols-4 gap-2 xl:grid-cols-8">
                  <Metric label={t("sessions.metricDuration")} value={formatDuration(record.durationMs)} />
                  <Metric label={t("sessions.metricTicks")} value={record.ticks.toLocaleString()} />
                  <Metric label={t("sessions.metricLocks")} value={String(record.targetLocks)} />
                  <Metric label={t("sessions.metricAvgTick")} value={`${record.avgTickMs.toFixed(2)} ms`} />
                  <Metric label={t("sessions.metricP95Tick")} value={`${record.p95TickMs.toFixed(2)} ms`} tone={record.p95TickMs > 4 ? "warn" : undefined} />
                  <Metric label={t("sessions.metricDropped")} value={String(record.droppedFrames)} tone={record.droppedFrames > 0 ? "warn" : undefined} />
                  <Metric label={t("sessions.metricReadErrors")} value={String(record.readErrors)} tone={record.readErrors > 0 ? "danger" : undefined} />
                  <Metric label={t("sessions.metricSignatures")} value={`${record.signaturesOk}/${record.signaturesTotal}`} tone={record.signaturesOk < record.signaturesTotal ? "danger" : "ok"} />
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2 border-b border-line px-4 py-2.5">
                <div className="relative w-[220px]">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-faint" />
                  <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("sessions.filterPlaceholder")} aria-label={t("sessions.filterAria")} className="h-7 pl-8 pr-7 text-[12px]" />
                  {query ? (
                    <button type="button" aria-label={t("sessions.clearSearch")} onClick={() => setQuery("")} className="absolute right-1.5 top-1/2 flex size-5 -translate-y-1/2 items-center justify-center rounded text-faint hover:text-fg">
                      <X className="size-3" />
                    </button>
                  ) : null}
                </div>
                <Select<"all" | LogKind>
                  aria-label={t("sessions.filterKindAria")}
                  value={kind}
                  onValueChange={setKind}
                  className="h-7 w-[150px] text-[12px]"
                  options={[{ value: "all", label: t("sessions.allKinds") }, ...LOG_KINDS.map((k) => ({ value: k, label: t(KIND_KEY[k]) }))]}
                />
                <Segmented<"all" | LogLevel> layoutGroup="session-level" size="sm" aria-label={t("sessions.filterLevelAria")} value={level} onChange={setLevel} options={LEVELS.map((l) => ({ value: l.value, label: t(l.labelKey) }))} />
                <span className="ml-auto font-mono text-[10.5px] text-faint">
                  {t("sessions.linesCount", { shown: logs.length, total: record.logs.length })}
                </span>
              </div>

              <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
                {logs.length === 0 ? (
                  <div className="flex h-full items-center justify-center p-6">
                    <EmptyState
                      className="w-full max-w-[480px] border-solid bg-surface-2/30"
                      icon={<Search />}
                      title={t("sessions.noMatchTitle")}
                      description={filtersActive ? t("sessions.noMatchDescFiltered") : t("sessions.noMatchDescEmpty")}
                      action={
                        filtersActive ? (
                          <Button
                            variant="secondary"
                            size="sm"
                            onClick={() => {
                              setLevel("all");
                              setKind("all");
                              setQuery("");
                            }}
                          >
                            {t("sessions.clearFilters")}
                          </Button>
                        ) : undefined
                      }
                    />
                  </div>
                ) : (
                  <ul className="divide-y divide-line/50">
                    {logs.map((entry) => (
                      <li key={entry.id} className="flex items-start gap-3 px-4 py-2 transition-colors hover:bg-surface-2/40">
                        <span className="mt-0.5 w-[92px] shrink-0 font-mono text-[10.5px] text-faint">{stamp(entry.ts)}</span>
                        <span className="mt-[3px] shrink-0">
                          <StatusDot tone={LEVEL_TONE[entry.level]} pulse={entry.level === "error"} />
                        </span>
                        <Badge variant={KIND_TONE[entry.kind]} className="mt-0.5 w-[92px] shrink-0 justify-center text-[9px]">
                          {t(KIND_KEY[entry.kind])}
                        </Badge>
                        <div className="min-w-0 flex-1">
                          <p className={cn("text-[12px] leading-relaxed", entry.level === "error" ? "font-medium text-[#fca5a5]" : entry.level === "warn" ? "text-[#fcd34d]" : "text-fg")}>{entry.message}</p>
                          {entry.detail ? <p className="mt-0.5 break-words font-mono text-[10.5px] leading-relaxed text-faint">{entry.detail}</p> : null}
                        </div>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </>
          )}
        </Card>
      </div>
    </div>
  );
}

function Metric({ label, value, tone }: { label: string; value: string; tone?: "ok" | "warn" | "danger" }) {
  return (
    <div className="rounded-lg border border-line bg-surface-2/40 px-2.5 py-2">
      <div className="text-[9px] font-semibold uppercase tracking-[0.12em] text-faint">{label}</div>
      <div className={cn("mt-0.5 truncate font-mono text-[12.5px] leading-none", tone === "danger" ? "text-danger" : tone === "warn" ? "text-warn" : tone === "ok" ? "text-ok" : "text-fg")}>{value}</div>
    </div>
  );
}
