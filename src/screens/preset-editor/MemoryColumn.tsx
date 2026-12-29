import { Check, Eye, Plus, RefreshCw, ShieldAlert, X } from "lucide-react";
import { Card, SectionLabel } from "@/ui/card";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { Field, Input } from "@/ui/input";
import { Select, Switch } from "@/ui/controls";
import { Skeleton, StatusDot } from "@/ui/misc";
import { AobTokens, ItemHeader, MonoChip, OffsetInput, RoleBadge } from "@/components/editor-inputs";
import type { ChainRole, Layout, PointerChain, SignatureDef, SignatureKind } from "@/schemas";
import { cn, formatTime, hex, offsetHex } from "@/lib/utils";
import { AobPatternSchema, tokenizeAob } from "@/schemas";
import { issueFor, issuesUnder, type ColumnProps, type VerifyState } from "./shared";
import { t } from "@/i18n";
import { localizeIssueMessage } from "@/i18n/issues";

const ROLE_OPTIONS: Array<{ value: ChainRole; labelKey: string }> = [
  { value: "entityList", labelKey: "presets.roleEntityList" },
  { value: "localPlayer", labelKey: "presets.roleLocalPlayer" },
  { value: "viewMatrix", labelKey: "presets.roleViewMatrix" },
  { value: "custom", labelKey: "presets.roleCustom" },
];

const KIND_OPTIONS: Array<{ value: SignatureKind; labelKey: string }> = [
  { value: "rip32", labelKey: "presets.kindRip32" },
  { value: "direct", labelKey: "presets.kindDirect" },
];

function signatureFormula(sig: SignatureDef): string {
  if (sig.kind === "rip32") {
    return `addr = match + ${sig.xrefOffset ?? 0} + 4 + disp32${sig.addend === 0 ? "" : ` ${offsetHex(sig.addend)}`}`;
  }
  return `addr = match${sig.addend === 0 ? "" : ` ${offsetHex(sig.addend)}`}`;
}

export function chainExpression(chain: PointerChain): string {
  let out = `sig(${chain.signatureId})`;
  if (chain.baseOffset !== 0) out += ` ${offsetHex(chain.baseOffset)}`;
  chain.steps.forEach((step) => {
    if (step.deref) out += " → deref";
    if (step.offset !== 0) out += ` ${offsetHex(step.offset)}`;
  });
  if (chain.countOffset !== undefined) {
    out += ` · u32 count @ ${offsetHex(chain.countOffset)}${chain.maxSlots !== undefined ? ` (max ${chain.maxSlots})` : ""}`;
  }
  return out;
}

function nextId(prefix: string, existing: string[]): string {
  for (let i = existing.length + 1; i < 1000; i += 1) {
    const id = `${prefix}_${i}`;
    if (!existing.includes(id)) return id;
  }
  return `${prefix}_${Date.now()}`;
}

