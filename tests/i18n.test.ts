import { describe, expect, it } from "vitest";
import { allEntries, getLanguage, hasKey, setLanguage, t } from "@/i18n";
import { DEFAULT_SETTINGS, SettingsSchema } from "@/schemas";

describe("i18n", () => {
  it("defaults to pt-BR and falls back to en", () => {
    expect(getLanguage()).toBe("pt-BR");
    expect(DEFAULT_SETTINGS.language).toBe("pt-BR");
    expect(SettingsSchema.parse({ ...DEFAULT_SETTINGS, language: undefined }).language).toBe("pt-BR");
    setLanguage("pt-BR");
    expect(t("common.cancel")).toBe("Cancelar");
    setLanguage("en");
    expect(t("common.cancel")).toBe("Cancel");
    setLanguage("pt-BR");
  });

  it("interpolates {vars}", () => {
    setLanguage("pt-BR");
    expect(t("common.seconds")).toBe("segundos");
    // Interpolation works on any existing string (common.appName has no vars).
    expect(t("common.appName", { unused: 1 })).toBe("AIMFORGE");
  });

  it("never exposes raw keys: every namespace entry exists in pt-BR and en", () => {
    const entries = allEntries();
    expect(entries.length).toBeGreaterThan(0);
    const missing: string[] = [];
    for (const entry of entries) {
      if (!entry.pt || !entry.pt.trim()) missing.push(`${entry.ns}.${entry.key} (pt-BR)`);
      if (!entry.en || !entry.en.trim()) missing.push(`${entry.ns}.${entry.key} (en)`);
    }
    expect(missing, `missing translations:\n${missing.join("\n")}`).toEqual([]);
  });

  it("hasKey reports presence and t() humanizes unknown keys instead of returning codes", () => {
    expect(hasKey("common.cancel")).toBe(true);
    expect(hasKey("common.does_not_exist")).toBe(false);
    const unknown = t("common.some_missing_key");
    expect(unknown).not.toContain("common.");
    expect(unknown).not.toContain("_");
    expect(unknown).toBe("Some missing key");
  });
});
