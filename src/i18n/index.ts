/**
 * Minimal i18n for the AIMFORGE renderer.
 *
 * - `pt-BR` is the default language; `en` is the fallback dictionary.
 * - Keys are namespaced: `t("catalog.title")` reads `title` from `ns/catalog.ts`.
 * - Every namespace file exports `{ pt, en }`; `tests/i18n.test.ts` asserts both
 *   dictionaries have the same keys so a missing translation never leaks a raw
 *   code into the UI.
 * - `setLanguage()` is called whenever settings are parsed (`ipc.ts`); `t()`
 *   reads the module-level language, so a settings change re-renders through
 *   the normal query invalidation path.
 */
export type Lang = "pt-BR" | "en";

export interface Bundle {
  pt: Record<string, string>;
  en: Record<string, string>;
}

import addgame from "./ns/addgame";
import apply from "./ns/apply";
import catalog from "./ns/catalog";
import common from "./ns/common";
import components from "./ns/components";
import devtools from "./ns/devtools";
import onboarding from "./ns/onboarding";
import presets from "./ns/presets";
import radar from "./ns/radar";
import sessions from "./ns/sessions";
import settings from "./ns/settings";
import shell from "./ns/shell";
import signature from "./ns/signature";
import wizard from "./ns/wizard";

export const LANGUAGES: Array<{ value: Lang; label: string }> = [
  { value: "pt-BR", label: "Português (Brasil)" },
  { value: "en", label: "English" },
];

const bundles: Record<string, Bundle> = {
  addgame,
  apply,
  catalog,
  common,
  components,
  devtools,
  onboarding,
  presets,
  radar,
  sessions,
  settings,
  shell,
  signature,
  wizard,
};

let current: Lang = "pt-BR";

export function setLanguage(language: string | null | undefined): Lang {
  current = language === "en" ? "en" : "pt-BR";
  if (typeof document !== "undefined") document.documentElement.lang = current;
  return current;
}

export function getLanguage(): Lang {
  return current;
}

/** Readable fallback for a missing key: never show a raw `ns.key` code. */
function humanize(key: string): string {
  const tail = key.includes(".") ? key.slice(key.lastIndexOf(".") + 1) : key;
  const words = tail.replace(/[_-]+/g, " ").trim();
  return words.length === 0 ? "" : words.charAt(0).toUpperCase() + words.slice(1);
}

/**
 * Translates `ns.key` with `{name}` interpolation. Lookup order: current
 * language → `en` fallback → readable humanized key.
 */
export function t(key: string, vars?: Record<string, string | number>): string {
  const dot = key.indexOf(".");
  const ns = dot === -1 ? "common" : key.slice(0, dot);
  const name = dot === -1 ? key : key.slice(dot + 1);
  const bundle = bundles[ns];
  let text = (current === "en" ? bundle?.en[name] : bundle?.pt[name]) ?? bundle?.en[name] ?? humanize(name);
  if (vars) {
    for (const [name2, value] of Object.entries(vars)) {
      text = text.split(`{${name2}}`).join(String(value));
    }
  }
  return text;
}

/**
 * Locale-aware relative time for UI timestamps ("há 5 min", "5 min ago").
 * Mirrors `lib/utils.relativeTime`, which stays English-pinned for its unit
 * tests; renderers should use this instead so no English fragment leaks into
 * the pt-BR interface.
 */
export function relativeTimeText(iso: string | null | undefined, now: number = Date.now()): string {
  if (!iso) return t("common.time.never");
  const then = Date.parse(iso);
  if (Number.isNaN(then)) return t("common.time.never");
  const locale = current === "en" ? "en" : "pt-BR";
  const rtf = new Intl.RelativeTimeFormat(locale, { numeric: "auto", style: "short" });
  const delta = then - now;
  const abs = Math.abs(delta);
  if (abs < 45_000) return t("common.time.justNow");
  if (abs < 60_000) return rtf.format(Math.round(delta / 1000), "second");
  if (abs < 3_600_000) return rtf.format(Math.round(delta / 60_000), "minute");
  if (abs < 86_400_000) return rtf.format(Math.round(delta / 3_600_000), "hour");
  if (abs < 604_800_000) return rtf.format(Math.round(delta / 86_400_000), "day");
  const days = Math.round(delta / 86_400_000);
  if (Math.abs(days) < 30) return rtf.format(Math.round(days / 7), "week");
  return new Date(then).toLocaleDateString(locale, { month: "short", day: "numeric", year: "numeric" });
}

/** True when `key` exists in at least the English fallback dictionary. */
export function hasKey(key: string): boolean {
  const dot = key.indexOf(".");
  const ns = dot === -1 ? "common" : key.slice(0, dot);
  const name = dot === -1 ? key : key.slice(dot + 1);
  const bundle = bundles[ns];
  return Boolean(bundle && (bundle.en[name] !== undefined || bundle.pt[name] !== undefined));
}

/** All `ns.key` entries for tests and diagnostics. */
export function allEntries(): { ns: string; key: string; pt: string | undefined; en: string | undefined }[] {
  const out: { ns: string; key: string; pt: string | undefined; en: string | undefined }[] = [];
  for (const [ns, bundle] of Object.entries(bundles)) {
    const keys = new Set([...Object.keys(bundle.pt), ...Object.keys(bundle.en)]);
    for (const key of keys) out.push({ ns, key, pt: bundle.pt[key], en: bundle.en[key] });
  }
  return out;
}
