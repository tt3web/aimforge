import { create } from "zustand";
import type { EntityRow, EntitySnapshot } from "@/schemas";

/**
 * Live entity stream state. Snapshots arrive out of order from the worker;
 * a snapshot whose seq is not greater than the last applied one is stale and
 * must be discarded. Entities are re-sorted by distance ascending (closest
 * first) defensively, even though the backend already sends them sorted.
 */

/** Pure: a snapshot is stale when its seq is <= the last applied seq. */
export function isStaleSnapshot(lastAppliedSeq: number | null, seq: number): boolean {
  return lastAppliedSeq !== null && seq <= lastAppliedSeq;
}

/** Pure: defensive re-sort by distance ascending (smaller = closer to crosshair). */
export function sortEntitiesByDistance(entities: readonly EntityRow[]): EntityRow[] {
  return [...entities].sort((a, b) => a.distance - b.distance);
}

interface EntitiesStore {
  snapshot: EntitySnapshot | null;
  lastSeq: number | null;
  pushSnapshot: (snapshot: EntitySnapshot) => void;
  reset: () => void;
}

export const useEntitiesStore = create<EntitiesStore>((set, get) => ({
  snapshot: null,
  lastSeq: null,
  pushSnapshot: (snapshot) => {
    if (isStaleSnapshot(get().lastSeq, snapshot.seq)) return;
    set({
      snapshot: { ...snapshot, entities: sortEntitiesByDistance(snapshot.entities) },
      lastSeq: snapshot.seq,
    });
  },
  reset: () => set({ snapshot: null, lastSeq: null }),
}));