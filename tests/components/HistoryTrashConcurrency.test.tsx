import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { afterEach, expect, it, vi } from "vitest";
import { APP_IDS } from "@/config/appConfig";
import en from "@/i18n/locales/en.json";
import { NativeHistoryBrowser } from "@/components/sessions/NativeHistoryBrowser";
import {
  historyTrashApi,
  nativeHistoryApi,
  type HistoryAgent,
} from "@/lib/api/sessions";
import { gatewayTrashApi } from "@/lib/sessions/gatewayTrash";

const agents: HistoryAgent[] = [
  ...APP_IDS.filter((id) => id !== "glm").map((id) =>
    id === "grokbuild" ? ("grok" as const) : id,
  ),
  "omp",
];
const reference = (agent: HistoryAgent, key = "same-key") => ({ agent, key });
function deferred() {
  let resolve!: () => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<void>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}
async function mount(agent: HistoryAgent) {
  const first = {
    reference: reference(agent),
    title: "First fixture",
    project: "/fixture",
    deletedAt: 1,
    cleanupEffect: "varyOnly" as const,
  };
  const second = {
    ...first,
    reference: reference(agent, "other-key"),
    title: "Second fixture",
  };
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([
    { agent, key: "live-fixture", updated: 100, model: "Synthetic model" },
  ]);
  vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
    rows: [],
    next: null,
    partial: false,
  });
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [first, second],
    hiddenMatchKeys: [],
  });
  vi.spyOn(gatewayTrashApi, "list").mockResolvedValue({
    entries: [{ ...reference(agent), updated: 42, deletedAt: 1 }],
  });
  const locale = createInstance();
  await locale.init({ lng: "en", resources: { en: { translation: en } } });
  render(
    <I18nextProvider i18n={locale}>
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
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
      </QueryClientProvider>
    </I18nextProvider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Trash (3)" }));
  await screen.findByText(first.title);
  const rows = screen.getAllByRole("listitem");
  return {
    first: rows.find((r) => r.textContent?.includes(first.title))!,
    second: rows.find((r) => r.textContent?.includes(second.title))!,
    gateway: rows.find((r) => r.textContent?.includes("Gateway only"))!,
  };
}
function restore(row: HTMLElement) {
  fireEvent.click(within(row).getByRole("button", { name: /Restore/ }));
}
function purge(row: HTMLElement) {
  fireEvent.click(
    within(row).getByRole("button", { name: "Clear VaryAI record" }),
  );
  fireEvent.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Clear VaryAI record",
    }),
  );
}
function expectBusy(row: HTMLElement, busy: boolean) {
  within(row)
    .getAllByRole("button")
    .forEach((button) =>
      busy ? expect(button).toBeDisabled() : expect(button).toBeEnabled(),
    );
}
afterEach(() => vi.restoreAllMocks());

it.each(agents)(
  "isolates pending restore and purge for %s and preserves API references",
  async (agent) => {
    const restoring = deferred();
    const purging = deferred();
    const restoreApi = vi
      .spyOn(historyTrashApi, "restore")
      .mockReturnValue(restoring.promise);
    const purgeApi = vi
      .spyOn(historyTrashApi, "purge")
      .mockReturnValue(purging.promise);
    const rows = await mount(agent);
    restore(rows.first);
    await waitFor(() => expectBusy(rows.first, true));
    expectBusy(rows.second, false);
    expectBusy(rows.gateway, false);
    expect(
      screen.getByRole("button", { name: "Back to projects" }),
    ).toBeEnabled();
    expect(screen.getByRole("button", { name: "Empty trash" })).toBeDisabled();
    restore(rows.first);
    expect(restoreApi).toHaveBeenCalledTimes(1);
    purge(rows.second);
    await waitFor(() => expectBusy(rows.second, true));
    expectBusy(rows.first, true);
    expectBusy(rows.gateway, false);
    await act(async () => purging.resolve());
    await waitFor(() => expectBusy(rows.second, false));
    expectBusy(rows.first, true);
    await act(async () => restoring.resolve());
    await waitFor(() => expectBusy(rows.first, false));
    expect(screen.getByRole("button", { name: "Empty trash" })).toBeEnabled();
    expect(restoreApi).toHaveBeenCalledWith(reference(agent));
    expect(purgeApi).toHaveBeenCalledWith(reference(agent, "other-key"));
  },
);

it.each(agents)(
  "isolates gateway restore for %s and keeps project navigation interactive",
  async (agent) => {
    const pending = deferred();
    const restoreApi = vi
      .spyOn(gatewayTrashApi, "restore")
      .mockReturnValue(pending.promise);
    const rows = await mount(agent);
    restore(rows.gateway);
    await waitFor(() => expectBusy(rows.gateway, true));
    expectBusy(rows.first, false);
    expectBusy(rows.second, false);
    fireEvent.click(screen.getByRole("button", { name: "Back to projects" }));
    fireEvent.click(screen.getByRole("button", { name: "Clean up" }));
    expect(screen.getByRole("button", { name: "Exit cleanup" })).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "Trash (3)" }));
    const gateway = screen
      .getAllByRole("listitem")
      .find((r) => r.textContent?.includes("Gateway only"))!;
    expectBusy(gateway, true);
    await act(async () => pending.resolve());
    await waitFor(() => expectBusy(gateway, false));
    expect(restoreApi).toHaveBeenCalledWith({
      ...reference(agent),
      updated: 42,
    });
  },
);

it.each(agents)(
  "keeps an earlier %s gateway failure visible while a later restore succeeds",
  async (agent) => {
    const purging = deferred();
    const restoring = deferred();
    vi.spyOn(gatewayTrashApi, "purge").mockReturnValue(purging.promise);
    vi.spyOn(historyTrashApi, "restore").mockReturnValue(restoring.promise);
    const rows = await mount(agent);
    purge(rows.gateway);
    await waitFor(() => expectBusy(rows.gateway, true));
    expectBusy(rows.first, false);
    restore(rows.first);
    await waitFor(() => expectBusy(rows.first, true));
    await act(async () => purging.reject("sessionHistory.gatewayActive"));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      en.sessionHistory.gatewayActive,
    );
    expectBusy(rows.gateway, false);
    expectBusy(rows.first, true);
    await act(async () => restoring.resolve());
    await waitFor(() => expectBusy(rows.first, false));
    expect(screen.getByRole("alert")).toHaveTextContent(
      en.sessionHistory.gatewayActive,
    );
    expect(gatewayTrashApi.purge).toHaveBeenCalledWith({
      ...reference(agent),
      updated: 42,
    });
  },
);

it.each(agents)(
  "locks all %s entries during empty-trash and releases them on sanitized failure",
  async (agent) => {
    const pending = deferred();
    vi.spyOn(historyTrashApi, "purge").mockReturnValue(pending.promise);
    vi.spyOn(gatewayTrashApi, "purge").mockResolvedValue();
    const rows = await mount(agent);
    fireEvent.click(screen.getByRole("button", { name: "Empty trash" }));
    fireEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Clear VaryAI record",
      }),
    );
    await waitFor(() =>
      Object.values(rows).forEach((row) => expectBusy(row, true)),
    );
    expect(
      screen.getByRole("button", { name: "Back to projects" }),
    ).toBeEnabled();
    await act(async () =>
      pending.reject(new Error("synthetic-private-detail")),
    );
    await waitFor(() =>
      Object.values(rows).forEach((row) => expectBusy(row, false)),
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      en.sessionHistory.readFailed,
    );
    expect(screen.queryByText(/synthetic-private-detail/)).toBeNull();
  },
);
