import { Crosshair, FlaskConical, LayoutGrid, Radar, ScrollText, Settings, SlidersHorizontal, type LucideIcon } from "lucide-react";
import { motion } from "motion/react";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/ui/overlays";
import { StatusDot } from "@/ui/misc";
import { useAppStore, type Route } from "@/stores/app";
import { useEngineStore } from "@/stores/engine";
import { cn } from "@/lib/utils";
import { t } from "@/i18n";

interface NavItem {
  route: Route;
  label: string;
  icon: LucideIcon;
  hint: string;
  shortcut: string;
}

export const NAV_ITEMS: NavItem[] = [
  {
    route: "apply",
    get label() {
      return t("shell.nav.apply");
    },
    icon: Crosshair,
    get hint() {
      return t("shell.nav.applyHint");
    },
    shortcut: "Ctrl 1",
  },
  {
    route: "catalog",
    get label() {
      return t("shell.nav.catalog");
    },
    icon: LayoutGrid,
    get hint() {
      return t("shell.nav.catalogHint");
    },
    shortcut: "Ctrl 2",
  },
  {
    route: "radar",
    get label() {
      return t("shell.nav.radar");
    },
    icon: Radar,
    get hint() {
      return t("shell.nav.radarHint");
    },
    shortcut: "Ctrl 3",
  },
  {
    route: "presets",
    get label() {
      return t("shell.nav.presets");
    },
    icon: SlidersHorizontal,
    get hint() {
      return t("shell.nav.presetsHint");
    },
    shortcut: "Ctrl 4",
  },
  {
    route: "devtools",
    get label() {
      return t("shell.nav.devtools");
    },
    icon: FlaskConical,
    get hint() {
      return t("shell.nav.devtoolsHint");
    },
    shortcut: "Ctrl 5",
  },
  {
    route: "sessions",
    get label() {
      return t("shell.nav.sessions");
    },
    icon: ScrollText,
    get hint() {
      return t("shell.nav.sessionsHint");
    },
    shortcut: "Ctrl 6",
  },
  {
    route: "settings",
    get label() {
      return t("shell.nav.settings");
    },
    icon: Settings,
    get hint() {
      return t("shell.nav.settingsHint");
    },
    shortcut: "Ctrl 7",
  },
];

function engineKindLabel(kind: string): string {
  switch (kind) {
    case "connected":
      return t("shell.engine.connected");
    case "signature_broken":
      return t("shell.engine.signatureBroken");
    case "game_not_found":
      return t("shell.engine.gameNotFound");
    case "model_missing":
      return t("shell.engine.modelMissing");
    case "searching":
      return t("shell.engine.searching");
    case "error":
      return t("shell.engine.error");
    case "idle":
      return t("shell.engine.idle");
    default:
      return t("shell.engine.unknown");
  }
}

export function BrandMark({ size = 30, className }: { size?: number; className?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" fill="none" className={className} aria-hidden>
      <defs>
        <linearGradient id="brand-grad" x1="3" y1="3" x2="29" y2="29" gradientUnits="userSpaceOnUse">
          <stop stopColor="#A896FF" />
          <stop offset="0.55" stopColor="#7C5CFF" />
          <stop offset="1" stopColor="#22D3EE" />
        </linearGradient>
      </defs>
      <path d="M16 2.6 27.9 9.3v13.4L16 29.4 4.1 22.7V9.3L16 2.6Z" stroke="url(#brand-grad)" strokeWidth="2.1" strokeLinejoin="round" />
      <path d="M16 8.6 21.9 21.8h-3.2L16 15.9l-2.7 5.9h-3.2L16 8.6Z" fill="url(#brand-grad)" />
      <path d="M8.2 16h3.4M20.4 16h3.4" stroke="#0B0B0F" strokeWidth="1.6" />
      <circle cx="16" cy="16" r="1.5" fill="#0B0B0F" />
    </svg>
  );
}

export function Sidebar() {
  const route = useAppStore((s) => s.route);
  const navigate = useAppStore((s) => s.navigate);
  const engineKind = useEngineStore((s) => s.status.kind);
  const running = useEngineStore((s) => s.status.running);
  const tone = engineKind === "connected" ? (running ? "ok" : "cyan") : engineKind === "signature_broken" || engineKind === "error" ? "danger" : engineKind === "game_not_found" || engineKind === "model_missing" ? "warn" : "muted";

  return (
    <aside className="relative z-20 col-start-1 row-span-2 row-start-1 flex h-full min-h-0 flex-col items-center border-r border-line bg-[#0c0c11] py-2">
      <div className="flex h-10 w-full items-center justify-center" title="AIMFORGE">
        <BrandMark size={28} />
      </div>
      <nav aria-label={t("shell.sidebar.primaryNav")} className="mt-3 flex w-full flex-col items-center gap-1.5 px-1.5">
        {NAV_ITEMS.map((item) => {
          const active = route === item.route;
          const Icon = item.icon;
          return (
            <Tooltip key={item.route}>
              <TooltipTrigger asChild>
                <button
                  type="button"
                  aria-current={active ? "page" : undefined}
                  onClick={() => navigate(item.route)}
                  className={cn(
                    "group relative flex h-[52px] w-full flex-col items-center justify-center gap-1 rounded-[12px] transition-colors duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent",
                    active ? "text-white" : "text-muted hover:bg-surface-2 hover:text-fg",
                  )}
                >
                  {active ? (
                    <motion.span
                      layoutId="sidebar-active"
                      className="absolute inset-0 rounded-[12px] bg-gradient-to-b from-[#8f73ff] to-[#6a4bf0] shadow-[0_10px_26px_-10px_rgba(124,92,255,0.9),inset_0_1px_0_rgba(255,255,255,0.22)]"
                      transition={{ type: "spring", bounce: 0.14, duration: 0.36 }}
                    />
                  ) : null}
                  <Icon className={cn("relative size-[18px] transition-transform duration-150 group-hover:scale-105", active && "drop-shadow")} strokeWidth={1.9} />
                  <span className={cn("relative max-w-full overflow-hidden text-ellipsis whitespace-nowrap px-0.5 text-[9.5px] font-medium leading-none", active ? "text-white/95" : "text-faint group-hover:text-muted")}>
                    {t(`shell.navShort.${item.route}`)}
                  </span>
                </button>
              </TooltipTrigger>
              <TooltipContent side="right" sideOffset={12}>
                <p className="font-medium">{item.label}</p>
                <p className="mt-0.5 text-muted">{item.hint}</p>
                <p className="mt-1 font-mono text-[10.5px] text-faint">{item.shortcut}</p>
              </TooltipContent>
            </Tooltip>
          );
        })}
      </nav>
      <div className="mt-auto flex flex-col items-center gap-2 pb-1">
        <Tooltip>
          <TooltipTrigger asChild>
            <div className="flex size-8 items-center justify-center rounded-lg border border-line bg-surface" aria-label={t("shell.sidebar.engineAria", { state: engineKindLabel(engineKind) })}>
              <StatusDot tone={tone === "muted" ? "muted" : tone} pulse={running} />
            </div>
          </TooltipTrigger>
          <TooltipContent side="right" sideOffset={12}>
            {t("shell.sidebar.engineState", { state: engineKindLabel(engineKind) })}
          </TooltipContent>
        </Tooltip>
        <span className="font-mono text-[9px] text-faint">v0.1</span>
      </div>
    </aside>
  );
}
