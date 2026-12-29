import { useMemo } from "react";
import { Play, Radar, Square, Timer } from "lucide-react";
import { ScreenHeader } from "@/components/ScreenHeader";
import { RadarScope } from "@/components/RadarScope";
import { EnginePill } from "@/components/atoms";
import { Card, SectionLabel } from "@/ui/card";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { EmptyState } from "@/ui/misc";
import { useAppStore } from "@/stores/app";
import { useEngineStore } from "@/stores/engine";
import { useAttachGame, useBootstrap, useCatalog, usePresets, useStartRun, useStopRun } from "@/lib/queries";
import { formatDuration, hex } from "@/lib/utils";
import { t } from "@/i18n";
import type { TargetView } from "@/schemas";

function stateOf(target: TargetView, locked: boolean): { label: string; cls: string } {
  if (target.health <= 0) return { label: t("radar.stateDead"), cls: "text-faint" };
  if (!target.visible) return { label: t("radar.stateHidden"), cls: "text-faint" };
  if (locked) return { label: t("radar.stateLocked"), cls: "text-accent-2" };
  if (!target.enemy) return { label: t("radar.stateAlly"), cls: "text-ok" };
  if (target.inFov) return { label: t("radar.stateInFov"), cls: "text-[#fca5a5]" };
  return { label: t("radar.stateOut"), cls: "text-muted" };
}

