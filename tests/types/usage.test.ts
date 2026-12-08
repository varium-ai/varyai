import { describe, expect, it } from "vitest";
import { getCacheWriteAvailability, KNOWN_APP_TYPES } from "@/types/usage";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zh from "@/i18n/locales/zh.json";
import zhTw from "@/i18n/locales/zh-TW.json";

describe("getCacheWriteAvailability", () => {
  it("keeps reported cache creation visible for clients using other upstream protocols", () => {
    expect(getCacheWriteAvailability(["codex"], 1200)).toBe("partial");
    expect(getCacheWriteAvailability(["gemini"], 1200)).toBe("partial");
    expect(getCacheWriteAvailability(["claude"], 1200)).toBe("ok");
  });
  it("distinguishes cache-write support across fixed protocols", () => {
    expect(getCacheWriteAvailability(["claude"])).toBe("ok");
    expect(getCacheWriteAvailability(["pi"])).toBe("partial");
    expect(getCacheWriteAvailability(["codex", "gemini"])).toBe("na");
    expect(getCacheWriteAvailability(["claude", "codex"])).toBe("partial");
    expect(getCacheWriteAvailability([])).toBe("ok");
  });
});

describe("usage.appFilter localization", () => {
  it("provides localized labels for all usage filter options across all runtime locales", () => {
    const locales = {
      en: en.usage.appFilter as Record<string, string>,
      zh: zh.usage.appFilter as Record<string, string>,
      "zh-TW": zhTw.usage.appFilter as Record<string, string>,
      ja: ja.usage.appFilter as Record<string, string>,
    };

    for (const [locale, appFilter] of Object.entries(locales)) {
      for (const key of ["all", ...KNOWN_APP_TYPES]) {
        const value = appFilter[key];
        expect(value, `${locale}: missing usage.appFilter.${key}`).toBeTruthy();
        expect(value, `${locale}: raw key for usage.appFilter.${key}`).not.toContain(
          "usage.appFilter.",
        );
      }
    }
  });
});
