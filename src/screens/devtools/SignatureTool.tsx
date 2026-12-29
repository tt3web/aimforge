import { useState } from "react";
import { CircleDot, FlaskConical, Play, Sparkles, Wrench } from "lucide-react";
import { toast } from "sonner";
import { Card, SectionLabel } from "@/ui/card";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Field, Input } from "@/ui/input";
import { Segmented } from "@/ui/controls";
import { EmptyState } from "@/ui/misc";
import { RingGauge } from "@/components/charts";
import { AobTokens, MonoChip, OffsetInput } from "@/components/editor-inputs";
import { api } from "@/lib/ipc";
import { tokenizeAob, aobTokenError, type Preset, type SignatureKind, type SignatureTestResult } from "@/schemas";
import { cn, offsetHex } from "@/lib/utils";
import { t } from "@/i18n";

const REPAIR_READS = 3;

export function SignatureTool({ processName, preset }: { processName: string; preset: Preset | null }) {
  const [pattern, setPattern] = useState("48 8B 05 ?? ?? ?? ?? 48 85 C0 74 12");
  const [kind, setKind] = useState<SignatureKind>("rip32");
  const [xrefText, setXrefText] = useState("3");
  const [addend, setAddend] = useState(0);
  const [moduleName, setModuleName] = useState(processName);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<SignatureTestResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [repair, setRepair] = useState<{ ok: boolean; text: string } | null>(null);

  const tokens = tokenizeAob(pattern);
  const patternError = aobTokenError(pattern);
  const xref = xrefText.trim() === "" ? null : Number.parseInt(xrefText, 10);
  const xrefInvalid = kind === "rip32" && (xref === null || !Number.isFinite(xref) || xref < 0 || xref + 4 > tokens.length);

  async function scanOnce(): Promise<SignatureTestResult> {
    return api.signatureTest({ process: processName, module: moduleName.trim() || processName, pattern: pattern.trim(), kind, xrefOffset: kind === "rip32" ? xref : null, addend });
  }

  async function run() {
    if (busy) return;
    if (patternError) {
      setError(patternError);
      return;
    }
    if (xrefInvalid) {
      setError(t("signature.xrefRange", { max: Math.max(0, tokens.length - 4), len: tokens.length }));
      return;
    }
    setError(null);
    setRepair(null);
    setBusy(true);
    try {
      const res = await scanOnce();
      setResult(res);
      if (res.ok) {
        toast.success(res.matchCount === 1 ? t("signature.toastUnique") : t("signature.toastMatches", { n: res.matchCount }), {
          description: res.resolvedHex ? t("signature.toastResolved", { addr: res.resolvedHex }) : t("signature.toastNoResolved"),
        });
      } else {
        toast.info(t("signature.toastNoMatch"), { description: res.error ?? t("signature.toastNoMatchBody") });
      }
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(message);
      toast.error(t("signature.toastFail"), { description: message });
    } finally {
      setBusy(false);
    }
  }

  /**
   * Repairs the signature currently in the form: re-scans it 3 times against
   * the same module and declares it repaired only when all 3 reads resolve to
   * the exact same address. Fails loud with the first failed read.
   */
  async function repairSignature() {
    if (busy) return;
    if (patternError) {
      setError(patternError);
      return;
    }
    if (xrefInvalid) {
      setError(t("signature.xrefRange", { max: Math.max(0, tokens.length - 4), len: tokens.length }));
      return;
    }
    setError(null);
    setRepair(null);
    setBusy(true);
    try {
      const reads: SignatureTestResult[] = [];
      for (let i = 0; i < REPAIR_READS; i += 1) {
        const res = await scanOnce();
        reads.push(res);
        setResult(res);
        if (!res.ok) {
          setRepair({ ok: false, text: t("signature.repairFailed", { n: i + 1, err: res.error ?? t("signature.toastNoMatchBody") }) });
          return;
        }
      }
      const addresses = reads.map((read) => read.resolvedHex ?? "");
      if (new Set(addresses).size === 1 && addresses[0]) {
        setRepair({ ok: true, text: t("signature.repairOk", { addr: addresses[0] }) });
        toast.success(t("signature.repairOk", { addr: addresses[0] }));
      } else {
        const text = t("signature.repairUnstable", { addrs: addresses.join(" · ") });
        setRepair({ ok: false, text });
        toast.warning(text);
      }
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(message);
      setRepair({ ok: false, text: message });
    } finally {
      setBusy(false);
    }
  }

  function applyPresetSig(sig: Preset["sigset"][number]) {
    setPattern(sig.pattern);
    setKind(sig.kind);
    setXrefText(sig.xrefOffset === null ? "" : String(sig.xrefOffset));
    setAddend(sig.addend);
    setResult(null);
    setError(null);
    setRepair(null);
  }

  function applyPresetChain() {
    if (!preset) return;
    setModuleName(preset.module);
  }

  const addendHex = offsetHex(addend);
  const formula = kind === "rip32" ? `resolved = match + ${xref ?? "?"} + 4 + disp32${addend === 0 ? "" : ` ${addendHex}`}` : `resolved = match${addend === 0 ? "" : ` ${addendHex}`}`;

  return (
    <div className="grid h-full min-h-0 grid-cols-[360px_minmax(0,1fr)] gap-3.5">
      <div className="scroll-thin min-h-0 space-y-3 overflow-y-auto pr-1">
        <Card>
          <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
            <SectionLabel>{t("signature.patternLabel")}</SectionLabel>
            <Badge variant={patternError ? "danger" : "default"}>{patternError ? t("signature.invalid") : t("signature.bytes", { n: tokens.length })}</Badge>
          </div>
          <div className="space-y-3 px-4 pb-4">
            <Field label={t("signature.aobLabel")} htmlFor="sig-pattern" error={patternError} hint={t("signature.aobHint")}>
              <Input
                id="sig-pattern"
                mono
                value={pattern}
                onChange={(e) => {
                  setPattern(e.target.value);
                  setRepair(null);
                }}
                placeholder="48 8B 05 ?? ?? ?? ?? 48 85 C0"
                invalid={Boolean(patternError)}
                spellCheck={false}
                autoComplete="off"
                onKeyDown={(e) => e.key === "Enter" && void run()}
              />
            </Field>
            {!patternError ? (
              <div className="rounded-lg border border-line bg-[#0d0d13] px-2.5 py-2">
                <AobTokens pattern={pattern} className="gap-x-1.5 gap-y-1 text-[11px]" />
              </div>
            ) : null}
            <div className="grid grid-cols-[1fr_104px] gap-2.5">
              <Field label={t("signature.resolveMode")} htmlFor="sig-kind">
                <Segmented<SignatureKind>
                  layoutGroup="sig-kind"
                  aria-label={t("signature.resolveMode")}
                  className="w-full"
                  value={kind}
                  onChange={(k) => {
                    setKind(k);
                    setRepair(null);
                    if (k === "rip32" && xrefText.trim() === "") setXrefText("3");
                  }}
                  options={[
                    { value: "rip32", label: t("signature.rip") },
                    { value: "direct", label: t("signature.direct") },
                  ]}
                />
              </Field>
              <Field label={t("signature.addend")}>
                <OffsetInput
                  value={addend}
                  onChange={(value) => {
                    setAddend(value);
                    setRepair(null);
                  }}
                  ariaLabel={t("signature.addendAria")}
                  className="px-1.5 text-[11px]"
                />
              </Field>
            </div>
            {kind === "rip32" ? (
              <Field label={t("signature.xrefLabel")} htmlFor="sig-xref" error={xrefInvalid ? t("signature.xrefOverrun") : undefined} hint={t("signature.xrefHint")}>
                <Input
                  id="sig-xref"
                  type="number"
                  min={0}
                  max={Math.max(0, tokens.length - 4)}
                  value={xrefText}
                  onChange={(e) => {
                    setXrefText(e.target.value);
                    setRepair(null);
                  }}
                  invalid={xrefInvalid}
                  className="w-[92px] px-1.5 text-center font-mono text-[11.5px]"
                />
              </Field>
            ) : null}
            <div className="rounded-lg border border-line bg-surface-2/50 px-2.5 py-2 font-mono text-[10.5px] text-muted">{formula}</div>
            <div className="grid grid-cols-[1fr_110px] gap-2.5">
              <Field label={t("signature.module")} htmlFor="sig-module">
                <Input id="sig-module" mono value={moduleName} onChange={(e) => setModuleName(e.target.value)} placeholder={processName} />
              </Field>
              <div className="flex items-end">
                <Button variant="ghost" size="sm" className="w-full" onClick={applyPresetChain} disabled={!preset}>
                  {t("signature.usePreset")}
                </Button>
              </div>
            </div>
            {error ? <p className="text-[10.5px] leading-snug text-danger">{error}</p> : null}
            <Button variant="default" className="w-full" onClick={() => void run()} loading={busy} disabled={Boolean(patternError) || xrefInvalid}>
              <Play className="size-3.5" />
              {t("signature.test")}
            </Button>
          </div>
        </Card>

        {preset && preset.sigset.length > 0 ? (
          <Card>
            <div className="flex items-center justify-between px-4 pb-2 pt-3.5">
              <SectionLabel>{t("signature.fromPreset", { name: preset.name })}</SectionLabel>
              <Sparkles className="size-3.5 text-faint" />
            </div>
            <div className="px-4 pb-4">
              <p className="mb-2 text-[11px] leading-relaxed text-muted">{t("signature.fromPresetBody")}</p>
              <div className="flex flex-wrap gap-1.5">
                {preset.sigset.map((sig) => (
                  <button
                    key={sig.id}
                    type="button"
                    onClick={() => applyPresetSig(sig)}
                    className="inline-flex h-6 items-center gap-1.5 rounded-md border border-line bg-surface-2 px-2 text-[10.5px] text-muted transition-colors hover:border-accent/40 hover:text-fg"
                  >
                    <CircleDot className="size-3 text-accent-2" />
                    {sig.label}
                  </button>
                ))}
              </div>
              <div className="mt-3 border-t border-line pt-3">
                <Button variant="secondary" size="sm" className="w-full" onClick={() => void repairSignature()} loading={busy} disabled={Boolean(patternError) || xrefInvalid}>
                  <Wrench className="size-3.5" />
                  {t("signature.repair")}
                </Button>
                <p className="mt-1.5 text-[10.5px] leading-relaxed text-faint">{t("signature.repairHint")}</p>
                {repair ? (
                  <p
                    role="status"
                    className={cn(
                      "mt-2 rounded-lg border px-2.5 py-2 text-[11px] leading-snug",
                      repair.ok ? "border-ok/30 bg-ok/10 text-ok" : "border-warn/30 bg-warn/10 text-warn",
                    )}
                  >
                    {repair.text}
                  </p>
                ) : null}
              </div>
            </div>
          </Card>
        ) : null}

        <Card>
          <div className="px-4 pb-2 pt-3.5">
            <SectionLabel>{t("signature.grammar")}</SectionLabel>
          </div>
          <ul className="space-y-1.5 px-4 pb-4 font-mono text-[10.5px] text-muted">
            <li>
              <span className="text-fg/80">48 8B 05</span> — {t("signature.grammarExact")}
            </li>
            <li>
              <span className="text-accent-2">??</span> / <span className="text-accent-2">?</span> — {t("signature.grammarWild")}
            </li>
            <li>
              <span className="text-warn">?F</span> — {t("signature.grammarNibbleLow")} · <span className="text-warn">F?</span> — {t("signature.grammarNibbleHigh")}
            </li>
            <li className="pt-1 text-faint">{t("signature.grammarNote")}</li>
          </ul>
        </Card>
      </div>

      <Card className="flex min-h-0 flex-col overflow-hidden">
        <div className="flex items-center gap-3 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2">
            <FlaskConical className="size-4 text-accent-2" />
            <span className="text-[13px] font-semibold text-fg">{t("signature.preview")}</span>
          </div>
          {result ? (
            <Badge variant={result.ok ? (result.matchCount === 1 ? "ok" : "warn") : "danger"}>{t("signature.matches", { n: result.matchCount })}</Badge>
          ) : null}
          <div className="ml-auto font-mono text-[10px] text-faint">{result ? t("signature.previewMeta", { took: result.tookMs.toFixed(2), shown: result.shown }) : ""}</div>
        </div>

        {!result ? (
          <div className="flex min-h-0 flex-1 items-center justify-center p-6">
            <EmptyState
              className="w-full max-w-[560px] border-solid bg-surface-2/30"
              icon={<CircleDot />}
              title={t("signature.nothingTitle")}
              description={t("signature.nothingBody", { module: moduleName || processName })}
              action={
                <Button variant="default" onClick={() => void run()} loading={busy} disabled={Boolean(patternError) || xrefInvalid}>
                  <Play className="size-3.5" />
                  {t("signature.testCurrent")}
                </Button>
              }
            />
          </div>
        ) : (
          <div className="scroll-thin min-h-0 flex-1 overflow-y-auto p-4">
            <div className="mb-4 flex items-center gap-5 rounded-2xl border border-line bg-surface-2/40 p-4">
              <RingGauge value={Math.round(result.confidence * 100)} size={96} stroke={8} tone={result.matchCount === 1 ? "ok" : result.matchCount > 0 ? "warn" : "danger"} aria-label={t("signature.confidenceAria", { value: Math.round(result.confidence * 100) })}>
                <span className="font-mono text-[20px] font-semibold leading-none tracking-[-0.03em] text-fg">{Math.round(result.confidence * 100)}%</span>
                <span className="mt-1 text-[9px] font-semibold uppercase tracking-[0.12em] text-faint">{t("signature.confidence")}</span>
              </RingGauge>
              <div className="min-w-0 flex-1">
                <div className="text-[14px] font-semibold text-fg">
                  {result.ok ? (result.matchCount === 1 ? t("signature.unique") : t("signature.multi", { n: result.matchCount })) : t("signature.noMatch")}
                </div>
                <p className="mt-1 max-w-[560px] text-[11.5px] leading-relaxed text-muted">
                  {result.ok ? (result.matchCount === 1 ? t("signature.uniqueBody") : t("signature.multiBody")) : result.error ?? t("signature.noMatchBody")}
                </p>
                {result.warnings.length > 0 ? (
                  <p className="mt-1.5 text-[10.5px] leading-relaxed text-warn">{result.warnings.join(" ")}</p>
                ) : null}
                {result.resolvedHex ? (
                  <div className="mt-2 flex flex-wrap items-center gap-2">
                    <span className="text-[10.5px] text-faint">{t("signature.firstResolves")}</span>
                    <MonoChip className="border-accent-2/30 bg-accent-2/10 text-accent-2">{result.resolvedHex}</MonoChip>
                  </div>
                ) : null}
              </div>
            </div>

            {result.matches.length === 0 ? (
              <p className="rounded-xl border border-dashed border-line-strong px-4 py-6 text-center text-[11.5px] leading-relaxed text-muted">
                {t("signature.noBytes", { module: moduleName || processName })}
              </p>
            ) : (
              <ul className="space-y-2">
                {result.matches.map((match, i) => (
                  <li key={match.matchAddressHex} className="rounded-xl border border-line bg-surface-2/40 p-3">
                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                      <span className="flex size-6 items-center justify-center rounded-md border border-line bg-surface font-mono text-[10px] text-faint">{i + 1}</span>
                      <span className="font-mono text-[12px] text-fg">{match.matchAddressHex}</span>
                      <span className="text-faint">→</span>
                      {match.resolvedHex ? (
                        <span className="rounded-md border border-accent-2/25 bg-accent-2/[0.08] px-1.5 py-0.5 font-mono text-[11.5px] text-accent-2">{match.resolvedHex}</span>
                      ) : (
                        <span className="text-[11px] text-faint">{t("signature.noResolvedShort")}</span>
                      )}
                      {match.disp !== null ? (
                        <span className="font-mono text-[10.5px] text-faint">
                          {t("signature.disp")} {match.disp < 0 ? "-" : "+"}0x{Math.abs(match.disp).toString(16).toUpperCase()}
                        </span>
                      ) : null}
                      <span className="ml-auto font-mono text-[10px] text-faint">{t("signature.offset", { hex: match.offsetHex })}</span>
                    </div>
                    <pre className={cn("scroll-thin mt-2 overflow-x-auto rounded-lg border border-line bg-[#0c0c12] px-2.5 py-2 font-mono text-[10.5px] leading-relaxed tracking-tight text-muted")}>
                      {match.previewHex}
                    </pre>
                  </li>
                ))}
                {result.matchCount > result.shown ? (
                  <li className="pt-1 text-center text-[11px] text-faint">{t("signature.more", { n: result.matchCount - result.shown })}</li>
                ) : null}
              </ul>
            )}
          </div>
        )}
      </Card>
    </div>
  );
}