function VerifyPanel({ draft, verify, onReverify }: { draft: ColumnProps["draft"]; verify: VerifyState; onReverify: () => void }) {
  const report = verify.report;
  const okSig = report?.signatures.filter((s) => s.ok).length ?? 0;
  const okChain = report?.chains.filter((c) => c.ok).length ?? 0;
  const pending = !report && verify.status !== "verifying" && verify.status !== "error";
  return (
    <Card className="overflow-hidden">
      <div className={cn("flex items-center justify-between gap-2 px-4", pending ? "py-2.5" : "pb-2.5 pt-3.5")}>
        <div className="flex min-w-0 items-center gap-2">
          <SectionLabel>{t("presets.verifyTitle")}</SectionLabel>
          {verify.status === "verifying" ? (
            <span className="inline-flex items-center gap-1.5 text-[10.5px] text-accent-2">
              <span className="size-3 animate-spin rounded-full border border-accent-2/40 border-t-accent-2" />
              {t("presets.verifyResolving")}
            </span>
          ) : report && !report.skippedMemory ? (
            <Badge variant={report.ok ? "ok" : "danger"}>
              {t("presets.verifyCounts", { sigOk: okSig, sigTotal: report.signatures.length, chainOk: okChain, chainTotal: report.chains.length })}
            </Badge>
          ) : (
            <Badge variant="muted">
              {draft.provider === "cv" ? t("presets.verifyNotApplicable") : t("presets.verifyNotVerified", { sigs: draft.sigset.length, chains: draft.chains.length })}
            </Badge>
          )}
        </div>
        <div className="flex items-center gap-1.5">
          <Button variant="ghost" size="icon-xs" aria-label={t("presets.verifyNow")} title={t("presets.verifyNow")} onClick={onReverify} loading={verify.status === "verifying"}>
            {verify.status === "verifying" ? null : <RefreshCw className="size-3" />}
          </Button>
        </div>
      </div>

      {pending && draft.provider !== "cv" ? null : draft.provider === "cv" ? (
        <p className="mx-4 mb-4 rounded-lg border border-accent-2/20 bg-accent-2/[0.05] px-2.5 py-2 text-[11px] leading-relaxed text-[#a5e9f5]">
          {t("presets.verifyCvNotePrefix")}<span className="font-mono">{draft.process}</span>{t("presets.verifyCvNoteSuffix")}
        </p>
      ) : verify.status === "verifying" && !report ? (
        <div className="space-y-2 px-4 pb-4">
          <Skeleton className="h-3 w-2/3" />
          <Skeleton className="h-3 w-1/2" />
          <Skeleton className="h-3 w-3/5" />
          <p className="pt-1 text-[10.5px] text-faint">{t("presets.verifyScanning", { count: draft.sigset.length })}</p>
        </div>
      ) : verify.status === "error" ? (
        <p className="mx-4 mb-4 rounded-lg border border-danger/25 bg-danger/[0.06] px-2.5 py-2 text-[11px] text-danger">{verify.error ?? t("presets.verifyFailed")}</p>
      ) : report ? (
        <div className="space-y-2.5 px-4 pb-4">
          {report.skippedMemory ? (
            <p className="rounded-lg border border-accent-2/20 bg-accent-2/[0.05] px-2.5 py-2 text-[11px] leading-relaxed text-[#a5e9f5]">{report.note}</p>
          ) : !report.process.found ? (
            <div className="rounded-lg border border-warn/25 bg-warn/[0.06] px-2.5 py-2">
              <p className="text-[11.5px] font-medium text-warn">{t("presets.gameNotFound")}</p>
              <p className="mt-0.5 text-[11px] leading-relaxed text-[#f5d48a]">
                {t("presets.gameNotRunningPrefix")}<span className="font-mono">{report.process.name}</span>{t("presets.gameNotRunningSuffix")}
              </p>
            </div>
          ) : (
            <>
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[10.5px] text-muted">
                <span className="inline-flex items-center gap-1.5">
                  <StatusDot tone={report.process.simulated ? "cyan" : "ok"} />
                  <span className="font-mono">{report.process.name}</span>
                  <span className="text-faint">{report.process.simulated ? t("common.simulated") : `pid ${report.process.pid ?? "?"}`}</span>
                </span>
                {report.module.found ? (
                  <span className="font-mono text-faint">
                    {report.module.name} @ {report.module.baseHex} · {Math.round((report.module.size ?? 0) / 1024)} KiB
                  </span>
                ) : (
                  <span className="text-danger">{t("presets.moduleNotFound", { name: report.module.name })}</span>
                )}
              </div>
              {report.warnings.length > 0 ? (
                <div className="rounded-lg border border-warn/25 bg-warn/[0.06] px-2.5 py-2">
                  {report.warnings.map((warning) => (
                    <p key={warning} className="text-[10.5px] leading-relaxed text-[#f5d48a]">
                      {warning}
                    </p>
                  ))}
                </div>
              ) : null}
              <div className="space-y-1.5">
                {report.signatures.map((sig) => (
                  <div key={sig.id} className={cn("rounded-lg border px-2 py-1.5", sig.ok ? "border-line bg-surface-2/40" : "border-danger/25 bg-danger/[0.05]")}>
                    <div className="flex items-center gap-2">
                      {sig.ok ? <Check className="size-3 shrink-0 text-ok" /> : <X className="size-3 shrink-0 text-danger" />}
                      <span className="truncate text-[11.5px] font-medium text-fg">{sig.label}</span>
                      <span className="truncate font-mono text-[10px] text-faint">{sig.id}</span>
                      <span className="ml-auto shrink-0">
                        {sig.ok ? (
                          <span className="font-mono text-[10.5px] text-accent-2">{sig.addressHex}</span>
                        ) : (
                          <Badge variant="danger">{t("presets.missing")}</Badge>
                        )}
                      </span>
                    </div>
                    {sig.ok ? (
                      <div className="mt-0.5 flex items-center gap-2 pl-5 font-mono text-[10px] text-faint">
                        <span>{sig.matchCount === 1 ? t("presets.matchCountOne") : t("presets.matchCountMany", { count: sig.matchCount })}</span>
                        {sig.disp !== null ? <span>disp32 {sig.disp < 0 ? `-0x${Math.abs(sig.disp).toString(16).toUpperCase()}` : `+0x${sig.disp.toString(16).toUpperCase()}`}</span> : null}
                        <span>@ {sig.matchAddressHex}</span>
                      </div>
                    ) : (
                      <p className="mt-0.5 pl-5 text-[10.5px] leading-snug text-[#fca5a5]">{sig.error}</p>
                    )}
                  </div>
                ))}
                {report.signatures.length === 0 ? <p className="text-[11px] text-faint">{t("presets.noSignaturesDefined")}</p> : null}
              </div>
              <div className="space-y-1.5">
                {report.chains.map((chain) => (
                  <div key={chain.id} className={cn("rounded-lg border px-2 py-1.5", chain.ok ? "border-line bg-surface-2/40" : "border-danger/25 bg-danger/[0.05]")}>
                    <div className="flex items-center gap-2">
                      {chain.ok ? <Check className="size-3 shrink-0 text-ok" /> : <X className="size-3 shrink-0 text-danger" />}
                      <RoleBadge role={chain.role} />
                      <span className="truncate text-[11.5px] font-medium text-fg">{chain.label}</span>
                      <span className="ml-auto shrink-0 font-mono text-[10.5px] text-accent-2">{chain.ok ? chain.addressHex : "—"}</span>
                    </div>
                    {chain.ok && chain.hopsHex.length > 0 ? (
                      <p className="mt-0.5 truncate pl-5 font-mono text-[10px] text-faint">{chain.hopsHex.join(" → ")}</p>
                    ) : null}
                    {!chain.ok ? <p className="mt-0.5 pl-5 text-[10.5px] leading-snug text-[#fca5a5]">{chain.error}</p> : null}
                  </div>
                ))}
              </div>
              {!report.ok && report.firstFault ? (
                <div className="flex gap-2 rounded-lg border border-danger/25 bg-danger/[0.06] px-2.5 py-2">
                  <ShieldAlert className="mt-0.5 size-3.5 shrink-0 text-danger" />
                  <div>
                    <p className="text-[11px] font-medium text-danger">{t("presets.firstFault")}</p>
                    <p className="mt-0.5 break-words text-[11px] leading-relaxed text-[#fca5a5]">{report.firstFault}</p>
                    <p className="mt-1 text-[10.5px] leading-relaxed text-faint">{t("presets.firstFaultHint")}</p>
                  </div>
                </div>
              ) : null}
            </>
          )}
          <div className="flex items-center justify-between pt-0.5 font-mono text-[10px] text-faint">
            <span>{t("presets.tookMs", { ms: report.tookMs.toFixed(2) })}</span>
            {verify.at ? <span>{t("presets.checkedAt", { time: formatTime(new Date(verify.at).toISOString()) })}</span> : null}
          </div>
        </div>
      ) : null}
    </Card>
  );
}

