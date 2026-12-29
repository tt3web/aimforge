import { useEffect } from "react";
import { AnimatePresence, motion, MotionConfig } from "motion/react";
import { Toaster } from "sonner";
import { RefreshCw } from "lucide-react";
import { AppShell } from "@/layout/AppShell";
import { OnboardingScreen } from "@/screens/OnboardingScreen";
import { WizardScreen } from "@/screens/WizardScreen";
import { BrandMark } from "@/layout/Sidebar";
import { Button } from "@/ui/button";
import { useAppStore } from "@/stores/app";
import { useBootstrap } from "@/lib/queries";
import { useEngineEvents, usePrefersReducedMotion } from "@/lib/hooks";
import { t } from "@/i18n";

export default function App() {
  const bootstrap = useBootstrap();
  const wizardOpen = useAppStore((s) => s.wizardOpen);
  const reduceSystem = usePrefersReducedMotion();
  useEngineEvents();

  const settings = bootstrap.data?.settings ?? null;
  const pref = settings?.reduceMotion ?? "system";
  const reduced = pref === "on" || (pref === "system" && reduceSystem);
  const density = settings?.density ?? "comfortable";

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.reduceMotion = reduced ? "true" : "false";
    root.dataset.density = density;
  }, [reduced, density]);

  // First run renders the three-screen onboarding (one action each, ends with
  // the Arena preset active and the Radar open); the detailed wizard stays
  // available from the palette/settings instead of auto-opening.
  const firstRun = Boolean(settings && !settings.firstRunDone);

  if (bootstrap.isError && !bootstrap.data) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-4 bg-bg px-6 text-center">
        <div className="flex size-12 items-center justify-center rounded-2xl border border-danger/30 bg-danger/10">
          <BrandMark size={26} />
        </div>
        <div>
          <h1 className="text-[16px] font-semibold text-fg">{t("common.bootstrapErrorTitle")}</h1>
          <p className="mx-auto mt-1 max-w-[460px] text-[12px] leading-relaxed text-muted">{t("common.bootstrapErrorBody")}</p>
          <p className="mx-auto mt-2 max-w-[520px] break-words font-mono text-[10.5px] text-[#fca5a5]">{bootstrap.error instanceof Error ? bootstrap.error.message : String(bootstrap.error)}</p>
        </div>
        <Button variant="secondary" onClick={() => void bootstrap.refetch()} loading={bootstrap.isFetching}>
          <RefreshCw className="size-3.5" />
          {t("common.bootstrapErrorRetry")}
        </Button>
      </div>
    );
  }

  if (!bootstrap.data) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 bg-bg">
        <div className="relative">
          <div className="absolute inset-0 rounded-2xl bg-accent/25 blur-xl" />
          <div className="relative flex size-14 animate-pulse-dot items-center justify-center rounded-2xl border border-line-strong bg-surface-2">
            <BrandMark size={30} />
          </div>
        </div>
        <div className="text-center">
          <div className="text-[12.5px] font-medium tracking-[0.18em] text-fg">AIMFORGE</div>
          <div className="mt-1 font-mono text-[10.5px] text-faint">{t("common.loadingLine")}</div>
        </div>
      </div>
    );
  }

  return (
    <MotionConfig reducedMotion={reduced ? "always" : "never"}>
      {firstRun && !wizardOpen ? <OnboardingScreen /> : <AppShell />}
      <AnimatePresence>
        {wizardOpen ? (
          <motion.div
            key="first-run-wizard"
            className="fixed inset-0 z-[70]"
            initial={{ opacity: 0, scale: 0.992 }}
            animate={{ opacity: 1, scale: 1 }}
            exit={{ opacity: 0, scale: 0.994 }}
            transition={{ duration: 0.18, ease: [0.165, 0.84, 0.44, 1] }}
          >
            <WizardScreen />
          </motion.div>
        ) : null}
      </AnimatePresence>
      <Toaster
        theme="dark"
        position="top-right"
        offset={{ top: 62, right: 16 }}
        gap={8}
        toastOptions={{
          style: {
            background: "rgba(23,23,31,0.92)",
            border: "1px solid #32323f",
            color: "#ececf2",
            backdropFilter: "blur(14px)",
            boxShadow: "0 18px 50px -12px rgba(0,0,0,0.7)",
            fontSize: "12px",
          },
        }}
      />
    </MotionConfig>
  );
}
