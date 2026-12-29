import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { motion } from "motion/react";
import { ArrowRight, Check, CircleDot, Crosshair, Layers, MonitorPlay, ShieldCheck, Sparkles } from "lucide-react";
import { BrandMark } from "@/layout/Sidebar";
import { Badge } from "@/ui/badge";
import { Button } from "@/ui/button";
import { useBootstrap } from "@/lib/queries";
import { api } from "@/lib/ipc";
import { useAppStore } from "@/stores/app";
import { t } from "@/i18n";
import { cn } from "@/lib/utils";

const STEP_KEYS = ["welcome", "arena", "ready"] as const;

/**
 * First-run onboarding: three screens, one primary action each. Screen 2
 * activates the bundled Arena preset (real local memory, no game needed) and
 * screen 3 marks onboarding done and opens the Radar ready to attach.
 */
export function OnboardingScreen() {
  const bootstrap = useBootstrap();
  const qc = useQueryClient();
  const navigate = useAppStore((s) => s.navigate);
  const settings = bootstrap.data?.settings ?? null;
  const presets = bootstrap.data?.presets ?? [];
  const catalog = bootstrap.data?.catalog ?? [];
  const arenaPreset = presets.find((p) => p.id === "preset_arena_default") ?? presets.find((p) => p.process.toLowerCase() === "aimforge-arena.exe") ?? null;
  const arenaEntry = catalog.find((c) => c.id === "arena") ?? null;

  const [step, setStep] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const presetActive = Boolean(arenaPreset && settings?.activePresetId === arenaPreset.id);

  async function loadArenaPreset() {
    if (busy) return;
    setError(null);
    if (!settings || !arenaPreset) {
      setError(t("onboarding.arena.missing"));
      return;
    }
    setBusy(true);
    try {
      await api.settingsSet({ ...settings, activeGameId: "arena", activePresetId: arenaPreset.id });
      await qc.invalidateQueries();
      setStep(2);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function finish() {
    if (busy) return;
    setError(null);
    if (!settings) return;
    setBusy(true);
    try {
      const now = new Date().toISOString();
      await api.settingsSet({
        ...settings,
        firstRunDone: true,
        onboardedAt: now,
        activeGameId: "arena",
        activePresetId: arenaPreset?.id ?? settings.activePresetId,
      });
      navigate("radar");
      await qc.invalidateQueries();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  }

  const stepLabel = t(`onboarding.steps.${STEP_KEYS[step]}`);

  return (
    <div className="relative flex h-full flex-col overflow-hidden bg-bg">
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0"
        style={{
          background:
            "radial-gradient(900px 520px at 78% -12%, rgba(124,92,255,0.22), transparent 60%), radial-gradient(700px 420px at 6% 108%, rgba(34,211,238,0.10), transparent 60%)",
        }}
      />
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0 opacity-[0.35]"
        style={{ backgroundImage: "radial-gradient(rgba(255,255,255,0.08) 1px, transparent 1px)", backgroundSize: "22px 22px", maskImage: "radial-gradient(700px 520px at 50% 40%, black, transparent 78%)" }}
      />

      <header className="relative z-10 flex items-center gap-3 px-6 pb-2 pt-5">
        <BrandMark size={26} />
        <span className="text-[12px] font-semibold uppercase tracking-[0.22em] text-fg">AIMFORGE</span>
        <span className="text-[11px] text-faint">/ {t("onboarding.headerTag")}</span>
        <div className="ml-auto flex items-center gap-2" aria-label={t("onboarding.progressLabel")}>
          <span className="flex items-center gap-1.5">
            {STEP_KEYS.map((key, index) => (
              <span
                key={key}
                className={cn(
                  "h-1.5 rounded-full transition-all",
                  index === step ? "w-7 bg-accent" : index < step ? "w-4 bg-ok/80" : "w-4 bg-line-strong",
                )}
              />
            ))}
          </span>
          <span className="font-mono text-[10px] tabular-nums tracking-tight text-muted">
            {t("onboarding.stepCounter", { current: step + 1, total: STEP_KEYS.length })}
          </span>
        </div>
      </header>

      <main className="relative z-10 flex min-h-0 flex-1 items-center justify-center overflow-y-auto px-6 py-8">
        <motion.section
          key={step}
          initial={{ opacity: 0, y: 10 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.22, ease: [0.165, 0.84, 0.44, 1] }}
          className="glass w-full max-w-[620px] rounded-[22px] border border-line-strong p-6 shadow-pop sm:p-8"
          aria-live="polite"
        >
          <div className="mb-4 flex items-center gap-2">
            <span className="flex size-8 items-center justify-center rounded-lg border border-accent/35 bg-accent/10 font-mono text-[12px] font-medium text-[#c3b5ff]">
              0{step + 1}
            </span>
            <span className="text-[10px] font-semibold uppercase tracking-[0.18em] text-faint">{stepLabel}</span>
          </div>

          {step === 0 ? (
            <>
              <h1 className="text-[28px] font-semibold leading-[1.12] tracking-[-0.03em] text-fg">{t("onboarding.welcome.title")}</h1>
              <p className="mt-3 max-w-[520px] text-[13px] leading-relaxed text-muted">{t("onboarding.welcome.body")}</p>
              <ul className="mt-5 space-y-2.5">
                {[
                  { icon: <Crosshair className="size-4" />, text: t("onboarding.welcome.point1") },
                  { icon: <ShieldCheck className="size-4" />, text: t("onboarding.welcome.point2") },
                  { icon: <MonitorPlay className="size-4" />, text: t("onboarding.welcome.point3") },
                ].map((item) => (
                  <li key={item.text} className="flex items-start gap-2.5 rounded-xl border border-line bg-surface-2/40 px-3 py-2.5 text-[12px] leading-relaxed text-muted">
                    <span className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-md border border-line bg-surface text-accent-2">{item.icon}</span>
                    <span>{item.text}</span>
                  </li>
                ))}
              </ul>
              <div className="mt-7">
                <Button variant="default" size="lg" onClick={() => setStep(1)}>
                  {t("onboarding.welcome.action")}
                  <ArrowRight className="size-4" />
                </Button>
              </div>
            </>
          ) : null}

          {step === 1 ? (
            <>
              <h1 className="text-[26px] font-semibold leading-[1.12] tracking-[-0.03em] text-fg">{t("onboarding.arena.title")}</h1>
              <p className="mt-3 max-w-[520px] text-[13px] leading-relaxed text-muted">{t("onboarding.arena.body")}</p>
              <div className="mt-5 rounded-2xl border border-line bg-surface-2/40 p-4">
                <div className="flex items-center gap-2">
                  <span className="flex size-8 items-center justify-center rounded-lg border border-line bg-surface text-accent-2">
                    <Sparkles className="size-4" />
                  </span>
                  <div className="min-w-0">
                    <div className="truncate text-[12.5px] font-semibold text-fg">{arenaPreset?.name ?? t("onboarding.arena.presetFallback")}</div>
                    <div className="truncate font-mono text-[10.5px] text-faint">{arenaPreset?.process ?? "aimforge-arena.exe"}</div>
                  </div>
                  <Badge variant={presetActive ? "ok" : "default"} className="ml-auto shrink-0">
                    {presetActive ? t("onboarding.arena.active") : t("onboarding.arena.pending")}
                  </Badge>
                </div>
                <dl className="mt-3 grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-4">
                  {[
                    { label: t("onboarding.arena.factFov"), value: arenaPreset?.aim.fovYDeg ? `${arenaPreset.aim.fovYDeg}°` : "60°" },
                    { label: t("onboarding.arena.factBox"), value: t("onboarding.arena.factBoxValue") },
                    { label: t("onboarding.arena.factTargets"), value: String(arenaPreset?.layout.entityCount ?? 10) },
                    {
                      label: t("onboarding.arena.factSink"),
                      value: arenaPreset
                        ? t(`settings.sink${arenaPreset.output.sink.charAt(0).toUpperCase()}${arenaPreset.output.sink.slice(1)}`)
                        : t("settings.sinkSendinput"),
                    },
                  ].map((fact) => (
                    <div key={fact.label} className="flex min-h-[50px] flex-col justify-between rounded-lg border border-line bg-surface/70 px-2.5 py-2">
                      <dt className="text-[9px] font-semibold uppercase leading-none tracking-[0.12em] text-faint">{fact.label}</dt>
                      <dd className="mt-1.5 truncate font-mono text-[10.5px] leading-none text-muted">{fact.value}</dd>
                    </div>
                  ))}
                </dl>
                {arenaEntry ? (
                  <p className="mt-3 flex items-start gap-2 text-[10.5px] leading-relaxed text-faint">
                    <Layers className="mt-0.5 size-3.5 shrink-0" />
                    {t("onboarding.arena.hint")}
                  </p>
                ) : null}
              </div>
              {error ? (
                <p role="alert" className="mt-3 rounded-lg border border-danger/25 bg-danger/[0.06] px-2.5 py-2 text-[11.5px] leading-snug text-[#fca5a5]">
                  {error}
                </p>
              ) : null}
              <div className="mt-6 flex items-center gap-3">
                <Button variant="default" size="lg" onClick={() => void loadArenaPreset()} loading={busy}>
                  {presetActive ? t("onboarding.arena.actionActive") : t("onboarding.arena.action")}
                  {busy ? null : <ArrowRight className="size-4" />}
                </Button>
              </div>
            </>
          ) : null}

          {step === 2 ? (
            <>
              <h1 className="text-[26px] font-semibold leading-[1.12] tracking-[-0.03em] text-fg">{t("onboarding.ready.title")}</h1>
              <p className="mt-3 max-w-[520px] text-[13px] leading-relaxed text-muted">{t("onboarding.ready.body")}</p>
              <ol className="mt-5 space-y-2.5">
                {[
                  t("onboarding.ready.step1"),
                  t("onboarding.ready.step2"),
                  t("onboarding.ready.step3"),
                ].map((line, index) => (
                  <li key={line} className="flex items-start gap-2.5 rounded-xl border border-line bg-surface-2/40 px-3 py-2.5 text-[12px] leading-relaxed text-muted">
                    <span className="flex size-6 shrink-0 items-center justify-center rounded-md border border-ok/30 bg-ok/10 text-ok">
                      {index === 0 ? <CircleDot className="size-3.5" /> : <Check className="size-3.5" />}
                    </span>
                    <span>{line}</span>
                  </li>
                ))}
              </ol>
              <div className="mt-5 flex items-center gap-2 rounded-xl border border-line bg-surface-2/40 px-3 py-2.5 text-[11.5px] text-muted">
                <Check className="size-3.5 shrink-0 text-ok" />
                {arenaPreset ? t("onboarding.ready.presetLine", { name: arenaPreset.name }) : t("onboarding.arena.missing")}
              </div>
              {error ? (
                <p role="alert" className="mt-3 rounded-lg border border-danger/25 bg-danger/[0.06] px-2.5 py-2 text-[11.5px] leading-snug text-[#fca5a5]">
                  {error}
                </p>
              ) : null}
              <div className="mt-6 flex items-center gap-3">
                <Button variant="default" size="lg" onClick={() => void finish()} loading={busy}>
                  {t("onboarding.ready.action")}
                  {busy ? null : <ArrowRight className="size-4" />}
                </Button>
              </div>
            </>
          ) : null}
        </motion.section>
      </main>
    </div>
  );
}
