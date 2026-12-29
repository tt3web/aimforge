import { beforeEach, describe, expect, it } from "vitest";
import { parseEntitySnapshot, type EntityRow, type EntitySnapshot } from "@/schemas";
import { isStaleSnapshot, sortEntitiesByDistance, useEntitiesStore } from "@/stores/entities";
import { createMockBridge } from "@/lib/mock";
import type { ApplyOverview, ApplyResult } from "@/lib/ipc";

function entity(id: number, distance: number, team = 1, health = 100): EntityRow {
  return {
    id,
    team,
    health,
    worldPos: [0, 0, 1000],
    screenBox: { left: 900, top: 500, right: 1020, bottom: 640 },
    distance,
    ally: team === 2,
  };
}

function snapshot(seq: number, entities: EntityRow[], status: EntitySnapshot["status"] = "ok", frozenHop: string | null = null): EntitySnapshot {
  return { seq, gameId: "game-1", presetId: "preset-1", status, frozenHop, entities };
}

function wait(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

describe("parseEntitySnapshot", () => {
  it("accepts a valid snapshot payload", () => {
    const parsed = parseEntitySnapshot(snapshot(7, [entity(1, 120.5, 2, 80)]));
    expect(parsed.seq).toBe(7);
    expect(parsed.status).toBe("ok");
    expect(parsed.frozenHop).toBeNull();
    expect(parsed.entities).toHaveLength(1);
    expect(parsed.entities[0]?.screenBox).toEqual({ left: 900, top: 500, right: 1020, bottom: 640 });
    expect(parsed.entities[0]?.worldPos).toEqual([0, 0, 1000]);
  });

  it("rejects invalid payloads", () => {
    expect(() => parseEntitySnapshot({ ...snapshot(7, [entity(1, 10)]), seq: "5" })).toThrow();
    expect(() => parseEntitySnapshot({ ...snapshot(7, [entity(1, 10)]), status: "broken" })).toThrow();
    expect(() => parseEntitySnapshot({ ...snapshot(7, []), entities: [{ ...entity(1, 10), distance: "12.5" }] })).toThrow();
    expect(() => parseEntitySnapshot(null)).toThrow();
  });
});

describe("entity store", () => {
  beforeEach(() => {
    useEntitiesStore.getState().reset();
  });

  it("discards snapshots whose seq is stale or equal", () => {
    const { pushSnapshot } = useEntitiesStore.getState();
    pushSnapshot(snapshot(7, [entity(1, 50)]));
    expect(useEntitiesStore.getState().lastSeq).toBe(7);
    pushSnapshot(snapshot(6, [entity(2, 10)])); // stale — discarded
    expect(useEntitiesStore.getState().snapshot?.seq).toBe(7);
    pushSnapshot(snapshot(7, [entity(3, 10)])); // equal seq — discarded
    expect(useEntitiesStore.getState().snapshot?.seq).toBe(7);
    pushSnapshot(snapshot(8, [entity(4, 10)])); // newer — applied
    expect(useEntitiesStore.getState().snapshot?.seq).toBe(8);
    expect(isStaleSnapshot(null, 1)).toBe(false);
    expect(isStaleSnapshot(3, 3)).toBe(true);
    expect(isStaleSnapshot(3, 4)).toBe(false);
  });

  it("sorts entities by distance ascending even when the payload is unsorted", () => {
    const { pushSnapshot } = useEntitiesStore.getState();
    pushSnapshot(snapshot(1, [entity(1, 300), entity(2, 100), entity(3, 200)]));
    const distances = useEntitiesStore.getState().snapshot?.entities.map((e) => e.distance);
    expect(distances).toEqual([100, 200, 300]);
    expect(sortEntitiesByDistance([entity(1, 3), entity(2, 1)])).toEqual([entity(2, 1), entity(1, 3)]);
  });

  it("drops removed entities within a single snapshot frame", () => {
    const { pushSnapshot } = useEntitiesStore.getState();
    pushSnapshot(snapshot(1, [entity(1, 10), entity(2, 20), entity(3, 30)]));
    pushSnapshot(snapshot(2, [entity(1, 10), entity(3, 30)])); // entity 2 died
    const ids = useEntitiesStore.getState().snapshot?.entities.map((e) => e.id);
    expect(ids).toEqual([1, 3]);
    expect(ids).not.toContain(2);
  });
});

describe("mock entity stream", () => {
  it("streams ok snapshots after apply, churns entities, freezes once, and closes on engine_stop", async () => {
    const bridge = createMockBridge({ entityIntervalMs: 20, entitySwapMs: 80, entityFreezeMs: 200 });
    const received: EntitySnapshot[] = [];
    bridge.subscribe({ onEntities: (s) => received.push(s) });

    const overview = await bridge.invoke<ApplyOverview>("apply_overview", {});
    const target = overview.games[0]!;
    const applied = await bridge.invoke<ApplyResult>("apply_game", { gameId: target.gameId });
    expect(applied.running).toBe(true);

    await wait(150);
    const early = received.filter((s) => s.status === "ok");
    expect(early.length).toBeGreaterThanOrEqual(2);
    expect(early[0]!.entities).toHaveLength(8);
    for (const s of received) {
      const distances = s.entities.map((e) => e.distance);
      expect(distances).toEqual([...distances].sort((a, b) => a - b));
    }
    for (let i = 1; i < received.length; i += 1) {
      expect(received[i]!.seq).toBeGreaterThan(received[i - 1]!.seq);
    }

    await wait(700);
    const frozen = received.filter((s) => s.status === "frozen");
    expect(frozen).toHaveLength(1);
    expect(frozen[0]!.frozenHop).toBe("entity_list");
    const frozenIndex = received.indexOf(frozen[0]!);
    expect(received.slice(frozenIndex + 1).some((s) => s.status === "ok")).toBe(true);

    const lastOk = [...received].reverse().find((s) => s.status === "ok");
    expect(lastOk!.entities).toHaveLength(8);
    const firstIds = new Set(early[0]!.entities.map((e) => e.id));
    const lastIds = new Set(lastOk!.entities.map((e) => e.id));
    expect([...lastIds].some((id) => !firstIds.has(id))).toBe(true);

    await bridge.invoke("engine_stop", {});
    const last = received[received.length - 1]!;
    expect(last.status).toBe("closed");
    expect(last.entities).toHaveLength(0);
    expect(last.frozenHop).toBeNull();
  });
});