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
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import { HistoryTrashView } from "@/components/sessions/HistoryTrash";
import { NativeHistoryBrowser } from "@/components/sessions/NativeHistoryBrowser";
import {
  historyTrashApi,
  nativeHistoryApi,
  type HistoryAccess,
} from "@/lib/api/sessions";
import {
  gatewayTrashApi,
  type GatewayTrashEntry,
} from "@/lib/sessions/gatewayTrash";

const i18n = createInstance();
const first = { agent: "pi" as const, key: "same-key", updated: 1700000000000 };
const second = {
  agent: "omp" as const,
  key: "same-key",
  updated: 1700000010000,
};
const deletedAt = Math.floor(Date.now() / 1000);
async function mount(stores: HistoryAccess[] = []) {
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  return render(
    <I18nextProvider i18n={i18n}>
      <QueryClientProvider client={new QueryClient()}>
        <NativeHistoryBrowser stores={stores} />
      </QueryClientProvider>
    </I18nextProvider>,
  );
}
function fixtures() {
  const entries: GatewayTrashEntry[] = [];
  const live = [
    { ...first, model: "First model" },
    { ...second, model: "Second model" },
  ];
  vi.spyOn(nativeHistoryApi, "observations").mockImplementation(async () =>
    live.filter(
      (o) =>
        !entries.some(
          (e) =>
            e.agent === o.agent && e.key === o.key && e.updated >= o.updated,
        ),
    ),
  );
  vi.spyOn(gatewayTrashApi, "list").mockImplementation(async () => ({
    entries: [...entries],
    expiredCount: 0,
  }));
  vi.spyOn(gatewayTrashApi, "move").mockImplementation(async (refs) => {
    for (const r of refs) entries.push({ ...r, deletedAt });
  });
  vi.spyOn(gatewayTrashApi, "restore").mockImplementation(async (ref) => {
    entries.splice(
      entries.findIndex(
        (e) => e.agent === ref.agent && e.updated === ref.updated,
      ),
      1,
    );
  });
  return { entries, live };
}
beforeEach(() => {
  vi.spyOn(nativeHistoryApi, "read");
  vi.spyOn(historyTrashApi, "move");
});
afterEach(() => vi.restoreAllMocks());
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const bin = (count: number) =>
  screen.findByRole("button", { name: `Trash (${count})` });
