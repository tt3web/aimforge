import { create } from "zustand";
import type { Preset } from "@/schemas";
import { clone } from "@/lib/utils";

interface EditorStore {
  presetId: string | null;
  baseline: Preset | null;
  draft: Preset | null;
  /** Force-load a preset (discards any draft). */
  load: (preset: Preset) => void;
  /** Replace the draft as the user edits. */
  update: (preset: Preset) => void;
  /** After a successful save: draft and baseline become the saved preset. */
  saved: (preset: Preset) => void;
  /** Revert the draft to the last saved baseline. */
  discard: () => void;
}

export const useEditorStore = create<EditorStore>((set) => ({
  presetId: null,
  baseline: null,
  draft: null,
  load: (preset) => set({ presetId: preset.id, baseline: clone(preset), draft: clone(preset) }),
  update: (preset) => set({ draft: preset }),
  saved: (preset) => set({ presetId: preset.id, baseline: clone(preset), draft: clone(preset) }),
  discard: () => set((state) => ({ draft: state.baseline ? clone(state.baseline) : null })),
}));

export function isEditorDirty(baseline: Preset | null, draft: Preset | null): boolean {
  if (!baseline || !draft) return false;
  return JSON.stringify(baseline) !== JSON.stringify(draft);
}
