import { useMemo, useState } from "react";
import { Copy, Dna, Pencil, Play, Plus, RefreshCw, Search, SearchX, ShieldCheck, Square, X } from "lucide-react";
import { toast } from "sonner";
import { ScreenHeader } from "@/components/ScreenHeader";
import { SignalPanel } from "@/components/SignalPanel";
import { GameCover } from "@/components/GameCover";
import { AddGameDialog } from "@/components/AddGameDialog";
import { HealthDot, ModeBadge, VerifiedStamp, HEALTH_META } from "@/components/atoms";
import { Button } from "@/ui/button";
import { Input } from "@/ui/input";
import { Badge } from "@/ui/badge";
import { Segmented, Select } from "@/ui/controls";
import { EmptyState, Kbd, Skeleton } from "@/ui/misc";
import { useAppStore } from "@/stores/app";
import { useEngineStore } from "@/stores/engine";
import { useAttachGame, useBootstrap, useCatalog, useDuplicatePreset, usePresets, useStartRun, useStopRun } from "@/lib/queries";
import { useNow } from "@/lib/hooks";
import { cn, matchesQuery } from "@/lib/utils";
import { t } from "@/i18n";
import type { CatalogEntry, Preset } from "@/schemas";

type Filter = "all" | "mem" | "cv" | "hybrid";
type Sort = "recent" | "name" | "health";

const HEALTH_RANK: Record<CatalogEntry["signatureHealth"], number> = { broken: 0, degraded: 1, unknown: 2, ok: 3 };

const HEALTH_KEY: Record<CatalogEntry["signatureHealth"], string> = {
  ok: "catalog.healthOk",
  degraded: "catalog.healthDegraded",
  broken: "catalog.healthBroken",
  unknown: "catalog.healthUnknown",
};

function SkeletonCard() {
  return (
    <div className="overflow-hidden rounded-2xl border border-line bg-surface">
      <Skeleton className="aspect-video rounded-none" />
      <div className="space-y-2 p-3">
        <div className="flex items-center justify-between gap-3">
          <Skeleton className="h-3.5 w-1/2" />
          <Skeleton className="h-4 w-14" />
        </div>
        <Skeleton className="h-2.5 w-3/4" />
        <div className="flex items-center justify-between gap-3 pt-1">
          <Skeleton className="h-2.5 w-28" />
          <Skeleton className="h-2.5 w-14" />
        </div>
      </div>
    </div>
  );
}

