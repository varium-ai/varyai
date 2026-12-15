import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { afterEach, expect, it, vi } from "vitest";
import { NativeHistoryBrowser } from "@/components/sessions/NativeHistoryBrowser";
import {
  nativeHistoryApi,
  historyTrashApi,
  type HistoryRow,
} from "@/lib/api/sessions";
import { proxyApi } from "@/lib/api/proxy";
import en from "@/i18n/locales/en.json";

afterEach(() => vi.restoreAllMocks());

it("shows confirmed OpenClaw redaction counts on repeated conversation cards without inferring from titles", async () => {
  const names = [
    "explicit138",
    "bare152",
    "bare138",
    "explicit152",
    "repeat152",
    "plain",
  ];
  const rows: HistoryRow[] = names.map((name, index) => ({
    reference: { agent: "openclaw", key: name },
    nativeId: name,
    title: name,
    project: null,
    updated: index + 1,
    archived: false,
    trashable: false,
    metrics: { redactions: name === "plain" ? 0 : 1 },
  }));
  vi.spyOn(proxyApi, "getHistoryAgentInstallations").mockResolvedValue({
    openclaw: true,
  });
  vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
    rows,
    next: null,
    partial: false,
  });
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
  vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
    targets: [],
    commandPreview: null,
    project: null,
    desktopAvailable: false,
    terminals: [],
    messages: [{ role: "user", text: "Synthetic ordinary fixture", images: 0 }],
    complete: true,
    next: null,
    revision: "fixture",
  });
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [],
    hiddenMatchKeys: [],
  });
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  const view = () =>
    render(
      <I18nextProvider i18n={i18n}>
        <QueryClientProvider
          client={
            new QueryClient({ defaultOptions: { queries: { retry: false } } })
          }
        >
          <NativeHistoryBrowser
            stores={[
              {
                agent: "openclaw",
                home: "/fixture",
                scope: "fixture",
                granted: true,
                hasSavedGrant: true,
              },
            ]}
          />
        </QueryClientProvider>
      </I18nextProvider>,
    );
  for (const opening of [1, 2]) {
    const mounted = view();
    for (const name of names) {
      const card = await screen.findByRole("button", {
        name: new RegExp(name),
      });
      expect(card.querySelector(".history-redactions") !== null).toBe(
        name !== "plain",
      );
      if (name !== "plain")
        expect(within(card).getByText("1 redaction")).toBeVisible();
    }
    expect(nativeHistoryApi.list).toHaveBeenCalledTimes(opening);
    mounted.unmount();
  }
});