export function MemoryColumn({ draft, issues, onChange, verify, onReverify }: ColumnProps & { verify: VerifyState; onReverify: () => void }) {
  const cv = draft.provider === "cv";
  const sigIds = draft.sigset.map((s) => s.id);

  const updateSig = (index: number, patch: Partial<SignatureDef>) => {
    onChange({ ...draft, sigset: draft.sigset.map((s, i) => (i === index ? { ...s, ...patch } : s)) });
  };

  const addSig = () => {
    const id = nextId("sig", sigIds);
    onChange({
      ...draft,
      sigset: [...draft.sigset, { id, label: t("presets.newSignature"), pattern: "48 8B 05 ?? ?? ?? ?? 48 85 C0", kind: "rip32", xrefOffset: 3, addend: 0 }],
    });
  };

  const removeSig = (index: number) => {
    const removed = draft.sigset[index];
    const remaining = draft.sigset.filter((_, i) => i !== index);
    onChange({
      ...draft,
      sigset: remaining,
      chains: draft.chains.map((c) => (removed && c.signatureId === removed.id ? { ...c, signatureId: remaining[0]?.id ?? "" } : c)),
    });
  };

  const updateChain = (index: number, patch: Partial<PointerChain>) => {
    onChange({ ...draft, chains: draft.chains.map((c, i) => (i === index ? { ...c, ...patch } : c)) });
  };

  const clearChainDynamic = (index: number) => {
    onChange({
      ...draft,
      chains: draft.chains.map((c, i) => {
        if (i !== index) return c;
        const { countOffset: _countOffset, maxSlots: _maxSlots, ...fixed } = c;
        return fixed;
      }),
    });
  };

  const addChain = () => {
    const id = nextId("chain", draft.chains.map((c) => c.id));
    const usedRoles = new Set(draft.chains.map((c) => c.role));
    const role: ChainRole = !usedRoles.has("entityList") ? "entityList" : !usedRoles.has("localPlayer") ? "localPlayer" : !usedRoles.has("viewMatrix") ? "viewMatrix" : "custom";
    onChange({
      ...draft,
      chains: [...draft.chains, { id, role, label: role === "custom" ? t("presets.newChain") : t(ROLE_OPTIONS.find((r) => r.value === role)?.labelKey ?? "presets.newChain"), signatureId: sigIds[0] ?? "", baseOffset: 0, steps: [{ offset: 0, deref: true }] }],
    });
  };

  const removeChain = (index: number) => onChange({ ...draft, chains: draft.chains.filter((_, i) => i !== index) });

  const addStep = (chainIndex: number) => {
    const chain = draft.chains[chainIndex];
    if (!chain || chain.steps.length >= 16) return;
    updateChain(chainIndex, { steps: [...chain.steps, { offset: 0, deref: false }] });
  };

  const updateStep = (chainIndex: number, stepIndex: number, patch: { offset?: number; deref?: boolean }) => {
    const chain = draft.chains[chainIndex];
    if (!chain) return;
    updateChain(chainIndex, { steps: chain.steps.map((s, i) => (i === stepIndex ? { ...s, ...patch } : s)) });
  };

  const removeStep = (chainIndex: number, stepIndex: number) => {
    const chain = draft.chains[chainIndex];
    if (!chain) return;
    updateChain(chainIndex, { steps: chain.steps.filter((_, i) => i !== stepIndex) });
  };

  const setLayout = (patch: Partial<Layout>) => onChange({ ...draft, layout: { ...draft.layout, ...patch } });
  const setBones = (bones: typeof draft.bones) => onChange({ ...draft, bones });

  const roleIssues = issues.filter((i) => i.path === "chains");

  return (
    <div className="flex flex-col gap-3 pb-2">
      <VerifyPanel draft={draft} verify={verify} onReverify={onReverify} />

      {cv ? (
        <Card>
          <div className="flex flex-col items-start gap-2.5 px-4 py-4">
            <div className="flex items-center gap-2 text-accent-2">
              <Eye className="size-4" />
              <span className="text-[13px] font-semibold text-fg">{t("presets.memDisabledTitle")}</span>
            </div>
            <p className="text-[11.5px] leading-relaxed text-muted">
              {t("presets.memDisabledPrefix")}<span className="font-medium text-accent-2">CV</span>{t("presets.memDisabledSuffix")}
            </p>
            <Button variant="secondary" size="sm" onClick={() => onChange({ ...draft, provider: "mem" })}>
              {t("presets.switchToMem")}
            </Button>
          </div>
        </Card>
      ) : (
        <>
          <Card>
            <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
              <SectionLabel>{t("presets.signaturesSection", { count: draft.sigset.length })}</SectionLabel>
              <Button variant="ghost" size="xs" onClick={addSig} disabled={draft.sigset.length >= 16}>
                <Plus className="size-3" />
                {t("presets.addSignature")}
              </Button>
            </div>
            <div className="space-y-2 px-4 pb-4">
              {draft.sigset.length === 0 ? (
                <p className="rounded-lg border border-dashed border-line-strong px-3 py-3 text-[11px] leading-relaxed text-muted">
                  {t("presets.noSigPrefix")}<span className="font-mono text-fg/80">{draft.module}</span>{t("presets.noSigSuffix")}
                </p>
              ) : null}
              {draft.sigset.map((sig, index) => {
                const patternIssue = issueFor(issues, `sigset.${index}.pattern`);
                const labelIssue = issueFor(issues, `sigset.${index}.label`);
                const xrefIssue = issueFor(issues, `sigset.${index}.xrefOffset`);
                const tokenCount = tokenizeAob(sig.pattern).length;
                const patternValid = AobPatternSchema.safeParse(sig.pattern).success;
                return (
                  <div key={sig.id} className="space-y-2 rounded-xl border border-line bg-surface-2/40 p-2.5">
                    <ItemHeader onRemove={() => removeSig(index)} removeLabel={t("presets.removeSignature", { label: sig.label })}>
                      <MonoChip className="shrink-0" title={sig.id}>
                        {sig.id}
                      </MonoChip>
                      <Input
                        value={sig.label}
                        onChange={(e) => updateSig(index, { label: e.target.value })}
                        aria-label={t("presets.sigLabelAria", { index: index + 1 })}
                        invalid={Boolean(labelIssue)}
                        className="h-7 min-w-0 flex-1 text-[12px]"
                      />
                      <Select<SignatureKind>
                        aria-label={t("presets.sigKindAria", { index: index + 1 })}
                        value={sig.kind}
                        onValueChange={(kind) => updateSig(index, { kind, xrefOffset: kind === "rip32" ? (sig.xrefOffset ?? 3) : null })}
                        options={KIND_OPTIONS.map((k) => ({ value: k.value, label: t(k.labelKey) }))}
                        className="h-7 w-[110px] shrink-0 text-[11px]"
                      />
                    </ItemHeader>
                    <Input
                      value={sig.pattern}
                      mono
                      spellCheck={false}
                      autoComplete="off"
                      onChange={(e) => updateSig(index, { pattern: e.target.value })}
                      aria-label={t("presets.sigPatternAria", { index: index + 1 })}
                      placeholder="48 8B 05 ?? ?? ?? ?? 48 85 C0"
                      invalid={Boolean(patternIssue)}
                      className="h-8 text-[11.5px]"
                    />
                    {patternIssue ? (
                      <p className="text-[10.5px] text-danger">{patternIssue}</p>
                    ) : (
                      <div className="flex items-center gap-2">
                        <AobTokens pattern={sig.pattern} />
                        <span className="ml-auto shrink-0 font-mono text-[9.5px] text-faint">{tokenCount} B</span>
                      </div>
                    )}
                    <div className="flex flex-wrap items-end gap-x-3 gap-y-1.5">
                      {sig.kind === "rip32" ? (
                        <label className="flex items-center gap-1.5 text-[10.5px] text-muted">
                          {t("presets.disp32At")}
                          <Input
                            type="number"
                            min={0}
                            max={Math.max(0, tokenCount - 4)}
                            value={sig.xrefOffset ?? ""}
                            onChange={(e) => updateSig(index, { xrefOffset: e.target.value === "" ? null : Math.max(0, Math.trunc(Number(e.target.value))) })}
                            aria-label={t("presets.sigDispAria", { index: index + 1 })}
                            invalid={Boolean(xrefIssue)}
                            className="h-7 w-[58px] px-1.5 text-center font-mono text-[11px]"
                          />
                        </label>
                      ) : null}
                      <label className="flex items-center gap-1.5 text-[10.5px] text-muted">
                        {t("presets.addendLabel")}
                        <OffsetInput value={sig.addend} onChange={(addend) => updateSig(index, { addend })} ariaLabel={t("presets.sigAddendAria", { index: index + 1 })} className="h-7 w-[86px] text-[11px]" />
                      </label>
                      <span className="ml-auto max-w-full truncate font-mono text-[10px] text-faint" title={signatureFormula(sig)}>
                        {patternValid ? signatureFormula(sig) : t("presets.invalidPattern")}
                      </span>
                    </div>
                    {xrefIssue ? <p className="text-[10.5px] text-danger">{xrefIssue}</p> : null}
                  </div>
                );
              })}
            </div>
          </Card>

          <Card>
            <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
              <SectionLabel>{t("presets.chainsSection", { count: draft.chains.length })}</SectionLabel>
              <Button variant="ghost" size="xs" onClick={addChain} disabled={draft.chains.length >= 16}>
                <Plus className="size-3" />
                {t("presets.addChain")}
              </Button>
            </div>
            {roleIssues.length > 0 ? (
              <ul className="mx-4 mb-2 space-y-1 rounded-lg border border-danger/25 bg-danger/[0.05] px-2.5 py-2">
                {roleIssues.map((issue, i) => (
                  <li key={i} className="text-[10.5px] text-[#fca5a5]">
                    {localizeIssueMessage(issue.message)}
                  </li>
                ))}
              </ul>
            ) : null}
            <div className="space-y-2 px-4 pb-4">
              {draft.chains.map((chain, ci) => {
                const stepIssues = issuesUnder(issues, `chains.${ci}.steps`);
                return (
                  <div key={chain.id} className="space-y-2 rounded-xl border border-line bg-surface-2/40 p-2.5">
                    <ItemHeader onRemove={() => removeChain(ci)} removeLabel={t("presets.removeChain", { label: chain.label })}>
                      <RoleBadge role={chain.role} />
                      <Input
                        value={chain.label}
                        onChange={(e) => updateChain(ci, { label: e.target.value })}
                        aria-label={t("presets.chainLabelAria", { index: ci + 1 })}
                        invalid={Boolean(issueFor(issues, `chains.${ci}.label`))}
                        className="h-7 min-w-0 flex-1 text-[12px]"
                      />
                    </ItemHeader>
                    <div className="grid grid-cols-[minmax(0,1fr)_84px_96px] gap-1.5">
                      <Field label={t("presets.fieldSignature")} htmlFor={`chain-sig-${ci}`}>
                        <Select
                          id={`chain-sig-${ci}`}
                          value={sigIds.includes(chain.signatureId) ? chain.signatureId : ""}
                          onValueChange={(signatureId) => updateChain(ci, { signatureId })}
                          placeholder={t("presets.pickSignature")}
                          options={draft.sigset.map((s) => ({ value: s.id, label: `${s.label} · ${s.id}` }))}
                          invalid={Boolean(issueFor(issues, `chains.${ci}.signatureId`))}
                          className="text-[11.5px]"
                        />
                      </Field>
                      <Field label={t("presets.fieldBaseOffset")} htmlFor={`chain-base-${ci}`}>
                        <OffsetInput id={`chain-base-${ci}`} value={chain.baseOffset} onChange={(baseOffset) => updateChain(ci, { baseOffset })} ariaLabel={t("presets.chainBaseAria", { index: ci + 1 })} className="px-1.5 text-[11px]" />
                      </Field>
                      <Field label={t("presets.fieldRole")} htmlFor={`chain-role-${ci}`}>
                        <Select<ChainRole>
                          id={`chain-role-${ci}`}
                          value={chain.role}
                          onValueChange={(role) => updateChain(ci, role === "entityList" ? { role } : { role, countOffset: undefined, maxSlots: undefined })}
                          options={ROLE_OPTIONS.map((r) => ({ value: r.value, label: t(r.labelKey) }))}
                          className="text-[11.5px]"
                        />
                      </Field>
                    </div>
                    {chain.role === "entityList" ? (
                      <div className="grid grid-cols-2 gap-1.5">
                        <Field label={t("presets.fieldCountOffset")} htmlFor={`chain-count-${ci}`} error={issueFor(issues, `chains.${ci}.countOffset`)}>
                          {chain.countOffset === undefined ? (
                            <Button
                              variant="ghost"
                              size="xs"
                              onClick={() => updateChain(ci, { countOffset: 0 })}
                              aria-label={t("presets.enableDynamicCountAria", { index: ci + 1 })}
                              className="h-8 w-full justify-start px-1.5 font-mono text-[10.5px] text-faint"
                            >
                              {t("presets.fixedSlots", { count: draft.layout.entityCount })}
                            </Button>
                          ) : (
                            <div className="flex items-center gap-1">
                              <OffsetInput
                                id={`chain-count-${ci}`}
                                value={chain.countOffset}
                                onChange={(countOffset) => updateChain(ci, { countOffset })}
                                ariaLabel={t("presets.chainCountAria", { index: ci + 1 })}
                                invalid={Boolean(issueFor(issues, `chains.${ci}.countOffset`))}
                                className="min-w-0 flex-1 px-1.5 text-[11px]"
                              />
                              <button
                                type="button"
                                aria-label={t("presets.useFixedSlotsAria", { index: ci + 1 })}
                                title={t("presets.backToFixedTitle")}
                                onClick={() => clearChainDynamic(ci)}
                                className="flex size-6 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-danger/10 hover:text-danger"
                              >
                                <X className="size-3" />
                              </button>
                            </div>
                          )}
                        </Field>
                        <Field label={t("presets.fieldMaxSlots")} htmlFor={`chain-max-${ci}`} error={issueFor(issues, `chains.${ci}.maxSlots`)}>
                          <Input
                            id={`chain-max-${ci}`}
                            type="number"
                            min={1}
                            max={4096}
                            disabled={chain.countOffset === undefined}
                            placeholder={`${draft.layout.entityCount}`}
                            value={chain.maxSlots ?? ""}
                            onChange={(e) => {
                              const raw = e.target.value;
                              const parsed = raw === "" ? undefined : Math.max(1, Math.min(4096, Math.trunc(Number(raw) || 1)));
                              updateChain(ci, { maxSlots: parsed });
                            }}
                            aria-label={t("presets.chainMaxSlotsAria", { index: ci + 1 })}
                            invalid={Boolean(issueFor(issues, `chains.${ci}.maxSlots`))}
                            className="h-8 px-1.5 text-right font-mono text-[11px]"
                          />
                        </Field>
                      </div>
                    ) : null}
                    <div className="space-y-1">
                      {chain.steps.map((step, si) => (
                        <div key={si} className="flex items-center gap-2">
                          <span className="w-3 shrink-0 text-right font-mono text-[10px] text-faint">{si + 1}</span>
                          <Switch checked={step.deref} onCheckedChange={(deref) => updateStep(ci, si, { deref })} aria-label={t("presets.stepDerefAria", { step: si + 1 })} />
                          <span className={cn("w-[74px] shrink-0 text-[10.5px]", step.deref ? "text-[#c3b5ff]" : "text-muted")}>{step.deref ? t("presets.stepDeref") : t("presets.stepAddOffset")}</span>
                          <OffsetInput value={step.offset} onChange={(offset) => updateStep(ci, si, { offset })} ariaLabel={t("presets.chainStepOffsetAria", { chain: ci + 1, step: si + 1 })} invalid={Boolean(issueFor(issues, `chains.${ci}.steps.${si}.offset`))} className="flex-1 px-1.5 text-[11px]" />
                          <button
                            type="button"
                            aria-label={t("presets.removeStepAria", { step: si + 1, label: chain.label })}
                            onClick={() => removeStep(ci, si)}
                            className="flex size-6 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-danger/10 hover:text-danger"
                          >
                            <X className="size-3" />
                          </button>
                        </div>
                      ))}
                    </div>
                    {stepIssues.map((issue, i) => (
                      <p key={i} className="text-[10.5px] text-danger">
                        {localizeIssueMessage(issue.message)}
                      </p>
                    ))}
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <Button variant="ghost" size="xs" onClick={() => addStep(ci)} disabled={chain.steps.length >= 16}>
                        <Plus className="size-3" />
                        {t("presets.addStep")}
                      </Button>
                      <MonoChip title={chainExpression(chain)} className="min-w-0 justify-end text-[10px] text-faint">
                        {chainExpression(chain)}
                      </MonoChip>
                    </div>
                  </div>
                );
              })}
              {draft.chains.length === 0 ? (
                <p className="rounded-lg border border-dashed border-line-strong px-3 py-3 text-[11px] leading-relaxed text-muted">
                  {t("presets.noChains")}
                </p>
              ) : null}
            </div>
          </Card>

          <Card>
            <div className="flex items-center justify-between px-4 pb-2.5 pt-3.5">
              <SectionLabel>{t("presets.sectionLayout")}</SectionLabel>
              <Badge variant="muted" className="font-mono text-[9px] normal-case tracking-normal">
                stride {hex(draft.layout.stride, 4)}
              </Badge>
            </div>
            <div className="grid grid-cols-3 gap-x-2.5 gap-y-2.5 px-4 pb-3">
              <Field label={t("presets.fieldStride")} htmlFor="lay-stride" error={issueFor(issues, "layout.stride")}>
                <OffsetInput id="lay-stride" value={draft.layout.stride} onChange={(stride) => setLayout({ stride })} ariaLabel={t("presets.entityStrideAria")} invalid={Boolean(issueFor(issues, "layout.stride"))} className="px-1.5 text-[11px]" />
              </Field>
              <Field label={t("presets.fieldCount")} htmlFor="lay-count" error={issueFor(issues, "layout.entityCount")}>
                <Input
                  id="lay-count"
                  type="number"
                  min={1}
                  max={1024}
                  value={draft.layout.entityCount}
                  onChange={(e) => setLayout({ entityCount: Math.max(1, Math.trunc(Number(e.target.value) || 1)) })}
                  invalid={Boolean(issueFor(issues, "layout.entityCount"))}
                  className="h-8 px-1.5 text-right font-mono text-[11px]"
                />
              </Field>
              <Field label={t("presets.fieldBoneStride")} htmlFor="lay-bstride" error={issueFor(issues, "layout.boneStride")}>
                <OffsetInput id="lay-bstride" value={draft.layout.boneStride} onChange={(boneStride) => setLayout({ boneStride })} ariaLabel={t("presets.boneMatrixStrideAria")} invalid={Boolean(issueFor(issues, "layout.boneStride"))} className="px-1.5 text-[11px]" />
              </Field>
              <Field label={t("presets.fieldHealth")} htmlFor="lay-health">
                <OffsetInput id="lay-health" value={draft.layout.health} onChange={(health) => setLayout({ health })} ariaLabel={t("presets.healthOffsetAria")} className="px-1.5 text-[11px]" />
              </Field>
              <Field label={t("presets.fieldTeam")} htmlFor="lay-team">
                <OffsetInput id="lay-team" value={draft.layout.team} onChange={(team) => setLayout({ team })} ariaLabel={t("presets.teamOffsetAria")} className="px-1.5 text-[11px]" />
              </Field>
              <Field label={t("presets.fieldSpotted")} htmlFor="lay-spotted">
                <OffsetInput id="lay-spotted" value={draft.layout.spotted} onChange={(spotted) => setLayout({ spotted })} ariaLabel={t("presets.spottedOffsetAria")} className="px-1.5 text-[11px]" />
              </Field>
              <Field label={t("presets.fieldBoneMatrixPtr")} htmlFor="lay-bone" className="col-span-1">
                <OffsetInput id="lay-bone" value={draft.layout.bonematrix} onChange={(bonematrix) => setLayout({ bonematrix })} ariaLabel={t("presets.boneMatrixPtrAria")} className="px-1.5 text-[11px]" />
              </Field>
              <div className="col-span-2 flex items-end">
                <p className="text-[10.5px] leading-snug text-faint">{t("presets.layoutNote")}</p>
              </div>
            </div>
            <div className="border-t border-line px-4 pb-3 pt-2.5">
              <div className="mb-2 flex items-center justify-between">
                <SectionLabel>{t("presets.sectionBones")}</SectionLabel>
                <Button
                  variant="ghost"
                  size="xs"
                  onClick={() => {
                    const used = new Set(draft.bones.map((b) => b.name));
                    let name = "spine";
                    let n = 1;
                    while (used.has(name)) name = `bone_${n++}`;
                    setBones([...draft.bones, { name, index: (draft.bones.at(-1)?.index ?? 0) + 1 }]);
                  }}
                  disabled={draft.bones.length >= 32}
                >
                  <Plus className="size-3" />
                  {t("presets.addBone")}
                </Button>
              </div>
              <div className="space-y-1.5">
                {draft.bones.map((bone, bi) => (
                  <div key={bi} className="flex items-center gap-2">
                    <Input
                      value={bone.name}
                      onChange={(e) => setBones(draft.bones.map((b, i) => (i === bi ? { ...b, name: e.target.value.toLowerCase().replace(/[^a-z0-9_]/g, "_") } : b)))}
                      aria-label={t("presets.boneNameAria", { index: bi + 1 })}
                      invalid={Boolean(issueFor(issues, `bones.${bi}.name`))}
                      className="h-7 flex-1 px-2 font-mono text-[11px]"
                    />
                    <Input
                      type="number"
                      min={0}
                      max={255}
                      value={bone.index}
                      onChange={(e) => setBones(draft.bones.map((b, i) => (i === bi ? { ...b, index: Math.max(0, Math.min(255, Math.trunc(Number(e.target.value) || 0))) } : b)))}
                      aria-label={t("presets.boneIndexAria", { index: bi + 1 })}
                      className="h-7 w-[64px] px-1.5 text-center font-mono text-[11px]"
                    />
                    <button
                      type="button"
                      aria-label={t("presets.removeBoneAria", { name: bone.name })}
                      onClick={() => setBones(draft.bones.filter((_, i) => i !== bi))}
                      disabled={draft.bones.length <= 1}
                      className="flex size-6 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-danger/10 hover:text-danger disabled:pointer-events-none disabled:opacity-30"
                    >
                      <X className="size-3" />
                    </button>
                  </div>
                ))}
              </div>
              {issuesUnder(issues, "bones").map((issue, i) => (
                <p key={i} className="mt-1.5 text-[10.5px] text-danger">
                  {localizeIssueMessage(issue.message)}
                </p>
              ))}
            </div>
          </Card>
        </>
      )}
    </div>
  );
}
