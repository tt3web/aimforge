import { useEffect, useState } from "react";
import { Boxes, Copy, Play, Waypoints } from "lucide-react";
import { toast } from "sonner";
import { Card, SectionLabel } from "@/ui/card";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Field, Input } from "@/ui/input";
import { Select, Slider } from "@/ui/controls";
import { EmptyState } from "@/ui/misc";
import { api } from "@/lib/ipc";
import { t } from "@/i18n";
import type { PointerHitView, PointerScanResult, StructInspectResult } from "@/schemas";

const OFFSETS = [
  { value: "1024", label: "0x400" },
  { value: "4096", label: "0x1000" },
  { value: "8192", label: "0x2000" },
  { value: "16384", label: "0x4000" },
];

export function PointerTool({ processName, prefillTarget, lastStruct, onOpenStruct }: { processName: string; prefillTarget: string | null; lastStruct: StructInspectResult | null; onOpenStruct: () => void }) {
  const [target, setTarget] = useState(prefillTarget ?? "");
  const [moduleName, setModuleName] = useState(processName);
  const [depth, setDepth] = useState(5);
  const [maxOffset, setMaxOffset] = useState("8192");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<PointerScanResult | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (prefillTarget) setTarget(prefillTarget);
  }, [prefillTarget]);

  useEffect(() => {
    setModuleName(processName);
    setResult(null);
    setError(null);
  }, [processName]);

  async function run() {
    if (busy) return;
    setError(null);
    const cleaned = target.trim();
    if (!/^0x[0-9a-fA-F]{1,16}$/.test(cleaned)) {
      setError(t("devtools.ptrErrorTargetHex"));
      return;
    }
    setBusy(true);
    try {
      const res = await api.pointerScan({ process: processName, targetHex: cleaned, maxDepth: depth, maxOffset: Number(maxOffset), module: moduleName.trim() || processName });
      setResult(res);
      if (res.ok) toast.success(res.hits.length === 1 ? t("devtools.ptrFoundOne") : t("devtools.ptrFoundMany", { count: res.hits.length }), { description: t("devtools.ptrFoundDesc", { levels: res.levels, ms: res.tookMs.toFixed(1) }) });
      else toast.info(t("devtools.ptrNoChain"), { description: res.error ?? t("devtools.ptrNoChainFallback") });
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(message);
      toast.error(t("devtools.ptrScanFailed"), { description: message });
    } finally {
      setBusy(false);
    }
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      toast.success(t("devtools.copiedToClipboard"), { description: text });
    } catch {
      toast.error(t("devtools.clipboardUnavailable"));
    }
  }

  return (
    <div className="grid h-full min-h-0 grid-cols-[340px_minmax(0,1fr)] gap-3.5">
      <div className="scroll-thin min-h-0 space-y-3 overflow-y-auto pr-1">
        <Card>
          <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
            <SectionLabel>{t("devtools.ptrTitle")}</SectionLabel>
            <Badge variant="default">{t("devtools.ptrStaticBase")}</Badge>
          </div>
          <div className="space-y-3 px-4 pb-4">
            <Field label={t("devtools.ptrFieldTarget")} htmlFor="ptr-target" hint={t("devtools.ptrTargetHint")} error={error}>
              <Input id="ptr-target" mono value={target} onChange={(e) => setTarget(e.target.value)} placeholder="0x00007FF610040000" invalid={Boolean(error)} onKeyDown={(e) => e.key === "Enter" && void run()} />
            </Field>
            {lastStruct?.entityListHex ? (
              <button type="button" onClick={() => setTarget(lastStruct.entityListHex ?? "")} className="flex w-full items-center justify-between gap-2 rounded-lg border border-line bg-surface-2/50 px-2.5 py-2 text-left text-[11px] text-muted transition-colors hover:border-line-strong hover:text-fg">
                <span className="flex items-center gap-1.5">
                  <Boxes className="size-3.5 text-accent-2" />
                  {t("devtools.ptrUseEntityList")}
                </span>
                <span className="font-mono text-[10px] text-accent-2">{lastStruct.entityListHex}</span>
              </button>
            ) : (
              <button type="button" onClick={onOpenStruct} className="flex w-full items-center gap-2 rounded-lg border border-dashed border-line-strong px-2.5 py-2 text-left text-[11px] text-muted transition-colors hover:border-accent/40 hover:text-fg">
                <Boxes className="size-3.5 text-faint" />
                {t("devtools.ptrNoTargetYet")}
              </button>
            )}
            <div className="grid grid-cols-[1fr_110px] gap-2.5">
              <Field label={t("devtools.ptrFieldModule")} htmlFor="ptr-module" hint={t("devtools.ptrModuleHint")}>
                <Input id="ptr-module" mono value={moduleName} onChange={(e) => setModuleName(e.target.value)} placeholder={processName} />
              </Field>
              <Field label={t("devtools.ptrFieldMaxOffset")} htmlFor="ptr-offset">
                <Select id="ptr-offset" value={maxOffset} onValueChange={setMaxOffset} options={OFFSETS} mono />
              </Field>
            </div>
            <div>
              <div className="mb-1.5 flex items-center justify-between">
                <label htmlFor="ptr-depth" className="text-[11px] font-medium text-muted">
                  {t("devtools.ptrFieldMaxDepth")}
                </label>
                <span className="font-mono text-[11px] text-fg">{t("devtools.ptrHops", { count: depth })}</span>
              </div>
              <Slider id="ptr-depth" aria-label={t("devtools.ptrMaxChainDepthAria")} value={depth} min={2} max={7} step={1} onValueChange={(v) => setDepth(Math.round(v))} />
              <div className="mt-1 flex justify-between font-mono text-[9.5px] text-faint">
                <span>2</span>
                <span>{t("devtools.ptrFaster")}</span>
                <span>{t("devtools.ptrDeeper")}</span>
                <span>7</span>
              </div>
            </div>
            <Button variant="default" className="w-full" onClick={() => void run()} loading={busy} disabled={target.trim() === ""}>
              <Play className="size-3.5" />
              {t("devtools.ptrScanBtn")}
            </Button>
          </div>
        </Card>

        <Card>
          <div className="px-4 pb-2 pt-3.5">
            <SectionLabel>{t("devtools.ptrHowTitle")}</SectionLabel>
          </div>
          <ol className="space-y-2 px-4 pb-4">
            {([
              ["devtools.ptrHow1Title", "devtools.ptrHow1Body"],
              ["devtools.ptrHow2Title", "devtools.ptrHow2Body"],
              ["devtools.ptrHow3Title", "devtools.ptrHow3Body"],
              ["devtools.ptrHow4Title", "devtools.ptrHow4Body"],
            ] as const).map(([titleKey, bodyKey], i) => (
              <li key={titleKey} className="flex items-start gap-2.5">
                <span className="mt-px flex size-[18px] shrink-0 items-center justify-center rounded-md border border-line bg-surface-2 font-mono text-[9.5px] text-accent-2">{i + 1}</span>
                <span className="text-[11.5px] leading-relaxed text-muted">
                  <span className="font-medium text-fg">{t(titleKey)}:</span> {t(bodyKey)}
                </span>
              </li>
            ))}
          </ol>
        </Card>
      </div>

      <Card className="flex min-h-0 flex-col overflow-hidden">
        <div className="flex items-center gap-3 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2">
            <Waypoints className="size-4 text-accent-2" />
            <span className="text-[13px] font-semibold text-fg">{t("devtools.ptrStaticChains")}</span>
          </div>
          {result?.ok ? <Badge variant="default">{result.hits.length === 1 ? t("devtools.ptrHitOne") : t("devtools.ptrHitMany", { count: result.hits.length })}</Badge> : null}
          <div className="ml-auto flex items-center gap-2 font-mono text-[10px] text-faint">
            {result ? (
              <>
                <span>{t("devtools.ptrDepthLe", { levels: result.levels })}</span>
                <span>·</span>
                <span>{result.tookMs.toFixed(1)} ms</span>
              </>
            ) : null}
          </div>
        </div>
        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto p-3">
          {!result ? (
            <div className="flex h-full items-center justify-center">
              <EmptyState
                className="w-full max-w-[560px] border-solid bg-surface-2/30"
                icon={<Waypoints />}
                title={t("devtools.ptrEmptyTitle")}
                description={t("devtools.ptrEmptyDesc", { process: processName })}
                action={
                  lastStruct?.entityListHex ? (
                    <Button variant="default" onClick={() => setTarget(lastStruct.entityListHex ?? "")}>
                      <Boxes className="size-3.5" />
                      {t("devtools.ptrUseEntityListHex", { hex: lastStruct.entityListHex })}
                    </Button>
                  ) : (
                    <Button variant="secondary" onClick={onOpenStruct}>
                      <Boxes className="size-3.5" />
                      {t("devtools.ptrOpenStruct")}
                    </Button>
                  )
                }
              />
            </div>
          ) : !result.ok ? (
            <EmptyState className="mx-auto mt-6 max-w-[560px] border-solid" icon={<Waypoints />} title={t("devtools.ptrNoChainTitle")} description={`${result.error ?? t("devtools.ptrNoChainDescFallback")}${t("devtools.ptrNoChainDescSuffix")}`} action={<Button variant="secondary" onClick={() => void run()} loading={busy}>{t("devtools.ptrScanAgain")}</Button>} />
          ) : (
            <ul className="space-y-2">
              {result.hits.map((hit) => <HitRow key={`${hit.baseHex}-${hit.offsets.join(",")}`} hit={hit} onCopy={() => void copy(hit.expression)} />)}
            </ul>
          )}
        </div>
        <div className="border-t border-line px-4 py-2.5 font-mono text-[10px] text-faint">
          {t("devtools.ptrFooter", { module: moduleName || processName })}
        </div>
      </Card>
    </div>
  );
}

