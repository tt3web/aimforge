import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Boxes, Braces, CircleDot, FileJson, Radar, RefreshCw, ScanSearch, Waypoints } from "lucide-react";
import { ScreenHeader } from "@/components/ScreenHeader";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Select } from "@/ui/controls";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/ui/overlays";
import { ScannerTool } from "./devtools/ScannerTool";
import { PointerTool } from "./devtools/PointerTool";
import { SignatureTool } from "./devtools/SignatureTool";
import { StructTool } from "./devtools/StructTool";
import { ExportTool } from "./devtools/ExportTool";
import { api } from "@/lib/ipc";
import { usePresets } from "@/lib/queries";
import { useAppStore } from "@/stores/app";
import { cn } from "@/lib/utils";
import { t } from "@/i18n";
import type { StructInspectResult } from "@/schemas";

type Tab = "scanner" | "pointer" | "signature" | "struct" | "export";

const TABS: Array<{ value: Tab; labelKey: string; icon: typeof Radar; hintKey: string }> = [
  { value: "scanner", labelKey: "devtools.tabScanner", icon: ScanSearch, hintKey: "devtools.tabScannerHint" },
  { value: "pointer", labelKey: "devtools.tabPointer", icon: Waypoints, hintKey: "devtools.tabPointerHint" },
  { value: "signature", labelKey: "devtools.tabSignature", icon: CircleDot, hintKey: "devtools.tabSignatureHint" },
  { value: "struct", labelKey: "devtools.tabStruct", icon: Boxes, hintKey: "devtools.tabStructHint" },
  { value: "export", labelKey: "devtools.tabExport", icon: FileJson, hintKey: "devtools.tabExportHint" },
];