it("shows the move age and whole days left for native and gateway records", async () => {
  const locale = createInstance();
  await locale.init({ lng: "zh", resources: { zh: { translation: zh } } });
  const day = 86400;
  vi.useFakeTimers();
  vi.setSystemTime(deletedAt * 1000 + 500);
  try {
    const { unmount } = render(
      <I18nextProvider i18n={locale}>
        <HistoryTrashView
          entries={[
            {
              kind: "native",
              reference: first,
              title: null,
              project: null,
              deletedAt: deletedAt - 7200,
            },
            {
              kind: "gateway",
              reference: second,
              deletedAt: deletedAt - 2 * day,
            },
            {
              kind: "native",
              reference: second,
              title: null,
              project: null,
              deletedAt: deletedAt - 7 * day + 60,
            },
            { kind: "gateway", reference: first, deletedAt },
          ]}
          expired={0}
          busy={false}
          loading={false}
          error={null}
          onBack={vi.fn()}
          onRestore={vi.fn()}
          onClear={vi.fn()}
          onRetry={vi.fn()}
        />
      </I18nextProvider>,
    );
    expect(screen.getByText("2 小时前移入 · 剩 6 天")).toBeVisible();
    expect(screen.getByText("2 天前移入 · 剩 5 天")).toBeVisible();
    expect(screen.getByText("6 天前移入 · 剩余不足 1 天")).toBeVisible();
    expect(screen.getByText("刚刚移入 · 剩 7 天")).toBeVisible();
    act(() => vi.advanceTimersByTime(60_000));
    expect(screen.getByText("已过还原期限")).toBeVisible();
    expect(screen.getByText("1 分钟前移入 · 剩 6 天")).toBeVisible();
    unmount();
  } finally {
    vi.useRealTimers();
  }
});
it("deletes one gateway row, merges it with the native bin, and restores the exact cutoff", async () => {
  fixtures();
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [
      {
        reference: { agent: "pi", key: "same-key" },
        title: "Native copy",
        project: "/fixture",
        deletedAt,
      },
    ],
    hiddenMatchKeys: [],
    expiredCount: 0,
  });
  vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
    rows: [],
    next: null,
    partial: false,
  });
  await mount([
    {
      agent: "pi",
      granted: true,
      hasSavedGrant: true,
      scope: "scope",
      home: "/fixture",
    },
  ]);
  await screen.findByRole("heading", { name: "First model" });
  fireEvent.click(
    within(button(/First model/).parentElement!).getByRole("button", {
      name: "Move to trash",
    }),
  );
  await waitFor(() =>
    expect(gatewayTrashApi.move).toHaveBeenCalledWith([first]),
  );
  fireEvent.click(await bin(2));
  const items = await screen.findAllByRole("listitem");
  expect(items).toHaveLength(2);
  const gateway = items.find((el) => el.textContent?.includes("Gateway only"))!;
  expect(within(gateway).getByText("Gateway only")).toHaveClass(
    "history-trash-label-gateway",
  );
  expect(screen.getByText("Project: fixture")).toHaveClass(
    "history-trash-label-project",
  );
  expect(gateway.querySelector(".history-trash-label-agent")).toHaveTextContent(
    /.+/,
  );
  fireEvent.click(
    within(gateway).getByRole("button", { name: "Restore gateway record" }),
  );
  await waitFor(() =>
    expect(gatewayTrashApi.restore).toHaveBeenCalledWith(first),
  );
  await waitFor(() => expect(screen.queryByText("Gateway only")).toBeNull());
  expect(screen.getByText("Native copy")).toBeVisible();
  fireEvent.click(button("Back to projects"));
  expect(
    await screen.findByRole("button", { name: /First model/ }),
  ).toBeVisible();
  expect(await bin(1)).toBeVisible();
  expect(historyTrashApi.move).not.toHaveBeenCalled();
  expect(nativeHistoryApi.read).not.toHaveBeenCalled();
});
it("selects gateway records individually for cleanup without using native turn counts", async () => {
  fixtures();
  await mount();
  await screen.findByRole("heading", { name: "First model" });
  fireEvent.click(button("Clean up"));
  const boxes = await screen.findAllByRole("checkbox");
  expect(boxes).toHaveLength(2);
  expect(screen.queryByRole("button", { name: "Select <2 turns" })).toBeNull();
  boxes.forEach((el) => fireEvent.click(el));
  fireEvent.click(button("Move to trash (2)"));
  await waitFor(() =>
    expect(gatewayTrashApi.move).toHaveBeenCalledWith([first, second]),
  );
  expect(await bin(2)).toBeVisible();
  expect(screen.queryByRole("button", { name: /First model/ })).toBeNull();
  expect(screen.queryByRole("button", { name: "Continue chat" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Sanitized export" })).toBeNull();
});
it("surfaces active and stale gateway errors and drops a checked version after a new request", async () => {
  const { live } = fixtures();
  vi.mocked(gatewayTrashApi.move)
    .mockRejectedValueOnce("sessionHistory.gatewayActive")
    .mockRejectedValueOnce("sessionHistory.changed");
  await mount();
  await screen.findByRole("heading", { name: "First model" });
  const remove = within(button(/First model/).parentElement!).getByRole(
    "button",
    { name: "Move to trash" },
  );
  fireEvent.click(remove);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    en.sessionHistory.gatewayActive,
  );
  await waitFor(() => expect(remove).toBeEnabled());
  fireEvent.click(remove);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    en.sessionHistory.changed,
  );
  expect(await bin(0)).toBeVisible();
  fireEvent.click(button("Clean up"));
  fireEvent.click(screen.getAllByRole("checkbox")[0]);
  expect(button("Move to trash (1)")).toBeEnabled();
  live[0].updated += 5000;
  fireEvent.click(button("Refresh history"));
  await waitFor(() => expect(button("Move to trash (0)")).toBeDisabled());
  expect(screen.getAllByRole("checkbox")[0]).not.toBeChecked();
});
it("reports a bin read failure, retries it, and clears expired gateway entries without native grants", async () => {
  fixtures();
  vi.mocked(gatewayTrashApi.list).mockRejectedValue(
    "sessionHistory.readFailed",
  );
  let expiredCount = 3;
  const clear = vi
    .spyOn(gatewayTrashApi, "clearExpired")
    .mockImplementation(async () => {
      expiredCount = 0;
    });
  await mount();
  fireEvent.click(await screen.findByRole("button", { name: "Trash (…)" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    en.sessionHistory.readFailed,
  );
  vi.mocked(gatewayTrashApi.list).mockImplementation(async () => ({
    entries: [],
    expiredCount,
  }));
  fireEvent.click(button(en.common.retry));
  const clearBtn = button("Clear entries older than 7 days");
  await waitFor(() => expect(clearBtn).toBeEnabled());
  fireEvent.click(clearBtn);
  await waitFor(() => expect(clearBtn).toBeDisabled());
  expect(clear).toHaveBeenCalledOnce();
});
