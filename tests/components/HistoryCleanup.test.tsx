import {
  render,
  screen,
  within,
  fireEvent,
  act,
  waitFor,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { it, expect, vi, afterEach } from "vitest";
import { NativeHistoryBrowser } from "@/components/sessions/NativeHistoryBrowser";
import {
  nativeHistoryApi,
  historyTrashApi,
  type HistoryRow,
} from "@/lib/api/sessions";

afterEach(() => vi.restoreAllMocks());

it("cleans only selected project rows and restores them from the bin", async () => {
  const rows: HistoryRow[] = ["Alpha", "Beta", "Other"].map((title, i) => ({
    title,
    project: i === 2 ? "/other" : "/project",
    reference: { agent: "codex", key: title },
    nativeId: title,
    archived: false,
    updated: 3 - i,
    matchKey: title,
  }));
  const deleted = new Set<string>();
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([
    { agent: "codex", key: "Alpha", model: "fixture", updated: 3 },
  ]);
  vi.spyOn(nativeHistoryApi, "list").mockImplementation(async () => ({
    rows: rows.filter((r) => !deleted.has(r.nativeId)),
    next: null,
    partial: false,
  }));
  vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
    terminals: [],
    desktopAvailable: false,
    targets: [],
    commandPreview: null,
    complete: false,
    revision: "r",
    project: "/project",
    messages: [],
    next: null,
  });
  vi.spyOn(historyTrashApi, "list").mockImplementation(async () => ({
    entries: rows
      .filter((r) => deleted.has(r.nativeId))
      .map((r) => ({ ...r, deletedAt: Math.floor(Date.now() / 1000) })),
    hiddenMatchKeys: [...deleted],
  }));
  const short = vi
    .spyOn(historyTrashApi, "short")
    .mockResolvedValue([rows[0].reference]);
  const move = vi
    .spyOn(historyTrashApi, "move")
    .mockImplementation(async (_agent, refs) => {
      refs.forEach((r) => deleted.add(r.key));
    });
  vi.spyOn(historyTrashApi, "restore").mockImplementation(async (r) => {
    deleted.delete(r.key);
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <NativeHistoryBrowser
        stores={[
          {
            agent: "codex",
            scope: "home",
            home: "/home",
            granted: true,
            hasSavedGrant: true,
          },
        ]}
        onPermissions={() => {}}
      />
    </QueryClientProvider>,
  );
  await screen.findByRole("heading", { name: "Alpha" });
  const btn = (name: string) => screen.getByRole("button", { name });
  fireEvent.click(btn("sessionHistory.cleanup.start"));
  for (const title of ["Alpha", "Other"]) {
    fireEvent.click(screen.getByRole("checkbox", { name: title }));
  }
  const clear = btn("sessionHistory.cleanup.clearSelection");
  fireEvent.click(clear);
  expect(screen.getByRole("checkbox", { name: "Alpha" })).not.toBeChecked();
  expect(screen.getByRole("checkbox", { name: "Other" })).not.toBeChecked();
  expect(clear).toBeDisabled();
  short.mockResolvedValueOnce([]);
  fireEvent.click(btn("sessionHistory.cleanup.short"));
  expect(
    await screen.findByText("sessionHistory.cleanup.noShortMatches"),
  ).toBeVisible();
  let finishScan!: (refs: (typeof rows)[number]["reference"][]) => void;
  short.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finishScan = resolve;
      }),
  );
  fireEvent.click(btn("sessionHistory.cleanup.short"));
  await waitFor(() => expect(short).toHaveBeenCalled());
  fireEvent.click(clear);
  await act(async () => finishScan([rows[0].reference]));
  expect(screen.getByRole("checkbox", { name: "Alpha" })).not.toBeChecked();
  expect(move).not.toHaveBeenCalled();
  fireEvent.click(btn("sessionHistory.cleanup.exit"));
  fireEvent.click(screen.getByRole("button", { name: /^project/ }));
  fireEvent.click(btn("sessionHistory.cleanup.start"));
  expect(btn("sessionHistory.cleanup.exit")).toBeVisible();
  expect(screen.queryByRole("checkbox", { name: "Other" })).toBeNull();
  expect(btn("sessionHistory.cleanup.moveCount")).toBeDisabled();
  fireEvent.click(btn("sessionHistory.cleanup.short"));
  await waitFor(() =>
    expect(screen.getByRole("checkbox", { name: "Alpha" })).toBeChecked(),
  );
  expect(short).toHaveBeenCalledWith(
    "codex",
    rows.slice(0, 2).map((r) => r.reference),
  );
  fireEvent.click(btn("sessionHistory.cleanup.moveCount"));
  expect(move).not.toHaveBeenCalled();
  fireEvent.click(btn("common.confirm"));
  await waitFor(() =>
    expect(move).toHaveBeenCalledWith("codex", [rows[0].reference]),
  );
  await waitFor(() =>
    expect(screen.queryByRole("heading", { name: "Alpha" })).toBeNull(),
  );
  fireEvent.click(btn("sessionHistory.cleanup.binButton"));
  const entry = within(await screen.findByRole("listitem"));
  expect(entry.getByText("Alpha")).toBeVisible();
  fireEvent.click(
    entry.getByRole("button", { name: "sessionHistory.cleanup.restore" }),
  );
  await waitFor(() => expect(screen.queryByText("Alpha")).toBeNull());
  fireEvent.click(btn("sessionHistory.cleanup.back"));
  expect(await screen.findByRole("heading", { name: "Alpha" })).toBeVisible();
});