export function DevToolsScreen() {
  const [tab, setTab] = useState<Tab>("scanner");
  const processes = useQuery({ queryKey: ["processes"], queryFn: api.processList, staleTime: 5_000 });
  const presets = usePresets().data ?? [];
  const devtoolsFocus = useAppStore((s) => s.devtoolsFocus);
  const clearDevToolsFocus = useAppStore((s) => s.clearDevToolsFocus);
  // The hand-off from "Add game" / "Import preset" is consumed once, on mount:
  // that is the only way this screen is reached with an intent queued.
  const focusIntent = useRef(devtoolsFocus);
  const processTrigger = useRef<HTMLButtonElement | null>(null);
  const [processName, setProcessName] = useState(() => focusIntent.current?.processName ?? "range9.exe");
  const [attachedPresetId, setAttachedPresetId] = useState<string | null>(() => focusIntent.current?.presetId ?? null);
  const [attachFocused, setAttachFocused] = useState(() => focusIntent.current !== null);
  const [lastStruct, setLastStruct] = useState<StructInspectResult | null>(null);

  // Focus the attach picker as soon as the screen commits (no rAF: occluded windows throttle it);
  // the store flag is cleared so a later visit starts neutral.
  useEffect(() => {
    if (!focusIntent.current) return;
    clearDevToolsFocus();
    processTrigger.current?.focus({ preventScroll: true });
  }, [clearDevToolsFocus]);

  const processList = processes.data ?? [];
  const processOptions = processList.map((p) => ({
    value: p.name,
    label: p.simulated ? t("devtools.processSimulated", { name: p.name }) : t("devtools.processPid", { name: p.name, pid: p.pid }),
  }));
  if (!processOptions.some((o) => o.value === processName)) processOptions.unshift({ value: processName, label: processName });
  const selected = processList.find((p) => p.name.toLowerCase() === processName.toLowerCase());
  const sandboxPreset = presets.find((p) => p.process.toLowerCase() === "range9.exe") ?? presets[0] ?? null;
  const activePreset = useMemo(() => {
    const attached = attachedPresetId ? presets.find((p) => p.id === attachedPresetId) : null;
    const byProcess = presets.find((p) => p.process.toLowerCase() === processName.toLowerCase());
    return attached ?? byProcess ?? sandboxPreset;
  }, [attachedPresetId, presets, processName, sandboxPreset]);

  function handleProcessChange(value: string) {
    setProcessName(value);
    setAttachedPresetId(null);
    setAttachFocused(false);
  }

  return (
    <div className="flex h-full min-h-0 flex-col px-5 pb-5 pt-4">
      <ScreenHeader
        kicker={t("devtools.kicker")}
        title={t("devtools.title")}
        subtitle={t("devtools.subtitle")}
        actions={
          <>
            <div
              className="flex items-center gap-2"
              onBlur={(event) => {
                if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setAttachFocused(false);
              }}
            >
              <span className={cn("text-[10.5px] font-semibold uppercase tracking-[0.12em]", attachFocused ? "text-[#b6a4ff]" : "text-faint")}>{t("devtools.processLabel")}</span>
              <Select
                triggerRef={processTrigger}
                aria-label={t("devtools.targetProcessAria")}
                value={processName}
                onValueChange={handleProcessChange}
                options={processOptions}
                className={cn("w-[250px]", attachFocused && "border-accent/70 ring-2 ring-accent/15")}
              />
              {selected?.simulated ? <Badge variant="ok">{t("devtools.badgeSim")}</Badge> : selected ? <Badge variant="muted">pid {selected.pid}</Badge> : null}
              <Tooltip>
                <TooltipTrigger asChild>
                  <Button variant="ghost" size="icon" aria-label={t("devtools.refreshProcessesAria")} onClick={() => void processes.refetch()} loading={processes.isFetching}>
                    {processes.isFetching ? null : <RefreshCw className="size-3.5" />}
                  </Button>
                </TooltipTrigger>
                <TooltipContent>{t("devtools.refreshProcessesTooltip")}</TooltipContent>
              </Tooltip>
            </div>
          </>
        }
      />

      <div role="tablist" aria-label={t("devtools.title")} className="mb-3.5 flex flex-wrap items-center gap-1 border-b border-line">
        {TABS.map((tabDef) => {
          const active = tabDef.value === tab;
          const Icon = tabDef.icon;
          return (
            <button
              key={tabDef.value}
              type="button"
              role="tab"
              aria-selected={active}
              onClick={() => setTab(tabDef.value)}
              title={t(tabDef.hintKey)}
              className={
                active
                  ? "relative flex h-9 items-center gap-2 px-3 text-[12.5px] font-medium text-fg after:absolute after:inset-x-2 after:-bottom-px after:h-[2px] after:rounded-full after:bg-accent after:shadow-[0_0_12px_rgba(124,92,255,0.8)]"
                  : "flex h-9 items-center gap-2 px-3 text-[12.5px] text-muted transition-colors hover:text-fg"
              }
            >
              <Icon className={`size-3.5 ${active ? "text-[#b6a4ff]" : "text-faint"}`} />
              {t(tabDef.labelKey)}
            </button>
          );
        })}
        <span className="ml-auto hidden items-center gap-1.5 pb-1 font-mono text-[10px] text-faint lg:inline-flex">
          <Braces className="size-3" />
          {t("devtools.coreReadOnly")}
        </span>
      </div>

      <div className="min-h-0 flex-1 overflow-hidden">
        {tab === "scanner" ? <ScannerTool processName={processName} /> : null}
        {tab === "pointer" ? <PointerTool processName={processName} prefillTarget={lastStruct?.entityListHex ?? null} lastStruct={lastStruct} onOpenStruct={() => setTab("struct")} /> : null}
        {tab === "signature" ? <SignatureTool processName={processName} preset={activePreset} /> : null}
        {tab === "struct" ? <StructTool presetList={presets} defaultPresetId={activePreset?.id ?? null} onResult={setLastStruct} /> : null}
        {tab === "export" ? <ExportTool presets={presets} /> : null}
      </div>
    </div>
  );
}
