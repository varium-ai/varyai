import { render, screen } from "@testing-library/react";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { expect, it } from "vitest";
import { RequestCountingNotice } from "@/components/routing/RequestCountingNotice";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import ja from "@/i18n/locales/ja.json";
import tw from "@/i18n/locales/zh-TW.json";

it.each([
  ["en", en],
  ["zh", zh],
  ["ja", ja],
  ["zh-TW", tw],
] as const)(
  "explains request, retry and source-record semantics in %s",
  async (language, words) => {
    const i18n = createInstance();
    await i18n.init({
      lng: language,
      resources: { [language]: { translation: words } },
    });
    const view = render(
      <I18nextProvider i18n={i18n}>
        <RequestCountingNotice />
      </I18nextProvider>,
    );
    expect(screen.getByText(words.requestCounting.gatewayHint)).toBeVisible();
    expect(screen.getByText(words.requestCounting.upstreamHint)).toBeVisible();
    expect(screen.getByText(words.requestCounting.todayHint)).toBeVisible();
    expect(screen.queryByText("requestCounting.gatewayHint")).toBeNull();
    view.rerender(
      <I18nextProvider i18n={i18n}>
        <RequestCountingNotice scope="usage" />
      </I18nextProvider>,
    );
    expect(screen.getByText(words.requestCounting.usageHint)).toBeVisible();
    expect(screen.queryByText(words.requestCounting.upstreamHint)).toBeNull();
  },
);
