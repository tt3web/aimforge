import { memo } from "react";
import { Crosshair } from "lucide-react";
import { Badge } from "@/ui/badge";
import { Card, SectionLabel } from "@/ui/card";
import { StatusDot } from "@/ui/misc";
import { useEngineStore } from "@/stores/engine";
import { useEntitiesStore } from "@/stores/entities";
import type { EntityRow } from "@/schemas";
import { t } from "@/i18n";

/**
 * Live entity stream card for the Apply screen. A plain mapped list: at 30 Hz
 * snapshots rows stay cheap (memoized, no per-row layout work) so the list
 * keeps up at 60 fps. Dead entities simply leave the list on the next
 * snapshot — transitions stay at 150 ms, no long removal animations.
 */
const EntityRowItem = memo(function EntityRowItem({ entity }: { entity: EntityRow }) {
  return (
    <li className="flex items-center gap-2.5 rounded-lg border border-line bg-surface-2/50 px-2.5 py-1.5 transition-all duration-150">
      <Badge variant={entity.ally ? "ok" : "warn"}>{entity.ally ? t("apply.entitiesAlly") : t("apply.entitiesEnemy")}</Badge>
      <span className="font-mono text-[11px] tabular-nums text-fg">HP {Math.round(entity.health)}</span>
      <span className="ml-auto font-mono text-[11px] tabular-nums text-muted">{entity.distance.toFixed(1)} px</span>
      <span className="font-mono text-[10px] tabular-nums text-faint" title={String(entity.id)}>#{entity.id}</span>
    </li>
  );
});

export function EntityStream() {
  const snapshot = useEntitiesStore((s) => s.snapshot);
  const running = useEngineStore((s) => s.status.running);
  if (!snapshot && !running) return null;

  const status = snapshot?.status ?? "ok";
  const statusLabel =
    status === "frozen"
      ? t("apply.entitiesFrozen", { hop: snapshot?.frozenHop ?? "?" })
      : status === "closed"
        ? t("apply.entitiesClosed")
        : t("apply.entitiesLive", { n: snapshot?.entities.length ?? 0 });
  const statusTone = status === "frozen" ? "warn" : status === "closed" ? "muted" : "ok";

  return (
    <Card>
      <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
        <div className="flex items-center gap-2">
          <Crosshair className="size-3.5 text-faint" />
          <SectionLabel>{t("apply.entitiesTitle")}</SectionLabel>
        </div>
        <span className="inline-flex items-center gap-1.5 text-[10.5px] text-muted" aria-live="polite">
          <StatusDot tone={statusTone} pulse={status === "ok"} />
          {statusLabel}
        </span>
      </div>
      {!snapshot || snapshot.entities.length === 0 ? (
        <p className="border-t border-line px-4 py-6 text-center text-[12px] text-muted">
          {status === "closed" ? t("apply.entitiesClosed") : t("apply.entitiesWaiting")}
        </p>
      ) : (
        <ul className="flex max-h-64 flex-col gap-1.5 overflow-y-auto border-t border-line px-4 py-3">
          {snapshot.entities.map((entity) => (
            <EntityRowItem key={entity.id} entity={entity} />
          ))}
        </ul>
      )}
    </Card>
  );
}