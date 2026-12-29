import { create } from "zustand";
import {
  EMPTY_TELEMETRY,
  type EngineStatus,
  type EngineTelemetry,
  type LogLineEvent,
} from "@/schemas";

export const IDLE_STATUS: EngineStatus = {
  kind: "idle",
  message: null,
  gameId: null,
  presetId: null,
  processName: null,
  processFound: false,
  simulated: false,
  pid: null,
  sessionId: null,
  running: false,
  signaturesOk: 0,
  signaturesTotal: 0,
  since: new Date(0).toISOString(),
};

interface EngineStore {
  status: EngineStatus;
  telemetry: EngineTelemetry;
  logs: LogLineEvent[];
  setStatus: (status: EngineStatus) => void;
  setTelemetry: (telemetry: EngineTelemetry) => void;
  pushLog: (log: LogLineEvent) => void;
  clearLogs: () => void;
}

export const useEngineStore = create<EngineStore>((set) => ({
  status: IDLE_STATUS,
  telemetry: EMPTY_TELEMETRY,
  logs: [],
  setStatus: (status) => set({ status }),
  setTelemetry: (telemetry) => set({ telemetry }),
  pushLog: (log) => set((s) => ({ logs: [...s.logs.slice(-199), log] })),
  clearLogs: () => set({ logs: [] }),
}));
