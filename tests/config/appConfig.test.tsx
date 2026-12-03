import { describe, expect, it } from "vitest";
import { isAdditiveAppId } from "@/config/appConfig";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";

describe("tray Agent names", () => {
  it.each(Object.entries({ en, ja, zh, "zh-TW": zhTW }))(
    "uses short, distinct WorkBuddy edition names in %s",
    (_language, { apps }) => {
      expect(apps.workbuddy).toBe("WorkBuddy");
      expect(apps["workbuddy-ai"]).toBe("WorkBuddy AI");
    },
  );
});

describe("appConfig provider lifecycle", () => {
  it.each(["opencode", "openclaw", "hermes", "pi"])(
    "classifies %s as additive",
    (appId) => {
      expect(isAdditiveAppId(appId)).toBe(true);
    },
  );

  it.each(["claude", "claude-desktop", "codex", "gemini", "grokbuild"])(
    "does not classify %s as additive",
    (appId) => {
      expect(isAdditiveAppId(appId)).toBe(false);
    },
  );
});
