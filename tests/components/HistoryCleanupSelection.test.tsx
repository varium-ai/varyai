import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import { APP_IDS } from "@/config/appConfig";
import { NativeHistoryBrowser } from "@/components/sessions/NativeHistoryBrowser";
import {
  historyTrashApi,
  nativeHistoryApi,
  type HistoryAgent,
  type HistoryDetail,
} from "@/lib/api/sessions";

const agents: HistoryAgent[] = [
  ...APP_IDS.filter((id) => id !== "glm").map((id) =>
    id === "grokbuild" ? ("grok" as const) : id,
  ),
  "omp",
];
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}
const detail = (text: string): HistoryDetail => ({
  messages: [{ role: "user", text, images: 0 }],
  next: null,
  complete: false,
  revision: text,
  project: "/fixture",
  terminals: [],
  desktopAvailable: false,
  targets: [],
  commandPreview: null,
});
afterEach(() => vi.restoreAllMocks());
async function mount(
  agent: HistoryAgent,
  pendingDetail = false,
  withOtherAgent = false,
) {
  const rows = ["First", "Second"].map((title, i) => ({
    reference: { agent, key: title },
    nativeId: title,
    title,
    project: "/fixture",
    updated: 2 - i,
    archived: false,
  }));
  const list = vi
    .spyOn(nativeHistoryApi, "list")
    .mockImplementation(async (source) => ({
      rows:
        source === "claude" && withOtherAgent
          ? [
              {
                ...rows[0],
                reference: { agent: "claude" as const, key: "First" },
                title: "Other Agent",
              },
            ]
          : rows,
      next: null,
      partial: false,
    }));
  const late = deferred<HistoryDetail>();
  const read = vi
    .spyOn(nativeHistoryApi, "read")
    .mockImplementation(async (ref) =>
      ref.key === "First"
        ? pendingDetail
          ? late.promise
          : detail("First body")
        : detail("Second body"),
    );
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [],
    hiddenMatchKeys: [],
  });
  const moveResult = deferred<void>();
  const move = vi
    .spyOn(historyTrashApi, "move")
    .mockReturnValue(moveResult.promise);
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <NativeHistoryBrowser
        stores={[
          {
            agent,
            scope: "fixture",
            home: "/fixture",
            granted: true,
            hasSavedGrant: true,
          },
          ...(withOtherAgent
            ? [
                {
                  agent: "claude" as const,
                  scope: "other",
                  home: "/other",
                  granted: true,
                  hasSavedGrant: true,
                },
              ]
            : []),
        ]}
      />
    </QueryClientProvider>,
  );
  await screen.findByRole("heading", { name: "First" });
  return { rows, list, late, read, moveResult, move, client };
}
function moveFirst() {
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.cleanup.start" }),
  );
  fireEvent.click(screen.getByRole("checkbox", { name: "First" }));
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.cleanup.moveCount" }),
  );
  fireEvent.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "common.confirm",
    }),
  );
}
it.each(agents)(
  "removes the successfully cleaned %s transcript before a delayed list refresh",
  async (agent) => {
    const f = await mount(agent);
    await screen.findByText("First body");
    moveFirst();
    await waitFor(() =>
      expect(f.move).toHaveBeenCalledWith(agent, [f.rows[0].reference]),
    );
    const refresh =
      deferred<Awaited<ReturnType<typeof nativeHistoryApi.list>>>();
    f.list.mockReturnValue(refresh.promise);
    await act(async () => f.moveResult.resolve());
    await waitFor(() => expect(screen.queryByText("First body")).toBeNull());
    expect(screen.queryByRole("button", { name: /First/ })).toBeNull();
    await act(async () =>
      refresh.resolve({ rows: f.rows, next: null, partial: false }),
    );
    expect(screen.queryByText("First body")).toBeNull();
    expect(await screen.findByText("Second body")).toBeVisible();
  },
);
it("keeps ZCode's current conversation when cleanup fails", async () => {
  const f = await mount("zcode");
  await screen.findByText("First body");
  moveFirst();
  await act(async () => f.moveResult.reject("sessionHistory.nativeActive"));
  await waitFor(() =>
    expect(screen.getByRole("dialog")).toHaveTextContent(
      "sessionHistory.nativeActive",
    ),
  );
  expect(screen.getByText("First body")).toBeVisible();
});
it("does not restore a deleted ZCode detail from a late response or replace a newly selected conversation", async () => {
  const f = await mount("zcode", true);
  moveFirst();
  fireEvent.click(screen.getByRole("button", { name: /Second/, hidden: true }));
  expect(await screen.findByText("Second body")).toBeVisible();
  await act(async () => f.moveResult.resolve());
  await act(async () => f.late.resolve(detail("Late deleted body")));
  expect(screen.queryByText("Late deleted body")).toBeNull();
  expect(screen.getByText("Second body")).toBeVisible();
  expect(screen.queryByRole("button", { name: /First/ })).toBeNull();
});

it("clears ZCode's only selected conversation and ignores a late detail response", async () => {
  const f = await mount("zcode", true);
  act(() => {
    f.client.setQueryData(["native-history", "zcode", "fixture", 0], {
      rows: [f.rows[0]],
      next: null,
      partial: false,
    });
  });
  f.list.mockResolvedValue({ rows: [f.rows[0]], next: null, partial: false });
  moveFirst();
  await act(async () => f.moveResult.resolve());
  await waitFor(() =>
    expect(screen.queryByRole("heading", { name: "First" })).toBeNull(),
  );
  await act(async () => f.late.resolve(detail("Late deleted body")));
  expect(screen.queryByText("Late deleted body")).toBeNull();
  expect(screen.queryByRole("article")).toBeNull();
});

