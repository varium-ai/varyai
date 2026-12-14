import { describe, expect, it, vi } from "vitest";
import {
  APP_ICON_MAP,
  getAppLabel,
  getWorkspaceAgentLabel,
  isAdditiveAppId,
} from "@/config/appConfig";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import type { TFunction } from "i18next";

it("uses the same Claude Code name in shared labels and the Agent directory", () => {
  expect(getAppLabel("claude")).toBe("Claude Code");
  expect(getAppLabel("claude_code")).toBe("Claude Code");
  expect(APP_ICON_MAP.claude.label).toBe("Claude Code");
  expect(
    getWorkspaceAgentLabel(vi.fn() as unknown as TFunction, "claude"),
  ).toBe("Claude Code");
});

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
