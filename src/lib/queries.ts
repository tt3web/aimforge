import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { api, type ApplyGame } from "./ipc";
import { useEngineStore } from "@/stores/engine";
import type { AddGameRequest, Preset, Settings } from "@/schemas";

export const queryKeys = {
  bootstrap: ["bootstrap"] as const,
  applyOverview: ["apply-overview"] as const,
  catalog: ["catalog"] as const,
  presets: ["presets"] as const,
  sessions: ["sessions"] as const,
  session: (id: string) => ["session", id] as const,
  settings: ["settings"] as const,
};

export function useBootstrap() {
  return useQuery({ queryKey: queryKeys.bootstrap, queryFn: api.bootstrap, staleTime: 60_000, retry: 1 });
}

export function useApplyOverview() {
  return useQuery({ queryKey: queryKeys.applyOverview, queryFn: api.invokeOverview, staleTime: 15_000 });
}

/** Applies the engine to one game and refreshes the overview + bootstrap snapshot. */
export function useApplyGame() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (game: string | ApplyGame) => api.invokeApplyGame(game),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: queryKeys.applyOverview });
      qc.invalidateQueries({ queryKey: queryKeys.bootstrap });
    },
  });
}

export function useCatalog() {
  return useQuery({ queryKey: queryKeys.catalog, queryFn: api.catalogList, staleTime: 15_000 });
}

export function usePresets() {
  return useQuery({ queryKey: queryKeys.presets, queryFn: api.presetList, staleTime: 15_000 });
}

export function useSessions() {
  return useQuery({ queryKey: queryKeys.sessions, queryFn: api.sessionList, refetchInterval: 5_000 });
}

export function useSessionDetail(id: string | null) {
  return useQuery({
    queryKey: queryKeys.session(id ?? "none"),
    queryFn: () => api.sessionGet(id ?? ""),
    enabled: Boolean(id),
    refetchInterval: (query) => (query.state.data?.status === "running" ? 1500 : false),
  });
}

export function useSavePreset() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (preset: Preset) => api.presetSave(preset),
    onSuccess: (result) => {
      qc.invalidateQueries({ queryKey: queryKeys.presets });
      qc.invalidateQueries({ queryKey: queryKeys.catalog });
      qc.setQueryData<Preset[]>(queryKeys.presets, (old) => {
        if (!old) return old;
        const index = old.findIndex((p) => p.id === result.preset.id);
        if (index < 0) return [...old, result.preset];
        return old.map((p) => (p.id === result.preset.id ? result.preset : p));
      });
      toast.success(result.created ? "Preset created" : "Preset saved", {
        description: result.created ? result.preset.name : `${result.diff.length} field${result.diff.length === 1 ? "" : "s"} changed · build ${result.preset.build}`,
      });
    },
    onError: (error: Error) => {
      toast.error("Could not save preset", { description: error.message });
    },
  });
}

/** Creates the catalogue entry plus its draft preset (unknown health). Invalidates catalog, presets and bootstrap. */
export function useAddGame() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (request: AddGameRequest) => api.catalogAddGame(request),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: queryKeys.catalog });
      qc.invalidateQueries({ queryKey: queryKeys.presets });
      qc.invalidateQueries({ queryKey: queryKeys.bootstrap });
    },
  });
}

export function useImportPreset() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (preset: Preset) => api.presetImport(preset),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: queryKeys.catalog });
      qc.invalidateQueries({ queryKey: queryKeys.presets });
      qc.invalidateQueries({ queryKey: queryKeys.bootstrap });
    },
  });
}

export function useDuplicatePreset() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.presetDuplicate(id),
    onSuccess: (copy) => {
      qc.invalidateQueries({ queryKey: queryKeys.presets });
      qc.invalidateQueries({ queryKey: queryKeys.catalog });
      toast.success("Preset duplicated", { description: copy.name });
    },
    onError: (error: Error) => toast.error("Duplicate failed", { description: error.message }),
  });
}

export function useDeletePreset() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.presetDelete(id),
    onSuccess: (removed) => {
      qc.invalidateQueries({ queryKey: queryKeys.presets });
      qc.invalidateQueries({ queryKey: queryKeys.catalog });
      if (removed) toast.success("Preset removed");
      else toast.info("Built-in presets cannot be deleted");
    },
    onError: (error: Error) => toast.error("Delete failed", { description: error.message }),
  });
}

export function useAttachGame() {
  const qc = useQueryClient();
  const setStatus = useEngineStore((s) => s.setStatus);
  return useMutation({
    mutationFn: (gameId: string) => api.attachGame(gameId),
    onSuccess: (result) => {
      setStatus(result.status);
      qc.invalidateQueries({ queryKey: queryKeys.bootstrap });
      qc.invalidateQueries({ queryKey: queryKeys.catalog });
    },
    onError: (error: Error) => toast.error("Attach failed", { description: error.message }),
  });
}

export function useDetachGame() {
  const qc = useQueryClient();
  const setStatus = useEngineStore((s) => s.setStatus);
  return useMutation({
    mutationFn: () => api.detachGame(),
    onSuccess: (result) => {
      setStatus(result.status);
      qc.invalidateQueries({ queryKey: queryKeys.bootstrap });
    },
    onError: (error: Error) => toast.error("Detach failed", { description: error.message }),
  });
}

export function useStartRun() {
  const qc = useQueryClient();
  const setStatus = useEngineStore((s) => s.setStatus);
  return useMutation({
    mutationFn: (presetId: string) => api.engineStart(presetId),
    onSuccess: (result) => {
      setStatus(result.status);
      qc.invalidateQueries({ queryKey: queryKeys.sessions });
      if (result.ok) {
        toast.success("Engine running", { description: `${result.session?.presetName ?? "Preset"} · ${result.session?.sink ?? "sink"} · ${result.session?.id ?? ""}` });
      } else {
        toast.error("Engine could not start", { description: result.error ?? result.status.message ?? result.status.kind.replace(/_/g, " ") });
      }
    },
    onError: (error: Error) => toast.error("Engine could not start", { description: error.message }),
  });
}

export function useStopRun() {
  const qc = useQueryClient();
  const setStatus = useEngineStore((s) => s.setStatus);
  return useMutation({
    mutationFn: () => api.engineStop(),
    onSuccess: (result) => {
      setStatus(result.status);
      qc.invalidateQueries({ queryKey: queryKeys.sessions });
      if (result.session) {
        toast.success("Run stopped", { description: `${result.session.ticks.toLocaleString()} ticks · ${result.session.targetLocks} locks · avg ${result.session.avgTickMs.toFixed(2)} ms` });
      }
    },
    onError: (error: Error) => toast.error("Stop failed", { description: error.message }),
  });
}

export function useVerifyPreset() {
  return useMutation({ mutationFn: (preset: Preset) => api.presetVerify(preset) });
}

export function useSaveSettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (settings: Settings) => api.settingsSet(settings),
    onSuccess: (settings) => {
      qc.setQueryData(queryKeys.settings, settings);
      qc.invalidateQueries({ queryKey: queryKeys.bootstrap });
    },
    onError: (error: Error) => toast.error("Could not save settings", { description: error.message }),
  });
}
