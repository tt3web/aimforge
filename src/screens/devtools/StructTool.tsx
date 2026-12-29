import { useEffect, useMemo, useRef, useState } from "react";
import { Boxes, Play } from "lucide-react";
import { toast } from "sonner";
import { Card, SectionLabel } from "@/ui/card";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Select } from "@/ui/controls";
import { EmptyState } from "@/ui/misc";
import { MonoChip } from "@/components/editor-inputs";
import { api } from "@/lib/ipc";
import { t } from "@/i18n";
import type { EntityView, Preset, StructInspectResult } from "@/schemas";
import { cn } from "@/lib/utils";

function entityState(e: EntityView): { label: string; cls: string } {
  if (e.target) return { label: t("devtools.structStateTarget"), cls: "text-accent-2" };
  if (e.health <= 0) return { label: t("devtools.structStateDead"), cls: "text-faint" };
  if (!e.visible) return { label: t("devtools.structStateHidden"), cls: "text-faint" };
  if (e.enemy && e.inFov) return { label: t("devtools.structStateInFov"), cls: "text-[#fca5a5]" };
  if (e.enemy) return { label: t("devtools.structStateEnemy"), cls: "text-muted" };
  return { label: t("devtools.structStateAlly"), cls: "text-ok" };
}

export function StructTool({ presetList, defaultPresetId, onResult }: { presetList: Preset[]; defaultPresetId: string | null; onResult: (result: StructInspectResult) => void }) {
  const [presetId, setPresetId] = useState(defaultPresetId ?? presetList[0]?.id ?? "");
  const [result, setResult] = useState<StructInspectResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [selected, setSelected] = useState<number | null>(null);
  const granularity = useRef<number>(0);

  const preset = useMemo(() => presetList.find((p) => p.id === presetId) ?? null, [presetList, presetId]);
  const presetOptions = presetList.map((p) => ({ value: p.id, label: `${p.game} — ${p.name}` }));

  async function read(target: Preset | null) {
    if (!target || busy) return;
    setBusy(true);
    try {
      const res = await api.structInspect(target);
      setResult(res);
      setSelected(res.entities.find((e) => e.target)?.index ?? res.entities[0]?.index ?? null);
      onResult(res);
      if (res.ok)
        toast.success(res.entities.length === 1 ? t("devtools.structReadOne") : t("devtools.structReadMany", { count: res.entities.length }), {
          description: t("devtools.structReadDesc", { address: res.entityListHex ?? "—", ms: res.tookMs.toFixed(1) }),
        });
      else toast.error(t("devtools.structReadFailed"), { description: res.error ?? t("devtools.structReadFailedFallback") });
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setResult({ ok: false, entities: [], localTeam: null, entityListHex: null, viewMatrixHex: null, tookMs: 0, error: message, fromEngine: false });
      toast.error(t("devtools.structReadFailed"), { description: message });
    } finally {
      setBusy(false);
    }
  }

  // Auto-read the sandbox the first time the inspector opens.
  useEffect(() => {
    if (granularity.current === 0) {
      granularity.current = 1;
      const first = presetList.find((p) => p.id === (defaultPresetId ?? presetList[0]?.id));
      if (first && first.process.toLowerCase() === "range9.exe") void read(first);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    setResult(null);
    setSelected(null);
  }, [presetId]);

  const current = result?.entities.find((e) => e.index === selected) ?? null;

  return (
    <div className="flex h-full min-h-0 flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-[10.5px] font-semibold uppercase tracking-[0.12em] text-faint">{t("devtools.structPresetLabel")}</span>
        <Select aria-label={t("devtools.structPresetAria")} value={presetId} onValueChange={setPresetId} options={presetOptions} className="w-[300px]" />
        <Button variant="default" onClick={() => void read(preset)} loading={busy} disabled={!preset}>
          <Play className="size-3.5" />
          {t("devtools.structReadEntities")}
        </Button>
        {result?.ok ? (
          <>
            <Badge variant="ok">{t("devtools.structEntitiesBadge", { count: result.entities.length })}</Badge>
            <span className="hidden items-center gap-1.5 text-[10.5px] text-faint lg:inline-flex">
              {t("devtools.structEntityListLabel")} <MonoChip className="text-accent-2">{result.entityListHex}</MonoChip>
            </span>
            <span className="hidden items-center gap-1.5 text-[10.5px] text-faint xl:inline-flex">
              {t("devtools.structViewMatrixLabel")} <MonoChip>{result.viewMatrixHex}</MonoChip>
            </span>
            <span className="hidden font-mono text-[10px] text-faint xl:inline">{t("devtools.structLocalTeam", { team: result.localTeam ?? "—", ms: result.tookMs.toFixed(1) })}</span>
          </>
        ) : null}
        {preset ? (
          <span className="ml-auto hidden font-mono text-[10px] text-faint md:inline">
            {t("devtools.structStrideSummary", { stride: preset.layout.stride.toString(16).toUpperCase(), count: preset.layout.entityCount, bone: preset.aim.bone })}
          </span>
        ) : null}
      </div>

      <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_296px] gap-3.5">
        <Card className="flex min-h-0 flex-col overflow-hidden">
          <div className="grid grid-cols-[44px_minmax(150px,1.3fr)_92px_64px_76px_minmax(120px,1fr)_74px] gap-3 border-b border-line bg-surface-2/40 px-4 py-2 text-[10px] font-semibold uppercase tracking-[0.12em] text-faint">
            <span>#</span>
            <span>{t("devtools.structColAddress")}</span>
            <span>{t("devtools.structColHealth")}</span>
            <span>{t("devtools.structColTeam")}</span>
            <span>{t("devtools.structColSpotted")}</span>
            <span>{t("devtools.structColScreenOffset")}</span>
            <span className="text-right">{t("devtools.structColState")}</span>
          </div>
          <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
            {!result ? (
              <div className="flex h-full items-center justify-center p-6">
                <EmptyState
                  className="w-full max-w-[560px] border-solid bg-surface-2/30"
                  icon={<Boxes />}
                  title={t("devtools.structEmptyTitle")}
                  description={
                    preset
                      ? t("devtools.structEmptyDescPreset", { name: preset.name, provider: preset.provider.toUpperCase() })
                      : t("devtools.structEmptyDescPick")
                  }
                  action={
                    <Button variant="default" onClick={() => void read(preset)} loading={busy} disabled={!preset}>
                      <Play className="size-3.5" />
                      {t("devtools.structReadProcessEntities", { process: preset?.process ?? t("devtools.structTargetFallback") })}
                    </Button>
                  }
                />
              </div>
            ) : !result.ok ? (
              <div className="flex h-full items-center justify-center p-6">
                <EmptyState
                  className="w-full max-w-[560px] border-solid"
                  icon={<Boxes />}
                  title={t("devtools.structNothingTitle")}
                  description={result.error ?? t("devtools.structBindFailed")}
                  action={
                    <>
                      <Button variant="secondary" onClick={() => void read(preset)} loading={busy}>
                        {t("common.retry")}
                      </Button>
                    </>
                  }
                  secondary={t("devtools.structNonSandboxNote")}
                />
              </div>
            ) : (
              <ul className="divide-y divide-line/50">
                {result.entities.map((e) => {
                  const st = entityState(e);
                  const active = selected === e.index;
                  return (
                    <li key={e.index}>
                      <button
                        type="button"
                        onClick={() => setSelected(e.index)}
                        aria-pressed={active}
                        className={cn(
                          "grid w-full grid-cols-[44px_minmax(150px,1.3fr)_92px_64px_76px_minmax(120px,1fr)_74px] items-center gap-3 px-4 py-1.5 text-left font-mono text-[11.5px] transition-colors",
                          active ? "bg-accent/[0.08] shadow-[inset_2px_0_0_#7c5cff]" : "hover:bg-surface-2/50",
                        )}
                      >
                        <span className="flex items-center gap-1.5 text-fg">
                          <span className={cn("size-1.5 rounded-full", e.health <= 0 || !e.visible ? "bg-[#4a4a5a]" : e.enemy ? "bg-danger" : "bg-ok")} />
                          {e.index}
                        </span>
                        <span className="truncate text-accent-2">{e.addressHex}</span>
                        <span className="flex items-center gap-1.5">
                          <span className="h-1 w-8 overflow-hidden rounded-full bg-[#1d1d27]">
                            <span className={cn("block h-full rounded-full", e.enemy ? "bg-danger/80" : "bg-ok/80")} style={{ width: `${Math.max(0, Math.min(100, e.health))}%` }} />
                          </span>
                          <span className="text-fg">{e.health}</span>
                        </span>
                        <span className="text-muted">{e.team}</span>
                        <span className={e.spotted ? "text-fg" : "text-faint"}>{e.spotted ? t("common.yes") : t("common.no")}</span>
                        <span className="truncate text-muted">{e.screenX === null || e.screenY === null ? "—" : `${e.screenX >= 0 ? "+" : ""}${e.screenX.toFixed(0)}, ${e.screenY >= 0 ? "+" : ""}${e.screenY.toFixed(0)} px`}</span>
                        <span className={cn("text-right text-[9.5px] uppercase tracking-wider", st.cls)}>{st.label}</span>
                      </button>
                    </li>
                  );
                })}
                {result.entities.length === 0 ? <li className="px-4 py-8 text-center text-[11.5px] text-muted">{t("devtools.structAllSlotsFailed")}</li> : null}
              </ul>
            )}
          </div>
          <div className="flex items-center justify-between border-t border-line px-4 py-2 font-mono text-[10px] text-faint">
            <span>{t("devtools.structFooter")}</span>
            <span>
              {result?.ok
                ? result.entities.filter((e) => e.target).length === 1
                  ? t("devtools.structTargetSelectedOne")
                  : t("devtools.structTargetSelectedMany", { count: result.entities.filter((e) => e.target).length })
                : ""}
            </span>
          </div>
        </Card>

        <Card className="flex min-h-0 flex-col overflow-hidden">
          <div className="flex items-center justify-between px-4 pb-2 pt-3.5">
            <SectionLabel>{t("devtools.structEntityDump")}</SectionLabel>
            {current ? <Badge variant={current.target ? "cyan" : current.enemy ? "danger" : "ok"}>#{current.index}</Badge> : null}
          </div>
          {current ? (
            <div className="scroll-thin min-h-0 flex-1 space-y-3 overflow-y-auto px-4 pb-4">
              <div>
                <div className="text-[10px] font-semibold uppercase tracking-[0.12em] text-faint">{t("devtools.structAddress")}</div>
                <div className="mt-0.5 break-all font-mono text-[12px] text-accent-2">{current.addressHex}</div>
              </div>
              <div className="grid grid-cols-2 gap-x-3 gap-y-2.5">
                <DumpStat label={t("devtools.structFieldHealth")} value={`${current.health} hp`} />
                <DumpStat label={t("devtools.structFieldTeam")} value={String(current.team)} />
                <DumpStat label={t("devtools.structFieldSpotted")} value={current.spotted ? "true" : "false"} />
                <DumpStat label={t("devtools.structFieldEnemy")} value={current.enemy ? "true" : "false"} />
                <DumpStat label={t("devtools.structFieldDepth")} value={current.world ? current.world[2].toFixed(1) : "—"} />
                <DumpStat label={t("devtools.structFieldDistance")} value={current.distancePx === null ? "—" : `${current.distancePx.toFixed(0)} px`} />
              </div>
              <div>
                <div className="text-[10px] font-semibold uppercase tracking-[0.12em] text-faint">{t("devtools.structBonePointer")}</div>
                <div className="mt-0.5 break-all font-mono text-[11px] text-muted">{current.bonePointerHex}</div>
              </div>
              <div>
                <div className="text-[10px] font-semibold uppercase tracking-[0.12em] text-faint">{t("devtools.structWorldPosition")}</div>
                <div className="mt-0.5 font-mono text-[11px] text-muted">{current.world ? `x ${current.world[0].toFixed(1)} · y ${current.world[1].toFixed(1)} · z ${current.world[2].toFixed(1)}` : t("devtools.structNotProjected")}</div>
              </div>
              <div>
                <div className="mb-1 text-[10px] font-semibold uppercase tracking-[0.12em] text-faint">{t("devtools.structRawBytes")}</div>
                <pre className="scroll-thin overflow-x-auto rounded-lg border border-line bg-[#0c0c12] px-2.5 py-2 font-mono text-[10.5px] leading-relaxed tracking-tight text-muted">{current.rawHex || "—"}</pre>
              </div>
            </div>
          ) : (
            <p className="px-4 pb-4 text-[11.5px] leading-relaxed text-muted">{t("devtools.structSelectHint")}</p>
          )}
        </Card>
      </div>
    </div>
  );
}

function DumpStat({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <div className="text-[9.5px] font-semibold uppercase tracking-[0.12em] text-faint">{label}</div>
      <div className="mt-0.5 font-mono text-[12px] text-fg">{value}</div>
    </div>
  );
}
