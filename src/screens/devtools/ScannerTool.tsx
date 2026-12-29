import { useEffect, useRef, useState } from "react";
import { ArrowDownUp, Database, ListFilter, Play, RotateCcw, Search, X } from "lucide-react";
import { toast } from "sonner";
import { Card, SectionLabel } from "@/ui/card";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Field, Input } from "@/ui/input";
import { Select, Switch } from "@/ui/controls";
import { EmptyState, Skeleton } from "@/ui/misc";
import { api } from "@/lib/ipc";
import { t } from "@/i18n";
import { formatBytes } from "@/lib/utils";
import type { Compare, ScanRow, ScanSession, ValueType } from "@/schemas";

const TYPES: Array<{ value: ValueType; label: string }> = [
  { value: "i32", label: "int32" },
  { value: "u32", label: "uint32" },
  { value: "i64", label: "int64" },
  { value: "f32", label: "float" },
  { value: "f64", label: "double" },
];

const ALIGNMENTS = [
  { value: "1", label: "1 byte" },
  { value: "2", label: "2 bytes" },
  { value: "4", label: "4 bytes" },
  { value: "8", label: "8 bytes" },
];

const COMPARES: Array<{ value: Compare; labelKey: string }> = [
  { value: "exact", labelKey: "devtools.cmpExact" },
  { value: "changed", labelKey: "devtools.cmpChanged" },
  { value: "unchanged", labelKey: "devtools.cmpUnchanged" },
  { value: "increased", labelKey: "devtools.cmpIncreased" },
  { value: "decreased", labelKey: "devtools.cmpDecreased" },
];

const PAGE = 150;