it("keeps another Agent's same-key conversation when ZCode cleanup succeeds", async () => {
  const f = await mount("zcode", false, true);
  await screen.findByText("First body");
  moveFirst();
  await act(async () => f.moveResult.resolve());
  expect(
    await screen.findByRole("button", { name: /Other Agent/ }),
  ).toBeVisible();
});

it.each(agents)(
  "restores %s in the same browser when the recycle receipt has a different key",
  async (agent) => {
    const f = await mount(agent);
    const receipt = { agent, key: "random-recycle-receipt" };
    let moved = false;
    const trashList = vi.mocked(historyTrashApi.list);
    trashList.mockImplementation(async () => ({
      entries: moved
        ? [
            {
              reference: receipt,
              nativeReference: f.rows[0].reference,
              title: "First",
              project: "/fixture",
              deletedAt: 1,
              cleanupEffect: "varyOnly" as const,
            },
          ]
        : [],
      hiddenMatchKeys: [],
    }));
    const restore = vi
      .spyOn(historyTrashApi, "restore")
      .mockImplementation(async () => {
        moved = false;
      });
    await screen.findByText("First body");
    moveFirst();
    moved = true;
    await act(async () => f.moveResult.resolve());
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: /First/ })).toBeNull(),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "sessionHistory.cleanup.binButton" }),
    );
    fireEvent.click(
      await screen.findByRole("button", {
        name: "sessionHistory.cleanup.restore",
      }),
    );
    await waitFor(() => expect(restore).toHaveBeenCalledWith(receipt));
    await waitFor(() =>
      expect(
        screen.queryByRole("button", {
          name: "sessionHistory.cleanup.restore",
        }),
      ).toBeNull(),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "sessionHistory.cleanup.back" }),
    );
    expect(await screen.findByRole("button", { name: /First/ })).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: /First/ }));
    expect(await screen.findByText("First body")).toBeVisible();
  },
);

it.each(["nativeRecycle", "nativeArchive", "varyOnly"] as const)(
  "restores only the correlated %s entry and retains failed restores",
  async (cleanupEffect) => {
    const f = await mount("codex");
    const receipt = { agent: "codex" as const, key: "different-receipt" };
    let moved = false;
    vi.mocked(historyTrashApi.list).mockImplementation(async () => ({
      entries: moved
        ? [
            {
              reference: receipt,
              nativeReference: f.rows[0].reference,
              title: "First",
              project: "/fixture",
              deletedAt: 1,
              cleanupEffect,
            },
          ]
        : [],
      hiddenMatchKeys: [],
    }));
    const restore = vi
      .spyOn(historyTrashApi, "restore")
      .mockRejectedValueOnce("sessionHistory.readFailed")
      .mockImplementationOnce(async () => {
        moved = false;
      });
    moveFirst();
    moved = true;
    await act(async () => f.moveResult.resolve());
    fireEvent.click(
      screen.getByRole("button", { name: "sessionHistory.cleanup.binButton" }),
    );
    fireEvent.click(
      await screen.findByRole("button", {
        name: "sessionHistory.cleanup.restore",
      }),
    );
    await waitFor(() => expect(restore).toHaveBeenCalledTimes(1));
    expect(await screen.findByText("sessionHistory.readFailed")).toBeVisible();
    fireEvent.click(
      screen.getByRole("button", { name: "sessionHistory.cleanup.restore" }),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("button", {
          name: "sessionHistory.cleanup.restore",
        }),
      ).toBeNull(),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "sessionHistory.cleanup.back" }),
    );
    expect(await screen.findByRole("button", { name: /First/ })).toBeVisible();
    expect(screen.getByRole("button", { name: /Second/ })).toBeVisible();
  },
);

it("restores one receipt without revealing another cleaned conversation", async () => {
  const f = await mount("codex");
  const hidden = new Set<string>();
  vi.mocked(historyTrashApi.list).mockImplementation(async () => ({
    entries: f.rows
      .filter((row) => hidden.has(row.reference.key))
      .map((row) => ({
        reference: {
          agent: "codex" as const,
          key: `receipt-${row.reference.key}`,
        },
        nativeReference: row.reference,
        title: row.title,
        project: row.project,
        deletedAt: 1,
        cleanupEffect: "varyOnly" as const,
      })),
    hiddenMatchKeys: [],
  }));
  vi.spyOn(historyTrashApi, "restore").mockImplementation(async (receipt) => {
    hidden.delete(receipt.key.slice("receipt-".length));
  });
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.cleanup.start" }),
  );
  for (const row of f.rows)
    fireEvent.click(screen.getByRole("checkbox", { name: row.title }));
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.cleanup.moveCount" }),
  );
  fireEvent.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "common.confirm",
    }),
  );
  for (const row of f.rows) hidden.add(row.reference.key);
  await act(async () => f.moveResult.resolve());
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.cleanup.binButton" }),
  );
  const entries = await screen.findAllByRole("listitem");
  fireEvent.click(
    within(
      entries.find((entry) => within(entry).queryByText("First"))!,
    ).getByRole("button", { name: "sessionHistory.cleanup.restore" }),
  );
  await waitFor(() => expect(screen.queryByText("First")).toBeNull());
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.cleanup.back" }),
  );
  expect(await screen.findByRole("button", { name: /First/ })).toBeVisible();
  expect(screen.queryByRole("button", { name: /Second/ })).toBeNull();
});