function HitRow({ hit, onCopy }: { hit: PointerHitView; onCopy: () => void }) {
  return (
    <li className="rounded-xl border border-line bg-surface-2/40 p-3">
      <div className="flex items-center gap-2">
        <span className="flex size-7 items-center justify-center rounded-lg border border-line bg-surface text-accent-2">
          <Waypoints className="size-3.5" />
        </span>
        <div className="min-w-0 flex-1">
          <div className="font-mono text-[12px] text-fg">{hit.baseHex}</div>
          <div className="truncate font-mono text-[11px] text-muted">{hit.expression}</div>
        </div>
        <div className="hidden items-center gap-1 sm:flex">
          {hit.offsets.map((offset, i) => (
            <span key={i} className="rounded border border-line bg-surface px-1.5 py-0.5 font-mono text-[10px] text-accent-2">
              {offset < 0 ? `-0x${Math.abs(offset).toString(16).toUpperCase()}` : `+0x${offset.toString(16).toUpperCase()}`}
            </span>
          ))}
        </div>
        <Button variant="ghost" size="icon-sm" aria-label={t("devtools.ptrCopyExprAria")} title={t("devtools.ptrCopyExprTitle")} onClick={onCopy}>
          <Copy className="size-3.5" />
        </Button>
      </div>
    </li>
  );
}