export function RadarScreen() {
  const telemetry = useEngineStore((s) => s.telemetry);
  const status = useEngineStore((s) => s.status);
  const presets = usePresets().data ?? [];
  const catalog = useCatalog().data ?? [];
  const activePresetId = useBootstrap().data?.settings.activePresetId ?? null;
  const attach = useAttachGame();
  const startRun = useStartRun();
  const stopRun = useStopRun();
  const navigate = useAppStore((s) => s.navigate);

  const preset =
    presets.find((p) => p.id === (telemetry.presetId ?? status.presetId)) ??
    presets.find((p) => p.id === activePresetId) ??
    null;
  const game = catalog.find((g) => g.id === (telemetry.gameId ?? status.gameId)) ?? null;
  const live = telemetry.running;
  const fovPx = preset?.aim.fovPx ?? 240;
  const targets = telemetry.targets;
  const visibleEnemies = targets.filter((t) => t.visible && t.enemy);
  const inFov = visibleEnemies.filter((t) => t.inFov);
  const locked = targets.find((t) => t.index === telemetry.targetIndex) ?? null;
  const sandbox = presets.find((p) => p.process === "range9.exe") ?? null;

  const sorted = useMemo(() => {
    const rank = (t: TargetView): number => {
      if (t.index === telemetry.targetIndex) return 0;
      if (t.health <= 0) return 5;
      if (!t.visible) return 4;
      if (t.enemy && t.inFov) return 1;
      if (t.enemy) return 2;
      return 3;
    };
    return [...targets].sort((a, b) => rank(a) - rank(b) || a.distancePx - b.distancePx);
  }, [targets, telemetry.targetIndex]);

  async function toggleSandbox() {
    if (status.running) {
      stopRun.mutate();
      return;
    }
    if (!sandbox) return;
    if (status.gameId !== sandbox.gameId) {
      const res = await attach.mutateAsync(sandbox.gameId);
      if (!res.ok) return;
    }
    startRun.mutate(sandbox.id);
  }

  return (
    <div className="flex h-full min-h-0 flex-col px-5 pb-5 pt-4">
      <ScreenHeader
        kicker={t("radar.kicker")}
        title={t("radar.title")}
        subtitle={t("radar.subtitle")}
        actions={
          <>
            <Button variant="secondary" onClick={() => navigate("presets", { presetId: preset?.id ?? null })} disabled={!preset}>
              {t("radar.openPreset")}
            </Button>
            {status.running ? (
              <Button variant="danger" onClick={() => stopRun.mutate()} loading={stopRun.isPending}>
                <Square className="size-3.5" />
                {t("radar.stopRun")}
              </Button>
            ) : (
              <Button variant={live ? "default" : "secondary"} onClick={() => void toggleSandbox()} loading={attach.isPending || startRun.isPending} disabled={!sandbox}>
                <Play className="size-3.5" />
                {t("radar.startSandbox")}
              </Button>
            )}
          </>
        }
      />

      <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_320px] gap-3.5">
        <Card className="flex min-h-0 flex-col overflow-hidden">
          <div className="flex flex-wrap items-center gap-x-3 gap-y-2 border-b border-line px-4 py-3">
            <div className="flex min-w-0 items-center gap-2">
              <Radar className="size-4 text-accent-2" />
              <span className="truncate text-[13px] font-semibold text-fg">{preset?.name ?? t("radar.noPreset")}</span>
              {game ? <Badge variant={game.simulated ? "ok" : "muted"}>{game.simulated ? t("common.simulated") : game.build}</Badge> : null}
            </div>
            <div className="ml-auto flex items-center gap-2.5">
              <span className="hidden items-center gap-1.5 font-mono text-[10.5px] text-faint md:inline-flex">
                <Timer className="size-3" />
                {live ? formatDuration(telemetry.uptimeMs) : t("common.idle")}
              </span>
              <span className="hidden font-mono text-[10.5px] text-faint md:inline">{telemetry.tickHz || preset?.output.hz || 0} Hz</span>
              <EnginePill status={status} />
            </div>
          </div>

          <div className="relative min-h-0 flex-1 p-2.5">
            {live || targets.length > 0 ? (
              <RadarScope targets={targets} fovPx={fovPx} targetIndex={telemetry.targetIndex} live={live} />
            ) : (
              <div className="flex h-full items-center justify-center p-6">
                <EmptyState
                  className="w-full max-w-[520px] border-solid bg-surface-2/30"
                  icon={<Radar />}
                  title={t("radar.emptyTitle")}
                  description={
                    status.kind === "signature_broken"
                      ? t("radar.emptyBroken", { message: status.message ?? t("radar.emptyBrokenFallback") })
                      : status.kind === "game_not_found"
                        ? t("radar.emptyWaiting", {
                            process: status.processName ?? t("radar.emptyWaitingProcess"),
                            message: status.message ?? t("radar.emptyWaitingMessage"),
                          })
                        : preset
                          ? t("radar.emptyReady", { name: preset.name, process: preset.process })
                          : t("radar.emptyDefault")
                  }
                  action={
                    <>
                      <Button variant="default" onClick={() => void toggleSandbox()} loading={attach.isPending || startRun.isPending} disabled={!sandbox}>
                        <Play className="size-3.5" />
                        {t("radar.startSandbox")}
                      </Button>
                      <Button variant="secondary" onClick={() => navigate("catalog")}>
                        {t("radar.openCatalog")}
                      </Button>
                    </>
                  }
                />
              </div>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 border-t border-line px-4 py-2.5 text-[10.5px] text-muted">
            <Legend color="#f87171" label={t("radar.legendEnemy")} dot />
            <Legend color="#34d399" label={t("radar.legendAlly")} square />
            <Legend color="#4a4a5a" label={t("radar.legendNotSpotted")} hollow />
            <Legend color="#22d3ee" label={t("radar.legendLocked")} ring />
            <Legend color="#7c5cff" label={t("radar.legendFov", { px: Math.round(fovPx) })} dashed />
            <span className="ml-auto hidden font-mono text-[10px] text-faint lg:inline">
              {t("radar.summary", { entities: targets.length, enemies: visibleEnemies.length, inFov: inFov.length })}
            </span>
          </div>
        </Card>

        <aside className="flex min-h-0 flex-col gap-3">
          <Card className="shrink-0">
            <div className="flex items-center justify-between px-4 pb-2 pt-3.5">
              <SectionLabel>{t("radar.lock")}</SectionLabel>
              {locked ? <Badge variant="cyan">{t("radar.targetBadge", { index: locked.index })}</Badge> : <Badge variant="muted">{t("common.none")}</Badge>}
            </div>
            {locked ? (
              <div className="px-4 pb-4">
                <div className="flex items-baseline gap-2">
                  <span className="font-mono text-[26px] font-semibold leading-none tracking-[-0.04em] text-fg">#{locked.index}</span>
                  <span className="text-[11.5px] text-muted">{t("radar.lockedSub", { kind: locked.enemy ? t("radar.kindEnemy") : t("radar.kindAlly"), team: locked.team })}</span>
                </div>
                <div className="mt-3 grid grid-cols-2 gap-x-3 gap-y-2.5">
                  <MiniStat label={t("radar.statDistance")} value={`${locked.distancePx.toFixed(0)} px`} />
                  <MiniStat label={t("radar.statOffset")} value={`${locked.x >= 0 ? "+" : ""}${locked.x.toFixed(0)}, ${locked.y >= 0 ? "+" : ""}${locked.y.toFixed(0)}`} />
                  <MiniStat label={t("radar.statDepth")} value={locked.depth.toFixed(1)} />
                  <MiniStat label={t("radar.statHealth")} value={`${locked.health} hp`} />
                </div>
                <div className="mt-3">
                  <div className="mb-1 flex items-center justify-between text-[10px] text-faint">
                    <span>{t("radar.correctionThisTick")}</span>
                    <span className="font-mono">
                      {telemetry.moveDx >= 0 ? "+" : ""}
                      {telemetry.moveDx.toFixed(1)}, {telemetry.moveDy >= 0 ? "+" : ""}
                      {telemetry.moveDy.toFixed(1)} px
                    </span>
                  </div>
                  <div className="h-1.5 overflow-hidden rounded-full bg-[#1d1d27]">
                    <div className="h-full rounded-full bg-gradient-to-r from-accent-2 to-accent" style={{ width: `${Math.min(100, (Math.hypot(telemetry.moveDx, telemetry.moveDy) / (preset?.aim.maxStep ?? 28)) * 100)}%` }} />
                  </div>
                </div>
              </div>
            ) : (
              <p className="px-4 pb-4 text-[11.5px] leading-relaxed text-muted">
                {live ? t("radar.lockLiveEmpty") : t("radar.lockIdleEmpty")}
              </p>
            )}
          </Card>

          <Card className="flex min-h-0 flex-1 flex-col overflow-hidden">
            <div className="flex items-center justify-between px-4 pb-2 pt-3.5">
              <SectionLabel>{t("radar.entities")}</SectionLabel>
              <span className="font-mono text-[10px] text-faint">{t("radar.readCount", { count: targets.length })}</span>
            </div>
            <div className="grid grid-cols-[18px_28px_52px_minmax(24px,1fr)_48px] items-center gap-2 border-y border-line bg-surface-2/40 px-4 py-1.5 text-[9px] font-semibold uppercase tracking-[0.12em] text-faint">
              <span />
              <span>{t("radar.colId")}</span>
              <span>{t("radar.colDist")}</span>
              <span>{t("radar.colHp")}</span>
              <span className="text-right">{t("radar.colState")}</span>
            </div>
            <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-2 pb-2">
              {sorted.length === 0 ? (
                <p className="px-2 py-3 text-[11px] leading-relaxed text-muted">
                  {live ? t("radar.entitiesLiveEmpty") : t("radar.entitiesIdleEmpty")}
                </p>
              ) : (
                <ul className="space-y-0.5">
                  {sorted.map((t) => {
                    const isLocked = t.index === telemetry.targetIndex;
                    const st = stateOf(t, isLocked);
                    const color = t.health <= 0 || !t.visible ? "bg-[#4a4a5a]" : t.enemy ? "bg-danger" : "bg-ok";
                    return (
                      <li key={t.index} className={`grid grid-cols-[18px_28px_52px_minmax(24px,1fr)_48px] items-center gap-2 rounded-lg px-2 py-1.5 ${isLocked ? "bg-accent-2/[0.07] ring-1 ring-inset ring-accent-2/25" : "hover:bg-surface-2/60"}`}>
                        <span className={`size-1.5 shrink-0 rounded-full ${color}`} />
                        <span className="truncate font-mono text-[11px] text-fg">#{t.index}</span>
                        <span className="truncate font-mono text-[10.5px] text-muted">{t.distancePx.toFixed(0)} px</span>
                        <span className="h-1 overflow-hidden rounded-full bg-[#1d1d27]">
                          <span className={`block h-full rounded-full ${t.enemy ? "bg-danger/80" : "bg-ok/80"}`} style={{ width: `${Math.max(0, Math.min(100, t.health))}%` }} />
                        </span>
                        <span className={`truncate text-right font-mono text-[9.5px] uppercase tracking-wider ${st.cls}`}>{st.label}</span>
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
            <div className="flex items-center justify-between border-t border-line px-4 pb-3 pt-2 font-mono text-[10px] text-faint">
              <span title={t("radar.entityListAddress")}>{hex(0, 8).replace("0x", "base ")}</span>
              <span>{t("radar.packets", { count: telemetry.sentPackets.toLocaleString() })}</span>
            </div>
          </Card>
        </aside>
      </div>
    </div>
  );
}

function MiniStat({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <div className="text-[9.5px] font-semibold uppercase tracking-[0.12em] text-faint">{label}</div>
      <div className="mt-0.5 font-mono text-[12.5px] text-fg">{value}</div>
    </div>
  );
}

function Legend({ color, label, dot, square, hollow, ring, dashed }: { color: string; label: string; dot?: boolean; square?: boolean; hollow?: boolean; ring?: boolean; dashed?: boolean }) {
  const style: React.CSSProperties = dashed ? { borderTop: `1.5px dashed ${color}`, width: 14, height: 0 } : ring ? { border: `1.5px dashed ${color}`, width: 9, height: 9, borderRadius: 999 } : square ? { background: color, width: 7, height: 7, borderRadius: 1.5 } : hollow ? { border: `1.5px solid ${color}`, width: 7, height: 7, borderRadius: 999 } : { background: color, width: 7, height: 7, borderRadius: 999 };
  void dot;
  return (
    <span className="inline-flex items-center gap-1.5">
      <span className="inline-block shrink-0" style={style} />
      {label}
    </span>
  );
}
