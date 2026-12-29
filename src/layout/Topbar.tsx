import { ChevronDown, Command, Maximize2, Minus, Search, X, Zap } from "lucide-react";
import { toast } from "sonner";
import { GameCover } from "@/components/GameCover";
import { EnginePill, HotkeyHint, ModeBadge } from "@/components/atoms";
import { Kbd } from "@/ui/misc";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/ui/overlays";
import { useAppStore } from "@/stores/app";
import { useEngineStore } from "@/stores/engine";
import { useBootstrap, useCatalog } from "@/lib/queries";
import { runWindowAction } from "@/lib/bridge";
import { cn } from "@/lib/utils";
import { t } from "@/i18n";

async function windowAction(action: "minimize" | "toggleMaximize" | "close"): Promise<void> {
  try {
    if (!runWindowAction(action)) {
      toast.info(t("shell.topbar.windowControlsDesktop"), { description: t("shell.topbar.browserPreview") });
    }
  } catch (error) {
    toast.error(t("shell.topbar.windowActionFailed"), { description: error instanceof Error ? error.message : String(error) });
  }
}

function LatencyBadge() {
  const running = useEngineStore((s) => s.telemetry.running);
  const tickMs = useEngineStore((s) => s.telemetry.tickMs);
  const p95 = useEngineStore((s) => s.telemetry.p95TickMs);
  const tickHz = useEngineStore((s) => s.telemetry.tickHz);
  const tone = !running ? "text-faint" : tickMs > 4 ? "text-danger" : tickMs > 1.5 ? "text-warn" : "text-ok";
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <div className="inline-flex h-7 items-center gap-1.5 rounded-lg border border-line bg-surface px-2 font-mono text-[11px] tracking-tight">
          <Zap className={cn("size-3", tone)} />
          <span className={cn("font-num", tone)}>{running ? `${tickMs.toFixed(2)} ms` : "— ms"}</span>
        </div>
      </TooltipTrigger>
      <TooltipContent side="bottom">
        <p className="font-medium">{t("shell.topbar.tickLatency")}</p>
        {running ? (
          <p className="mt-0.5 font-mono text-[10.5px] text-muted">
            {t("shell.topbar.tickStats", { avg: tickMs.toFixed(2), p95: p95.toFixed(2), hz: tickHz })}
          </p>
        ) : (
          <p className="mt-0.5 text-muted">{t("shell.topbar.noRun")}</p>
        )}
      </TooltipContent>
    </Tooltip>
  );
}

export function Topbar() {
  const navigate = useAppStore((s) => s.navigate);
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  const status = useEngineStore((s) => s.status);
  const bootstrap = useBootstrap();
  const catalog = useCatalog();
  const settings = bootstrap.data?.settings;
  const activeGameId = status.gameId ?? settings?.activeGameId ?? null;
  const activeGame = catalog.data?.find((g) => g.id === activeGameId) ?? null;

  return (
    <header
      className="drag-region relative z-20 col-start-2 row-start-1 flex h-[52px] min-w-0 items-center gap-3 border-b border-line bg-[#0b0b10]/85 px-4 backdrop-blur-xl"
    >
      <button
        type="button"
        onClick={() => setPaletteOpen(true)}
        className="no-drag group flex h-8 w-[210px] items-center gap-2 rounded-lg border border-line bg-surface px-2.5 text-left text-[12px] text-muted transition-colors duration-150 hover:border-line-strong hover:bg-surface-2 hover:text-fg"
      >
        <Search className="size-3.5 text-faint transition-colors group-hover:text-muted" />
        <span className="flex-1 truncate">{t("shell.topbar.jump")}</span>
        <span className="flex items-center gap-0.5">
          <Kbd className="border-line-strong bg-surface-2">Ctrl</Kbd>
          <Kbd className="border-line-strong bg-surface-2">K</Kbd>
        </span>
      </button>

      <div className="h-5 w-px bg-line" />

      {activeGame ? (
        <button
          type="button"
          onClick={() => navigate("catalog")}
          className="no-drag group flex h-8 min-w-0 items-center gap-2 rounded-lg border border-line bg-surface pl-1 pr-2 transition-colors duration-150 hover:border-line-strong hover:bg-surface-2"
          title={t("shell.topbar.openCatalog")}
        >
          <span className="relative h-6 w-10 shrink-0 overflow-hidden rounded-[5px] ring-1 ring-white/10">
            <GameCover cover={activeGame.cover} className="size-full" />
          </span>
          <span className="truncate text-[12px] font-medium text-fg">{activeGame.title}</span>
          <ModeBadge mode={activeGame.mode} />
          {activeGame.simulated ? <span className="hidden rounded bg-ok/10 px-1 py-px text-[9px] font-semibold uppercase tracking-wider text-ok lg:inline">{t("shell.topbar.sim")}</span> : null}
          <ChevronDown className="size-3 text-faint transition-transform group-hover:translate-y-px" />
        </button>
      ) : (
        <button
          type="button"
          onClick={() => navigate("catalog")}
          className="no-drag inline-flex h-8 items-center gap-1.5 rounded-lg border border-dashed border-line-strong px-2.5 text-[12px] text-muted transition-colors hover:border-accent/50 hover:text-fg"
        >
          <Command className="size-3.5" />
          {t("shell.topbar.noTarget")}
        </button>
      )}

      <div className="flex-1" />

      <div className="no-drag hidden items-center gap-3 xl:flex">
        {settings?.showHotkeyHints ? (
          <>
            <HotkeyHint keys={settings.hotkeys.toggle} label={t("shell.topbar.arm")} />
            <HotkeyHint keys={settings.hotkeys.panic} label={t("shell.topbar.panic")} />
            <div className="h-5 w-px bg-line" />
          </>
        ) : null}
      </div>

      <div className="no-drag flex items-center gap-2">
        <LatencyBadge />
        <EnginePill status={status} />
      </div>

      <div className="no-drag ml-1 flex items-center gap-0.5 border-l border-line pl-2">
        <button type="button" aria-label={t("shell.topbar.minimize")} onClick={() => void windowAction("minimize")} className="flex h-8 w-9 items-center justify-center rounded-md text-muted transition-colors hover:bg-surface-2 hover:text-fg">
          <Minus className="size-3.5" />
        </button>
        <button type="button" aria-label={t("shell.topbar.maximize")} onClick={() => void windowAction("toggleMaximize")} className="flex h-8 w-9 items-center justify-center rounded-md text-muted transition-colors hover:bg-surface-2 hover:text-fg">
          <Maximize2 className="size-3" />
        </button>
        <button type="button" aria-label={t("shell.topbar.closeWindow")} onClick={() => void windowAction("close")} className="flex h-8 w-9 items-center justify-center rounded-md text-muted transition-colors hover:bg-danger/90 hover:text-white">
          <X className="size-3.5" />
        </button>
      </div>
    </header>
  );
}