export function ScannerTool({ processName }: { processName: string }) {
  const [valueType, setValueType] = useState<ValueType>("i32");
  const [value, setValue] = useState("100");
  const [alignment, setAlignment] = useState<"1" | "2" | "4" | "8">("4");
  const [writableOnly, setWritableOnly] = useState(true);
  const [compare, setCompare] = useState<Compare>("exact");
  const [nextValue, setNextValue] = useState("");
  const [scan, setScan] = useState<ScanSession | null>(null);
  const [rows, setRows] = useState<ScanRow[]>([]);
  const [loadingRows, setLoadingRows] = useState(false);
  const [busy, setBusy] = useState<"first" | "next" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const handleRef = useRef<string | null>(null);

  useEffect(() => {
    const handle = handleRef.current;
    handleRef.current = null;
    setScan(null);
    setRows([]);
    setError(null);
    if (handle) void api.valueScanClose(handle).catch(() => undefined);
  }, [processName]);

  async function loadRows(handleId: string, offset: number, append: boolean) {
    setLoadingRows(true);
    try {
      const page = await api.valueScanRows(handleId, offset, PAGE);
      setRows((prev) => (append ? [...prev, ...page] : page));
    } catch (err) {
      toast.error(t("devtools.scanLoadRowsError"), { description: err instanceof Error ? err.message : String(err) });
    } finally {
      setLoadingRows(false);
    }
  }

  async function firstScan() {
    if (busy) return;
    setError(null);
    if (value.trim() === "") {
      setError(t("devtools.scanEnterValue"));
      return;
    }
    setBusy("first");
    try {
      if (handleRef.current) await api.valueScanClose(handleRef.current).catch(() => undefined);
      const res = await api.valueScanStart({ process: processName, valueType, value: value.trim(), alignment: Number(alignment) as 1 | 2 | 4 | 8, writableOnly, maxResults: 200_000 });
      handleRef.current = res.handleId;
      setScan(res);
      setRows([]);
      if (res.count > 0) await loadRows(res.handleId, 0, false);
      toast.success(
        res.count === 1 ? t("devtools.scanFirstFoundOne") : t("devtools.scanFirstFoundMany", { count: res.count.toLocaleString() }),
        { description: t("devtools.scanFirstDesc", { bytes: formatBytes(res.scannedBytes), ms: res.tookMs.toFixed(1), regions: res.scannedRegions }) },
      );
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(message);
      toast.error(t("devtools.scanFailed"), { description: message });
    } finally {
      setBusy(null);
    }
  }

  async function nextScan() {
    if (busy || !scan) return;
    setError(null);
    if (compare === "exact" && nextValue.trim() === "") {
      setError(t("devtools.scanEnterNewValue"));
      return;
    }
    setBusy("next");
    try {
      const res = await api.valueScanNext({ handleId: scan.handleId, compare, value: compare === "exact" ? nextValue.trim() : null });
      setScan(res);
      setRows([]);
      if (res.count > 0) await loadRows(res.handleId, 0, false);
      toast.success(t("devtools.scanNextKept", { count: res.count.toLocaleString(), previous: res.previousCount.toLocaleString() }), { description: `${res.tookMs.toFixed(1)} ms` });
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(message);
      toast.error(t("devtools.scanNextFailed"), { description: message });
    } finally {
      setBusy(null);
    }
  }

  async function resetScan() {
    const handle = handleRef.current;
    handleRef.current = null;
    setScan(null);
    setRows([]);
    setError(null);
    if (handle) await api.valueScanClose(handle).catch(() => undefined);
  }

  const sampleFill = () => {
    setValueType("i32");
    setValue("100");
    setAlignment("4");
    setWritableOnly(true);
  };

  const typeLabel = TYPES.find((type) => type.value === valueType)?.label ?? valueType;

  return (
    <div className="grid h-full min-h-0 grid-cols-[326px_minmax(0,1fr)] gap-3.5">
      <div className="scroll-thin min-h-0 space-y-3 overflow-y-auto pr-1">
        <Card>
          <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
            <SectionLabel>{t("devtools.scanFirstScan")}</SectionLabel>
            <Badge variant="default">{t("devtools.scanStep1")}</Badge>
          </div>
          <div className="space-y-3 px-4 pb-4">
            <div className="grid grid-cols-[1fr_118px] gap-2.5">
              <Field label={t("devtools.scanValueType")} htmlFor="scan-type">
                <Select<ValueType> id="scan-type" value={valueType} onValueChange={setValueType} options={TYPES} />
              </Field>
              <Field label={t("devtools.scanAlignment")} htmlFor="scan-align">
                <Select id="scan-align" value={alignment} onValueChange={(v) => setAlignment(v as "1" | "2" | "4" | "8")} options={ALIGNMENTS} />
              </Field>
            </div>
            <Field label={t("devtools.scanValue")} htmlFor="scan-value" hint={t("devtools.scanValueHint")} error={error && busy === null && !scan ? error : null}>
              <div className="relative">
                <Input id="scan-value" mono value={value} onChange={(e) => setValue(e.target.value)} placeholder="100" className="pr-8" onKeyDown={(e) => e.key === "Enter" && void firstScan()} />
                <Search className="pointer-events-none absolute right-2.5 top-1/2 size-3.5 -translate-y-1/2 text-faint" />
              </div>
            </Field>
            <div className="flex items-center justify-between rounded-lg border border-line bg-surface-2/50 px-2.5 py-2">
              <div>
                <div className="text-[11.5px] font-medium text-fg">{t("devtools.scanWritableOnly")}</div>
                <div className="text-[10.5px] text-faint">{t("devtools.scanWritableOnlyDesc")}</div>
              </div>
              <Switch checked={writableOnly} onCheckedChange={setWritableOnly} aria-label={t("devtools.scanWritableOnly")} />
            </div>
            <div className="flex items-center gap-2">
              <Button variant={scan ? "default" : "secondary"} className="flex-1" onClick={() => void firstScan()} loading={busy === "first"} disabled={busy !== null}>
                <Play className="size-3.5" />
                {t("devtools.scanFirstScan")}
              </Button>
              <Button variant="ghost" size="icon" aria-label={t("devtools.scanSampleAria")} title={t("devtools.scanSampleTitle")} onClick={sampleFill}>
                <RotateCcw className="size-3.5" />
              </Button>
            </div>
            <p className="rounded-lg border border-line bg-surface-2/40 px-2.5 py-2 text-[10.5px] leading-relaxed text-faint">
              {t("devtools.scanTipPrefix")}<span className="font-mono text-muted">range9.exe</span>{t("devtools.scanTipMid")}<span className="font-mono text-muted">100</span>{t("devtools.scanTipSuffix")}
            </p>
          </div>
        </Card>

        <Card className={scan ? "" : "opacity-60"}>
          <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
            <SectionLabel>{t("devtools.scanNextScan")}</SectionLabel>
            <Badge variant={scan ? "cyan" : "muted"}>{t("devtools.scanStep2")}</Badge>
          </div>
          <div className="space-y-3 px-4 pb-4">
            <Field label={t("devtools.scanCompare")} htmlFor="scan-compare">
              <Select<Compare> id="scan-compare" value={compare} onValueChange={setCompare} options={COMPARES.map((c) => ({ value: c.value, label: t(c.labelKey) }))} disabled={!scan} />
            </Field>
            {compare === "exact" ? (
              <Field label={t("devtools.scanNewValue")} htmlFor="scan-next-value">
                <Input id="scan-next-value" mono value={nextValue} onChange={(e) => setNextValue(e.target.value)} placeholder={value || "100"} disabled={!scan} onKeyDown={(e) => e.key === "Enter" && void nextScan()} />
              </Field>
            ) : null}
            <Button variant="secondary" className="w-full" onClick={() => void nextScan()} loading={busy === "next"} disabled={!scan || busy !== null}>
              <ArrowDownUp className="size-3.5" />
              {t("devtools.scanFilterCandidates")}
            </Button>
            {scan && error ? <p className="text-[10.5px] leading-snug text-danger">{error}</p> : null}
          </div>
        </Card>
      </div>

      <Card className="flex min-h-0 flex-col overflow-hidden">
        <div className="flex items-center gap-3 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2">
            <Database className="size-4 text-accent-2" />
            <span className="text-[13px] font-semibold text-fg">{t("devtools.scanCandidates")}</span>
          </div>
          {scan ? (
            <>
              <Badge variant={scan.count === 0 ? "warn" : "default"}>
                {scan.count === 1 ? t("devtools.scanResultOne") : t("devtools.scanResultMany", { count: scan.count.toLocaleString() })}
              </Badge>
              {scan.truncated ? <Badge variant="warn">{t("devtools.scanTruncated")}</Badge> : null}
              <span className="hidden font-mono text-[10px] text-faint md:inline">{t("devtools.scanHandle", { id: scan.handleId })}</span>
            </>
          ) : null}
          <div className="ml-auto flex items-center gap-2">
            {scan ? (
              <>
                <span className="hidden font-mono text-[10px] text-faint lg:inline">
                  {t("devtools.scanScannedSummary", { bytes: formatBytes(scan.scannedBytes), ms: scan.tookMs.toFixed(1) })}
                </span>
                <Button variant="ghost" size="sm" onClick={() => void resetScan()}>
                  <X className="size-3.5" />
                  {t("devtools.scanClose")}
                </Button>
              </>
            ) : null}
          </div>
        </div>

        <div className="grid grid-cols-[minmax(190px,1.2fr)_minmax(110px,0.8fr)_minmax(110px,0.8fr)] gap-3 border-b border-line bg-surface-2/40 px-4 py-2 text-[10px] font-semibold uppercase tracking-[0.12em] text-faint">
          <span>{t("devtools.scanColAddress")}</span>
          <span className="text-right">{t("devtools.scanColPrevious")}</span>
          <span className="text-right">{t("devtools.scanColCurrent")}</span>
        </div>

        {!scan ? (
          <div className="flex min-h-0 flex-1 items-start justify-center px-4 pt-6">
            <EmptyState
              className="w-full max-w-[520px] border-solid bg-surface-2/30"
              icon={<ListFilter />}
              title={t("devtools.scanNoScanTitle")}
              description={t("devtools.scanNoScanDesc", { process: processName })}
              action={
                <Button variant="default" onClick={() => void firstScan()} loading={busy === "first"}>
                  <Play className="size-3.5" />
                  {value ? t("devtools.scanRunFor", { type: typeLabel, value }) : t("devtools.scanRun", { type: typeLabel })}
                </Button>
              }
            />
          </div>
        ) : (
          <>
            <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
              {scan.count === 0 ? (
                <EmptyState className="m-4 border-solid" icon={<Search />} title={t("devtools.scanNoCandidatesTitle")} description={t("devtools.scanNoCandidatesDesc")} action={<Button variant="secondary" onClick={() => void resetScan()}>{t("devtools.scanClose")}</Button>} />
              ) : rows.length === 0 && loadingRows ? (
                <div className="space-y-2 p-4">
                  {Array.from({ length: 8 }, (_, i) => (
                    <Skeleton key={i} className="h-6 w-full" />
                  ))}
                </div>
              ) : (
                <ul className="divide-y divide-line/60">
                  {rows.map((row) => (
                    <li key={row.addressHex} className="grid grid-cols-[minmax(190px,1.2fr)_minmax(110px,0.8fr)_minmax(110px,0.8fr)] items-center gap-3 px-4 py-1.5 font-mono text-[11.5px] hover:bg-surface-2/50">
                      <span className="truncate text-accent-2">{row.addressHex}</span>
                      <span className="truncate text-right text-faint line-through decoration-faint/40">{row.previous}</span>
                      <span className="truncate text-right text-fg">{row.current}</span>
                    </li>
                  ))}
                </ul>
              )}
              {rows.length < scan.count ? (
                <div className="p-3 text-center">
                  <Button variant="ghost" size="sm" onClick={() => void loadRows(scan.handleId, rows.length, true)} loading={loadingRows}>
                    {t("devtools.scanLoadMore", { shown: rows.length.toLocaleString(), total: scan.count.toLocaleString() })}
                  </Button>
                </div>
              ) : null}
            </div>
          </>
        )}
      </Card>
    </div>
  );
}
