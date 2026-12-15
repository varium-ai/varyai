import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { MANAGED_APP_IDS } from "@/config/appConfig";
import { NativeHistoryBrowser } from "@/components/sessions/NativeHistoryBrowser";
import { proxyApi } from "@/lib/api/proxy";
import {
  historyTrashApi,
  nativeHistoryApi,
  type HistoryAgent,
  type HistoryRow,
} from "@/lib/api/sessions";

const inventory = [
  ...MANAGED_APP_IDS.filter((agent) => agent !== "glm").map((agent) =>
    agent === "grokbuild" ? ("grok" as const) : agent,
  ),
  "omp" as const,
];

beforeEach(() => {
  vi.spyOn(proxyApi, "getHistoryAgentInstallations").mockResolvedValue(
    Object.fromEntries(
      [...MANAGED_APP_IDS, "omp"].map((agent) => [agent, true]),
    ),
  );
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
  vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
    targets: [],
    desktopAvailable: false,
    terminals: [],
    commandPreview: null,
    messages: [{ role: "user", text: "Synthetic question", images: 0 }],
    next: null,
    complete: true,
    revision: "fixture",
    project: null,
  });
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [],
    hiddenMatchKeys: [],
  });
});
afterEach(() => vi.restoreAllMocks());

it.each(inventory)(
  "refreshes and orders %s rows by the latest recorded instant",
  async (agent: HistoryAgent) => {
    const row = (title: string, updated: number): HistoryRow => ({
      reference: { agent, key: title },
      nativeId: title,
      title,
      project: null,
      updated,
      archived: false,
      trashable: false,
    });
    const older = Date.parse("2026-12-15T12:00:00+08:00") / 1000;
    const newer = Date.parse("2026-12-15T04:01:00Z") / 1000;
    vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
      rows: [row("Older fixture", older), row("Newer fixture", newer)],
      next: null,
      partial: false,
    });
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const { container } = render(
      <QueryClientProvider client={client}>
        <NativeHistoryBrowser
          stores={[
            {
              agent,
              home: "/fixture",
              scope: "fixture",
              granted: true,
              hasSavedGrant: true,
            },
          ]}
        />
      </QueryClientProvider>,
    );
    await screen.findByRole("button", { name: /Newer fixture/ });
    const listTimes = () =>
      Array.from(container.querySelectorAll(".history-card time"), (time) =>
        time.getAttribute("datetime"),
      );
    expect(listTimes()).toEqual([
      "2026-12-15T04:01:00.000Z",
      "2026-12-15T04:00:00.000Z",
    ]);
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [row("Older fixture", newer + 60), row("Newer fixture", newer)],
      next: null,
      partial: false,
    });
    fireEvent.click(
      screen.getByRole("button", { name: "sessionHistory.refresh" }),
    );
    await waitFor(() =>
      expect(listTimes()).toEqual([
        "2026-12-15T04:02:00.000Z",
        "2026-12-15T04:01:00.000Z",
      ]),
    );
  },
);
