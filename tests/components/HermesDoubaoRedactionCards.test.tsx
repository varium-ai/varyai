import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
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
import zh from "@/i18n/locales/zh.json";
import ja from "@/i18n/locales/ja.json";
import zhTW from "@/i18n/locales/zh-TW.json";

afterEach(() => vi.restoreAllMocks());

it.each([
  ["en", "1 redaction"],
  ["zh", "已打码 1 处"],
  ["ja", "1 件マスキング済み"],
  ["zh-TW", "已遮蔽 1 處"],
] as const)(
  "preserves isolated Hermes and Doubao Work badges across transcript switches and reopening in %s",
  async (lng, expectedLabel) => {
    const user = userEvent.setup();
    const rowsByAgent: Record<string, HistoryRow[]> = {
      hermes: [
        {
          reference: { agent: "hermes", key: "h-redacted" },
          nativeId: "fork-1",
          title: "Hermes masked session",
          project: null,
          updated: 10,
          archived: false,
          trashable: false,
          metrics: { redactions: 1 },
        },
        {
          reference: { agent: "hermes", key: "h-plain" },
          nativeId: "plain-1",
          title: "Hermes plain session",
          project: null,
          updated: 9,
          archived: false,
          trashable: false,
          metrics: { redactions: 0 },
        },
      ],
      doubaowork: [
        {
          reference: { agent: "doubaowork", key: "d-redacted" },
          nativeId: "987654321",
          title: "Doubao masked session",
          project: null,
          updated: 12,
          archived: false,
          trashable: false,
          metrics: { redactions: 1 },
        },
        {
          reference: { agent: "doubaowork", key: "d-plain" },
          nativeId: "987654320",
          title: "Doubao plain session",
          project: null,
          updated: 11,
          archived: false,
          trashable: false,
          metrics: { redactions: 0 },
        },
      ],
    };

    vi.spyOn(proxyApi, "getHistoryAgentInstallations").mockResolvedValue({
      hermes: true,
      doubaowork: true,
    });
    vi.spyOn(nativeHistoryApi, "list").mockImplementation(async (agent) => ({
      rows: rowsByAgent[agent] ?? [],
      next: null,
      partial: false,
    }));
    vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
    vi.spyOn(nativeHistoryApi, "readDoubaoAccount").mockResolvedValue({
      messages: [],
      next: null,
      complete: true,
    });
    vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
      targets: [],
      commandPreview: null,
      project: null,
      desktopAvailable: false,
      terminals: [],
      messages: [
        { role: "user", text: "Synthetic ordinary fixture", images: 0 },
      ],
      complete: true,
      next: null,
      revision: "fixture",
    });
    vi.spyOn(historyTrashApi, "list").mockResolvedValue({
      entries: [],
      hiddenMatchKeys: [],
    });

    const i18n = createInstance();
    await i18n.init({
      lng,
      resources: {
        en: { translation: en },
        zh: { translation: zh },
        ja: { translation: ja },
        "zh-TW": { translation: zhTW },
      },
    });
    const view = render(
      <I18nextProvider i18n={i18n}>
        <QueryClientProvider
          client={
            new QueryClient({ defaultOptions: { queries: { retry: false } } })
          }
        >
          <NativeHistoryBrowser
            stores={[
              {
                agent: "hermes",
                home: "/fixture-hermes",
                scope: "fixture-hermes",
                granted: true,
                hasSavedGrant: true,
              },
              {
                agent: "doubaowork",
                home: "/fixture-doubao",
                scope: "fixture-doubao",
                granted: true,
                hasSavedGrant: true,
              },
            ]}
          />
        </QueryClientProvider>
      </I18nextProvider>,
    );

    for (const maskedTitle of [
      "Hermes masked session",
      "Doubao masked session",
    ]) {
      const card = await screen.findByRole("button", {
        name: new RegExp(maskedTitle),
      });
      expect(card.querySelector(".history-redactions")).not.toBeNull();
      expect(within(card).getByText(expectedLabel)).toBeVisible();
    }
    for (const plainTitle of ["Hermes plain session", "Doubao plain session"]) {
      const card = await screen.findByRole("button", {
        name: new RegExp(plainTitle),
      });
      expect(card.querySelector(".history-redactions")).toBeNull();
    }
    for (const agent of ["hermes", "doubaowork"] as const) {
      const masked = rowsByAgent[agent][0];
      const plain = rowsByAgent[agent][1];
      for (const row of [masked, plain, masked]) {
        await user.click(
          screen.getByRole("button", { name: new RegExp(row.title!) }),
        );
        await waitFor(() => {
          expect(nativeHistoryApi.read).toHaveBeenCalledWith(row.reference, 0);
          expect(
            screen.getByRole("button", { name: new RegExp(row.title!) }),
          ).toHaveAttribute("aria-pressed", "true");
        });
        const reopenedCard = screen.getByRole("button", {
          name: new RegExp(row.title!),
        });
        expect(reopenedCard.querySelector(".history-redactions") !== null).toBe(
          row === masked,
        );
      }
    }
    view.unmount();
  },
);
