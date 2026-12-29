import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import * as DialogPrimitive from "@radix-ui/react-dialog";
import { ArrowRight, CornerDownLeft, Gamepad2, Play, Search, SlidersHorizontal, Square, Wand2 } from "lucide-react";
import { GameCover } from "@/components/GameCover";
import { Kbd, StatusDot } from "@/ui/misc";
import { useAppStore } from "@/stores/app";
import { useAttachGame, useBootstrap, useCatalog, usePresets, useStartRun, useStopRun } from "@/lib/queries";
import { useEngineStore } from "@/stores/engine";
import { NAV_ITEMS } from "./Sidebar";
import { cn } from "@/lib/utils";
import { getLanguage, t } from "@/i18n";

interface CommandItem {
  id: string;
  group: string;
  label: string;
  hint?: string;
  icon: ReactNode;
  keywords?: string;
  run: () => void;
}

export function CommandPalette() {
  const open = useAppStore((s) => s.paletteOpen);
  const setOpen = useAppStore((s) => s.setPaletteOpen);
  const navigate = useAppStore((s) => s.navigate);
  const openWizard = useAppStore((s) => s.openWizard);
  const catalog = useCatalog();
  const presets = usePresets();
  const bootstrap = useBootstrap();
  const attach = useAttachGame();
  const startRun = useStartRun();
  const stopRun = useStopRun();
  const running = useEngineStore((s) => s.status.running);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const listRef = useRef<HTMLDivElement | null>(null);

  const language = getLanguage();
  const items = useMemo<CommandItem[]>(() => {
    const list: CommandItem[] = [];
    NAV_ITEMS.forEach((item) => {
      const Icon = item.icon;
      list.push({
        id: `nav-${item.route}`,
        group: t("shell.palette.group.pages"),
        label: item.label,
        hint: item.shortcut,
        icon: <Icon className="size-4" />,
        keywords: item.hint,
        run: () => navigate(item.route),
      });
    });
    (catalog.data ?? []).forEach((game) => {
      list.push({
        id: `game-${game.id}`,
        group: t("shell.palette.group.titles"),
        label: t("shell.palette.attachTitle", { title: game.title }),
        hint: `${game.process} · ${game.anticheat}`,
        icon: (
          <span className="relative block h-5 w-8 overflow-hidden rounded ring-1 ring-white/10">
            <GameCover cover={game.cover} className="size-full" />
          </span>
        ),
        keywords: `${game.process} ${game.mode} ${game.anticheat} ${game.tags.join(" ")}`,
        run: () => {
          navigate("catalog");
          attach.mutate(game.id);
        },
      });
    });
    (presets.data ?? []).forEach((preset) => {
      list.push({
        id: `preset-${preset.id}`,
        group: t("shell.palette.group.presets"),
        label: t("shell.palette.editPreset", { name: preset.name }),
        hint: `${preset.build} · ${preset.provider.toUpperCase()}`,
        icon: <SlidersHorizontal className="size-4" />,
        keywords: `${preset.game} ${preset.process} ${preset.id}`,
        run: () => navigate("presets", { presetId: preset.id }),
      });
    });
    const sandbox = (presets.data ?? []).find((p) => p.process === "range9.exe");
    if (sandbox) {
      list.push({
        id: "action-run-sandbox",
        group: t("shell.palette.group.actions"),
        label: running ? t("shell.palette.restartSandbox") : t("shell.palette.startSandbox"),
        hint: t("shell.palette.sandboxHint", { name: sandbox.name }),
        icon: <Play className="size-4 text-ok" />,
        keywords: "run start sandbox range9 simulated aim",
        run: () => startRun.mutate(sandbox.id),
      });
    }
    if (running) {
      list.push({
        id: "action-stop",
        group: t("shell.palette.group.actions"),
        label: t("shell.palette.stopRun"),
        hint: t("shell.palette.stopRunHint"),
        icon: <Square className="size-4 text-danger" />,
        keywords: "stop halt end run",
        run: () => stopRun.mutate(),
      });
    }
    list.push({
      id: "action-wizard",
      group: t("shell.palette.group.actions"),
      label: t("shell.palette.wizard"),
      hint: t("shell.palette.wizardHint"),
      icon: <Wand2 className="size-4 text-accent-2" />,
      keywords: "setup wizard onboarding configure",
      run: () => openWizard(true),
    });
    return list;
    // `language` is included so the memoized labels follow a language change.
  }, [catalog.data, presets.data, navigate, attach, startRun, stopRun, running, openWizard, language]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return items;
    return items.filter((item) => `${item.label} ${item.group} ${item.hint ?? ""} ${item.keywords ?? ""}`.toLowerCase().includes(q));
  }, [items, query]);

  useEffect(() => {
    setActive(0);
  }, [query, open]);

  useEffect(() => {
    if (!open) setQuery("");
  }, [open]);

  useEffect(() => {
    const el = listRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`);
    el?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const grouped = useMemo(() => {
    const map = new Map<string, Array<{ item: CommandItem; index: number }>>();
    filtered.forEach((item, index) => {
      const arr = map.get(item.group) ?? [];
      arr.push({ item, index });
      map.set(item.group, arr);
    });
    return [...map.entries()];
  }, [filtered]);

  const run = (item: CommandItem | undefined) => {
    if (!item) return;
    setOpen(false);
    item.run();
  };

  return (
    <DialogPrimitive.Root open={open} onOpenChange={setOpen}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="fixed inset-0 z-[85] bg-black/60 backdrop-blur-[3px] data-[state=open]:animate-fade-up" />
        <DialogPrimitive.Content
          aria-label={t("shell.palette.title")}
          onKeyDown={(event) => {
            if (event.key === "ArrowDown") {
              event.preventDefault();
              setActive((i) => (filtered.length === 0 ? 0 : (i + 1) % filtered.length));
            } else if (event.key === "ArrowUp") {
              event.preventDefault();
              setActive((i) => (filtered.length === 0 ? 0 : (i - 1 + filtered.length) % filtered.length));
            } else if (event.key === "Enter") {
              event.preventDefault();
              run(filtered[active]);
            }
          }}
          className="glass-strong fixed left-1/2 top-[14vh] z-[86] flex max-h-[70vh] w-[min(620px,calc(100vw-32px))] -translate-x-1/2 flex-col overflow-hidden rounded-2xl border border-line-strong shadow-pop outline-none data-[state=open]:animate-fade-up"
        >
          <DialogPrimitive.Title className="sr-only">{t("shell.palette.title")}</DialogPrimitive.Title>
          <DialogPrimitive.Description className="sr-only">{t("shell.palette.description")}</DialogPrimitive.Description>
          <div className="flex items-center gap-2.5 border-b border-line px-4">
            <Search className="size-4 text-faint" />
            <input
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t("shell.palette.searchPlaceholder")}
              className="h-12 flex-1 bg-transparent text-[14px] text-fg outline-none placeholder:text-faint"
              aria-label={t("shell.palette.searchAria")}
              role="combobox"
              aria-expanded="true"
              aria-controls="command-list"
              aria-activedescendant={filtered[active] ? `cmd-${filtered[active].id}` : undefined}
            />
            <Kbd>esc</Kbd>
          </div>
          <div ref={listRef} id="command-list" role="listbox" className="scroll-thin min-h-0 flex-1 overflow-y-auto p-2">
            {grouped.length === 0 ? (
              <div className="flex flex-col items-center justify-center px-4 py-10 text-center">
                <div className="mb-3 flex size-10 items-center justify-center rounded-xl border border-line bg-surface-2 text-faint">
                  <Gamepad2 className="size-4" />
                </div>
                <p className="text-[13px] font-medium text-fg">{t("shell.palette.noMatches", { query })}</p>
                <p className="mt-1 text-xs text-muted">{t("shell.palette.noMatchesHint")}</p>
              </div>
            ) : (
              grouped.map(([group, entries]) => (
                <div key={group} className="mb-1.5">
                  <div className="px-2 pb-1 pt-1.5 text-[10px] font-semibold uppercase tracking-[0.14em] text-faint">{group}</div>
                  {entries.map(({ item, index }) => (
                    <button
                      key={item.id}
                      id={`cmd-${item.id}`}
                      data-index={index}
                      role="option"
                      aria-selected={index === active}
                      type="button"
                      onMouseMove={() => setActive(index)}
                      onClick={() => run(item)}
                      className={cn(
                        "flex h-10 w-full items-center gap-3 rounded-lg px-2 text-left transition-colors duration-100",
                        index === active ? "bg-surface-2 text-fg" : "text-muted",
                      )}
                    >
                      <span className={cn("flex size-7 shrink-0 items-center justify-center overflow-hidden rounded-md border border-line bg-surface", index === active && "border-line-strong")}>
                        {item.icon}
                      </span>
                      <span className="min-w-0 flex-1">
                        <span className="block truncate text-[13px] font-medium text-fg">{item.label}</span>
                        {item.hint ? <span className="block truncate font-mono text-[10.5px] text-faint">{item.hint}</span> : null}
                      </span>
                      {index === active ? (
                        <span className="flex items-center gap-1 text-faint">
                          <StatusDot tone="accent" />
                          <ArrowRight className="size-3.5" />
                        </span>
                      ) : null}
                    </button>
                  ))}
                </div>
              ))
            )}
          </div>
          <div className="flex items-center justify-between border-t border-line px-4 py-2.5 text-[11px] text-faint">
            <span className="flex items-center gap-3">
              <span className="flex items-center gap-1.5">
                <Kbd>↑</Kbd>
                <Kbd>↓</Kbd> {t("shell.palette.navigate")}
              </span>
              <span className="flex items-center gap-1.5">
                <Kbd>
                  <CornerDownLeft className="size-2.5" />
                </Kbd>
                {t("shell.palette.run")}
              </span>
            </span>
            <span className="font-mono text-[10px]">
              {bootstrap.data?.info.environment === "web-preview" ? t("shell.palette.previewBridge") : t("shell.palette.runtime")}
            </span>
          </div>
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}