export function CatalogScreen() {
  const catalogQuery = useCatalog();
  const catalog = catalogQuery.data ?? [];
  const presets = usePresets().data ?? [];
  const bootstrap = useBootstrap().data;
  const q = useAppStore((s) => s.catalogQuery);
  const setQ = useAppStore((s) => s.setCatalogQuery);
  const filter = useAppStore((s) => s.catalogFilter);
  const setFilter = useAppStore((s) => s.setCatalogFilter);
  const sort = useAppStore((s) => s.catalogSort);
  const setSort = useAppStore((s) => s.setCatalogSort);
  const navigate = useAppStore((s) => s.navigate);
  const openWizard = useAppStore((s) => s.openWizard);
  const status = useEngineStore((s) => s.status);
  const telemetry = useEngineStore((s) => s.telemetry);
  const attach = useAttachGame();
  const startRun = useStartRun();
  const stopRun = useStopRun();
  const duplicate = useDuplicatePreset();
  const now = useNow(30_000);
  const [busyGame, setBusyGame] = useState<string | null>(null);
  const [addOpen, setAddOpen] = useState(false);

  const activeGameId = status.gameId ?? bootstrap?.settings.activeGameId ?? null;
  const sandboxPreset = useMemo(() => presets.find((p) => p.process === "range9.exe") ?? null, [presets]);
  const sandboxGame = useMemo(() => catalog.find((g) => g.simulated) ?? null, [catalog]);

  const counts = useMemo(
    () => ({
      all: catalog.length,
      mem: catalog.filter((g) => g.mode === "mem").length,
      cv: catalog.filter((g) => g.mode === "cv").length,
      hybrid: catalog.filter((g) => g.mode === "hybrid").length,
    }),
    [catalog],
  );

  const filtered = useMemo(() => {
    const list = catalog.filter((g) => {
      if (filter !== "all" && g.mode !== filter) return false;
      return matchesQuery(q, g.title, g.subtitle, g.studio, g.process, g.anticheat, g.build, ...g.tags);
    });
    const sorted = [...list];
    if (sort === "name") sorted.sort((a, b) => a.title.localeCompare(b.title));
    else if (sort === "health") sorted.sort((a, b) => HEALTH_RANK[a.signatureHealth] - HEALTH_RANK[b.signatureHealth] || a.title.localeCompare(b.title));
    else sorted.sort((a, b) => (Date.parse(b.lastVerifiedAt ?? "") || 0) - (Date.parse(a.lastVerifiedAt ?? "") || 0));
    return sorted;
  }, [catalog, filter, q, sort]);

  const defaultPreset = (gameId: string): Preset | undefined => presets.find((p) => p.gameId === gameId);

  async function handleLoad(game: CatalogEntry) {
    if (busyGame) return;
    setBusyGame(game.id);
    try {
      const res = await attach.mutateAsync(game.id);
      if (!res.ok) {
        toast.error(t("catalog.toastLoadError", { title: game.title }), { description: res.status.message ?? t("catalog.toastProcessUnavailable") });
        return;
      }
      const preset = presets.find((p) => p.id === res.status.presetId) ?? defaultPreset(game.id);
      if (preset) {
        const run = await startRun.mutateAsync(preset.id);
        if (!run.ok) return;
      }
    } catch (error) {
      toast.error(t("catalog.toastLoadFailed"), { description: error instanceof Error ? error.message : String(error) });
    } finally {
      setBusyGame(null);
    }
  }

  function handleEdit(game: CatalogEntry) {
    const preset = defaultPreset(game.id);
    if (!preset) {
      toast.info(t("catalog.toastNoPresetTitle"), { description: t("catalog.toastNoPresetDesc") });
      openWizard(true);
      return;
    }
    navigate("presets", { presetId: preset.id });
  }

  function handleDuplicate(game: CatalogEntry) {
    const preset = defaultPreset(game.id);
    if (!preset) {
      toast.info(t("catalog.toastNothingToDuplicate"), { description: t("catalog.toastNoPresetForTitle") });
      return;
    }
    duplicate.mutate(preset.id);
  }

  async function handleSandboxToggle() {
    if (status.running) {
      stopRun.mutate();
      return;
    }
    if (!sandboxPreset) return;
    if (status.gameId !== sandboxPreset.gameId) {
      const res = await attach.mutateAsync(sandboxPreset.gameId);
      if (!res.ok) return;
    }
    startRun.mutate(sandboxPreset.id);
  }

  const clearFilters = () => {
    setQ("");
    setFilter("all");
  };

  const isLoading = catalogQuery.isLoading || !bootstrap;

  return (
    <div className="flex h-full min-h-0 gap-4 px-5 pb-5 pt-4">
      <section className="flex min-h-0 min-w-0 flex-1 flex-col">
        <ScreenHeader
          kicker={t("catalog.kicker")}
          title={t("catalog.title")}
          subtitle={
            <>
              {t("catalog.subtitle")}{" "}
              <span className="text-faint">
                {t("catalog.stats", {
                  titles: counts.all,
                  presets: presets.length,
                  healthy: catalog.filter((g) => g.signatureHealth === "ok").length,
                })}
              </span>
            </>
          }
          actions={
            <>
              <Button variant="default" size="default" onClick={() => setAddOpen(true)}>
                <Plus className="size-3.5" />
                {t("catalog.addGame")}
              </Button>
              <Button variant="secondary" size="default" onClick={() => navigate("devtools")}>
                <Dna className="size-3.5" />
                {t("catalog.devTools")}
              </Button>
              {status.running ? (
                <Button variant="danger" size="default" onClick={() => stopRun.mutate()} loading={stopRun.isPending}>
                  <Square className="size-3.5" />
                  {t("catalog.stopRun")}
                </Button>
              ) : (
                <Button variant="default" size="default" onClick={() => void handleSandboxToggle()} loading={attach.isPending || startRun.isPending} disabled={!sandboxGame}>
                  <Play className="size-3.5" />
                  {t("catalog.startSandbox")}
                </Button>
              )}
            </>
          }
        />

        <div className="mb-3.5 flex flex-wrap items-center gap-2">
          <div className="relative w-[260px]">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-faint" />
            <Input
              value={q}
              onChange={(e) => setQ(e.target.value)}
              placeholder={t("catalog.searchPlaceholder")}
              className="h-8 pl-8 pr-8"
              aria-label={t("catalog.searchAria")}
            />
            {q ? (
              <button type="button" aria-label={t("catalog.clearSearch")} onClick={() => setQ("")} className="absolute right-2 top-1/2 flex size-5 -translate-y-1/2 items-center justify-center rounded text-faint hover:bg-surface hover:text-fg">
                <X className="size-3.5" />
              </button>
            ) : null}
          </div>
          <Segmented<Filter>
            layoutGroup="catalog-filter"
            aria-label={t("catalog.filterAria")}
            value={filter}
            onChange={setFilter}
            options={[
              { value: "all", label: t("catalog.filterAll", { count: counts.all }) },
              { value: "mem", label: t("catalog.filterMem", { count: counts.mem }) },
              { value: "hybrid", label: t("catalog.filterHybrid", { count: counts.hybrid }) },
              { value: "cv", label: t("catalog.filterCv", { count: counts.cv }) },
            ]}
          />
          <div className="ml-auto flex items-center gap-2">
            <span className="hidden text-[11px] text-faint lg:inline">
              {t("catalog.showing", { shown: filtered.length, total: catalog.length })}
            </span>
            <Select<Sort>
              aria-label={t("catalog.sortAria")}
              value={sort}
              onValueChange={setSort}
              className="h-8 w-[138px]"
              options={[
                { value: "recent", label: t("catalog.sortRecent") },
                { value: "name", label: t("catalog.sortName") },
                { value: "health", label: t("catalog.sortHealth") },
              ]}
            />
            <Button variant="ghost" size="icon" aria-label={t("catalog.reload")} onClick={() => void catalogQuery.refetch()} loading={catalogQuery.isFetching && !catalogQuery.isLoading}>
              <RefreshCw className="size-3.5" />
            </Button>
          </div>
        </div>

        <div className="scroll-thin -mx-1.5 min-h-0 flex-1 overflow-y-auto px-1.5 pb-4">
          {isLoading ? (
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
              {Array.from({ length: 8 }, (_, i) => (
                <SkeletonCard key={i} />
              ))}
            </div>
          ) : catalog.length === 0 ? (
            <EmptyState
              className="mt-8"
              icon={<ShieldCheck />}
              title={t("catalog.emptyTitle")}
              description={t("catalog.emptyDesc")}
              action={
                <>
                  <Button variant="default" onClick={() => openWizard(true)}>
                    <Plus className="size-3.5" />
                    {t("catalog.runWizard")}
                  </Button>
                  <Button variant="secondary" onClick={() => navigate("settings")}>
                    {t("catalog.openSettings")}
                  </Button>
                </>
              }
            />
          ) : filtered.length === 0 ? (
            <EmptyState
              className="mt-8"
              icon={<SearchX />}
              title={q ? t("catalog.noMatchTitle", { query: q }) : t("catalog.noFilterTitle", { filter: filter.toUpperCase() })}
              description={t("catalog.noMatchDesc")}
              action={
                <Button variant="secondary" onClick={clearFilters}>
                  {t("catalog.clearFilters")}
                </Button>
              }
              secondary={
                <span>
                  {t("catalog.tipPrefix")}<Kbd>Ctrl</Kbd> <Kbd>K</Kbd>{t("catalog.tipSuffix")}
                </span>
              }
            />
          ) : (
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
              {filtered.map((game) => {
                const active = activeGameId === game.id;
                const live = status.running && telemetry.gameId === game.id;
                const busy = busyGame === game.id;
                const state = HEALTH_META[game.signatureHealth];
                return (
                  <article
                    key={game.id}
                    role="button"
                    tabIndex={0}
                    aria-label={t("catalog.loadTitleAria", { title: game.title })}
                    onClick={() => void handleLoad(game)}
                    onKeyDown={(e) => {
                      if (e.target !== e.currentTarget) return;
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        void handleLoad(game);
                      } else if (e.key.toLowerCase() === "e") {
                        handleEdit(game);
                      } else if (e.key.toLowerCase() === "d") {
                        handleDuplicate(game);
                      }
                    }}
                    className={cn(
                      "group/card relative flex h-full cursor-pointer flex-col overflow-hidden rounded-2xl border bg-surface text-left outline-none transition-[border-color,background-color,box-shadow,transform] duration-200",
                      "hover:-translate-y-0.5 hover:border-line-strong hover:bg-[#14141b] hover:shadow-[0_18px_40px_-22px_rgba(0,0,0,0.95)]",
                      "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent",
                      active ? "border-accent/60 shadow-[0_0_0_1px_rgba(124,92,255,0.35),0_18px_40px_-24px_rgba(124,92,255,0.6)]" : "border-line",
                    )}
                  >
                    <div className="relative aspect-[16/9] w-full overflow-hidden bg-black">
                      <GameCover cover={game.cover} className="size-full transition-transform duration-500 ease-out group-hover/card:scale-[1.035]" />
                      <div className="pointer-events-none absolute inset-0 bg-gradient-to-b from-black/35 via-transparent to-black/45" />
                      <div className="absolute left-2 top-2 flex items-center gap-1.5">
                        <span className="glass inline-flex h-5 items-center rounded-md border border-white/10 px-1.5">
                          <ModeBadge mode={game.mode} className="border-0 bg-transparent px-0 py-0 text-[9px] text-white/95" />
                        </span>
                        {game.simulated ? (
                          <span className="glass inline-flex h-5 items-center gap-1 rounded-md border border-ok/25 px-1.5 text-[9px] font-semibold uppercase tracking-[0.1em] text-ok">
                            <span className="size-1 animate-pulse-dot rounded-full bg-ok" />
                            {t("catalog.badgeSim")}
                          </span>
                        ) : null}
                      </div>
                      <div className="absolute right-2 top-2">
                        <span className={cn("glass inline-flex h-5 items-center gap-1.5 rounded-md border border-white/10 px-1.5 text-[9px] font-semibold uppercase tracking-[0.1em]", state.color)}>
                          <HealthDot health={game.signatureHealth} pulse={live} />
                          {t(HEALTH_KEY[game.signatureHealth])}
                        </span>
                      </div>
                      <div className="absolute bottom-2 left-2 right-2 flex items-end justify-between gap-2">
                        <span className="glass inline-flex h-5 max-w-[70%] items-center truncate rounded-md border border-white/10 px-1.5 text-[9.5px] font-medium uppercase tracking-[0.08em] text-white/80">
                          {game.anticheat}
                        </span>
                        {live ? (
                          <span className="inline-flex h-5 items-center gap-1 rounded-md border border-ok/35 bg-ok/15 px-1.5 text-[9px] font-semibold uppercase tracking-[0.1em] text-[#8ff0cd] backdrop-blur">
                            <span className="size-1 animate-pulse-dot rounded-full bg-ok" />
                            {t("catalog.liveBadge", { hz: telemetry.tickHz || game.presetCount })}
                          </span>
                        ) : null}
                      </div>
                      <div className="absolute inset-x-0 bottom-0 flex translate-y-2 items-center gap-1.5 bg-gradient-to-t from-black/92 via-black/60 to-transparent p-2 pt-8 opacity-0 transition-[opacity,transform] duration-200 group-hover/card:translate-y-0 group-hover/card:opacity-100 group-focus-within/card:translate-y-0 group-focus-within/card:opacity-100">
                        <Button
                          variant="default"
                          size="sm"
                          className="flex-1"
                          loading={busy}
                          onClick={(e) => {
                            e.stopPropagation();
                            void handleLoad(game);
                          }}
                        >
                          {!busy ? <Play className="size-3.5" /> : null}
                          {t("catalog.load")}
                        </Button>
                        <Button
                          variant="secondary"
                          size="sm"
                          className="border-white/15 bg-white/10 text-white hover:bg-white/15"
                          onClick={(e) => {
                            e.stopPropagation();
                            handleEdit(game);
                          }}
                        >
                          <Pencil className="size-3.5" />
                          {t("common.edit")}
                        </Button>
                        <Button
                          variant="secondary"
                          size="icon-sm"
                          aria-label={t("catalog.duplicateAria", { title: game.title })}
                          title={t("catalog.duplicateTitle")}
                          className="border-white/15 bg-white/10 text-white hover:bg-white/15"
                          onClick={(e) => {
                            e.stopPropagation();
                            handleDuplicate(game);
                          }}
                        >
                          <Copy className="size-3.5" />
                        </Button>
                      </div>
                    </div>

                    <div className="flex flex-1 flex-col gap-2 p-3">
                      <div className="flex items-start justify-between gap-2">
                        <div className="min-w-0">
                          <h3 className="flex items-center gap-1.5 truncate text-[13.5px] font-semibold leading-tight tracking-[-0.01em] text-fg">
                            {active ? <span className="size-1.5 shrink-0 rounded-full bg-accent shadow-[0_0_0_3px_rgba(124,92,255,0.2)]" /> : null}
                            <span className="truncate">{game.title}</span>
                          </h3>
                          <p className="mt-1 truncate text-[11.5px] text-muted">{game.subtitle}</p>
                        </div>
                        <Badge variant="muted" className="shrink-0 font-mono text-[9.5px] tracking-normal normal-case">
                          {game.presetCount} {game.presetCount === 1 ? t("catalog.presetOne") : t("catalog.presetMany")}
                        </Badge>
                      </div>

                      <div className="flex items-center justify-between gap-2">
                        <VerifiedStamp iso={game.lastVerifiedAt} health={game.signatureHealth} now={now} />
                        <span className="shrink-0 font-mono text-[10px] text-faint">b {game.build}</span>
                      </div>

                      {game.signatureNote && game.signatureHealth !== "ok" ? (
                        <p
                          className={cn(
                            "line-clamp-2 rounded-lg border px-2 py-1.5 text-[10.5px] leading-snug",
                            game.signatureHealth === "broken" ? "border-danger/20 bg-danger/[0.06] text-[#fca5a5]" : "border-warn/20 bg-warn/[0.06] text-[#fcd34d]",
                          )}
                          title={game.signatureNote}
                        >
                          {game.signatureNote}
                        </p>
                      ) : (
                        <p className="truncate text-[10.5px] leading-snug text-faint" title={game.process}>
                          {game.tags.join(" · ")}
                        </p>
                      )}
                    </div>
                  </article>
                );
              })}
            </div>
          )}
        </div>
      </section>

      <aside className="hidden w-[292px] shrink-0 overflow-y-auto overflow-x-hidden pb-2 pl-0.5 pr-1 pt-0.5 xl:block scroll-thin" aria-label={t("catalog.telemetryAria")}>
        {isLoading ? (
          <div className="space-y-3">
            <Skeleton className="h-[268px] rounded-2xl" />
            <Skeleton className="h-[190px] rounded-2xl" />
            <Skeleton className="h-[150px] rounded-2xl" />
          </div>
        ) : (
          <SignalPanel />
        )}
      </aside>

      <AddGameDialog open={addOpen} onOpenChange={setAddOpen} />
    </div>
  );
}
