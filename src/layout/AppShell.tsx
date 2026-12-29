import { useEffect } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Sidebar, NAV_ITEMS } from "./Sidebar";
import { Topbar } from "./Topbar";
import { CommandPalette } from "./CommandPalette";
import { ApplyScreen } from "@/screens/ApplyScreen";
import { CatalogScreen } from "@/screens/CatalogScreen";
import { RadarScreen } from "@/screens/RadarScreen";
import { PresetEditorScreen } from "@/screens/PresetEditorScreen";
import { DevToolsScreen } from "@/screens/DevToolsScreen";
import { SessionsScreen } from "@/screens/SessionsScreen";
import { SettingsScreen } from "@/screens/SettingsScreen";
import { useAppStore } from "@/stores/app";
import { isDesktopRuntime } from "@/lib/ipc";
import { useEngineStore } from "@/stores/engine";
import { useBootstrap, usePresets, useStartRun, useStopRun } from "@/lib/queries";

function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
}

function useGlobalShortcuts(): void {
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  const navigate = useAppStore((s) => s.navigate);
  const wizardOpen = useAppStore((s) => s.wizardOpen);
  const running = useEngineStore((s) => s.status.running);
  const startRun = useStartRun();
  const stopRun = useStopRun();
  const presets = usePresets();
  const bootstrap = useBootstrap();

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (wizardOpen) return;
      const mod = event.ctrlKey || event.metaKey;
      if (mod && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setPaletteOpen(!useAppStore.getState().paletteOpen);
        return;
      }
      if (mod && !event.shiftKey && !event.altKey && /^[1-9]$/.test(event.key)) {
        const item = NAV_ITEMS[Number(event.key) - 1];
        if (item) {
          event.preventDefault();
          navigate(item.route);
        }
        return;
      }
      if (isTypingTarget(event.target)) return;
      // The Electron core binds these globally; the preview mirrors them locally.
      if (!isDesktopRuntime) {
        const toggle = bootstrap.data?.settings.hotkeys.toggle ?? "F6";
        const panic = bootstrap.data?.settings.hotkeys.panic ?? "F8";
        if (event.key === toggle) {
          event.preventDefault();
          if (running) stopRun.mutate();
          else {
            const sandbox = (presets.data ?? []).find((p) => p.process === "range9.exe");
            if (sandbox) startRun.mutate(sandbox.id);
          }
        } else if (event.key === panic && running) {
          event.preventDefault();
          stopRun.mutate();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [wizardOpen, setPaletteOpen, navigate, running, startRun, stopRun, presets.data, bootstrap.data]);
}

export function AppShell() {
  const route = useAppStore((s) => s.route);
  useGlobalShortcuts();

  const screen =
    route === "apply" ? (
      <ApplyScreen />
    ) : route === "catalog" ? (
      <CatalogScreen />
    ) : route === "radar" ? (
      <RadarScreen />
    ) : route === "presets" ? (
      <PresetEditorScreen />
    ) : route === "devtools" ? (
      <DevToolsScreen />
    ) : route === "sessions" ? (
      <SessionsScreen />
    ) : (
      <SettingsScreen />
    );

  return (
    <div className="relative grid h-full grid-cols-[70px_minmax(0,1fr)] grid-rows-[52px_minmax(0,1fr)] overflow-hidden bg-bg">
      <div
        aria-hidden
        className="pointer-events-none fixed inset-0 z-0 opacity-90"
        style={{
          background:
            "radial-gradient(900px 480px at 88% -8%, rgba(124,92,255,0.10), transparent 62%), radial-gradient(720px 420px at 0% 108%, rgba(34,211,238,0.05), transparent 60%)",
        }}
      />
      <Sidebar />
      <Topbar />
      <main className="relative z-10 col-start-2 row-start-2 min-h-0 min-w-0 overflow-hidden">
        <AnimatePresence mode="wait" initial={false}>
          <motion.div
            key={route}
            initial={{ opacity: 0, y: 7 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -5 }}
            transition={{ duration: 0.19, ease: [0.165, 0.84, 0.44, 1] }}
            className="h-full min-h-0"
          >
            {screen}
          </motion.div>
        </AnimatePresence>
      </main>
      <CommandPalette />
    </div>
  );
}
