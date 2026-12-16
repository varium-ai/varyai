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
import { toast } from "sonner";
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
it("keeps old native and gateway records restorable until explicit purge", async () => {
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
          busy={false}
          loading={false}
          error={null}
          onBack={vi.fn()}
          onRestore={vi.fn()}
          onPurge={vi.fn()}
          onRetry={vi.fn()}
        />
      </I18nextProvider>,
    );
    expect(screen.getByText("2 小时前")).toBeVisible();
    act(() => vi.advanceTimersByTime(60_000));
    expect(
      screen
        .getAllByRole("button", { name: "还原到项目" })
        .every((el) => !el.hasAttribute("disabled")),
    ).toBe(true);
    unmount();
  } finally {
    vi.useRealTimers();
  }
});
it("shows new gateway activity after a native deletion and keeps the older observation hidden", async () => {
  const { live } = fixtures();
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [],
    hiddenMatchKeys: [first.key],
    hiddenThrough: { [first.key]: first.updated },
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
  await bin(0);
  await screen.findByRole("button", { name: /Second model/ });
  expect(screen.queryByRole("button", { name: /First model/ })).toBeNull();
  live[0].updated += 1;
  fireEvent.click(button("Refresh history"));
  expect(
    await screen.findByRole("button", { name: /First model/ }),
  ).toBeVisible();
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
  let finishRefresh!: () => void;
  vi.mocked(nativeHistoryApi.observations).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finishRefresh = () => resolve([{ ...second, model: "Second model" }]);
      }),
  );
  fireEvent.click(
    within(button(/First model/).parentElement!).getByRole("button", {
      name: "Move to trash",
    }),
  );
  fireEvent.click(
    within(await screen.findByRole("dialog")).getByRole("button", {
      name: "Confirm",
    }),
  );
  await waitFor(() =>
    expect(gatewayTrashApi.move).toHaveBeenCalledWith([first]),
  );
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(screen.queryByRole("button", { name: /First model/ })).toBeNull();
  expect(button(/Second model/)).toBeVisible();
  finishRefresh();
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
it("skips gateway-only entries whose native turn count is unknown", async () => {
  fixtures();
  await mount();
  await screen.findByRole("heading", { name: "First model" });
  fireEvent.click(button("Clean up"));
  const boxes = await screen.findAllByRole("checkbox");
  expect(boxes).toHaveLength(2);
  expect(screen.queryByText(/Turns: 0/)).toBeNull();
  fireEvent.click(button("Select <2 turns"));
  await waitFor(() =>
    expect(screen.getByRole("status")).toHaveTextContent(
      "Skipped 2 conversations because their total turn count could not be verified.",
    ),
  );
  boxes.forEach((el) => expect(el).not.toBeChecked());
  expect(button("Move to trash (0)")).toBeDisabled();
  expect(gatewayTrashApi.move).not.toHaveBeenCalled();
  expect(nativeHistoryApi.read).not.toHaveBeenCalled();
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
  fireEvent.click(
    within(await screen.findByRole("dialog")).getByRole("button", {
      name: "Confirm",
    }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    en.sessionHistory.gatewayActive,
  );
  await waitFor(() => expect(remove).toBeEnabled());
  fireEvent.click(
    within(screen.getByRole("dialog")).getByRole("button", { name: "Retry" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    en.sessionHistory.changed,
  );
  fireEvent.click(
    within(screen.getByRole("dialog")).getByRole("button", { name: "Cancel" }),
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
it("clears the previous trash error after a successful retry", async () => {
  const { entries } = fixtures();
  entries.push({ ...first, deletedAt });
  vi.mocked(gatewayTrashApi.restore).mockRejectedValueOnce(
    "sessionHistory.changed",
  );
  await mount();
  fireEvent.click(await bin(1));
  const restore = await screen.findByRole("button", {
    name: en.sessionHistory.cleanup.restoreGateway,
  });
  fireEvent.click(restore);
  await screen.findByText(en.sessionHistory.changed);
  await waitFor(() => expect(restore).toBeEnabled());
  fireEvent.click(restore);
  await waitFor(() => expect(entries).toHaveLength(0));
  await waitFor(() =>
    expect(screen.queryByText(en.sessionHistory.changed)).toBeNull(),
  );
});

it("confirms a permanent deletion before purging a gateway entry", async () => {
  const { entries } = fixtures();
  entries.push({ ...first, deletedAt });
  const purge = vi
    .spyOn(gatewayTrashApi, "purge")
    .mockImplementation(async () => {
      entries.pop();
    });
  await mount();
  fireEvent.click(await bin(1));
  fireEvent.click(
    await screen.findByRole("button", { name: "Clear VaryAI record" }),
  );
  expect(purge).not.toHaveBeenCalled();
  fireEvent.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Clear VaryAI record",
    }),
  );
  await waitFor(() => expect(purge).toHaveBeenCalledWith(first));
});

const historyAgents = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grok",
  "opencode",
  "openclaw",
  "hermes",
  "pi",
  "omp",
  "workbuddy",
  "workbuddy-ai",
  "qoder",
  "trae",
  "trae-intl",
  "kimi",
  "qwen",
  "zcode",
  "deepseek-harness",
  "doubaowork",
  "t3code",
  "bosagent",
] as const;

it.each(["varyOnly", "nativeRecycle"] as const)(
  "avoids a deletion notice for a retained Qwen session (%s)",
  async (cleanupEffect) => {
    const info = vi.spyOn(toast, "info").mockReturnValue(1);
    const agent = "qwen" as const;
    const reference = { agent, key: "retained" };
    const entry = {
      reference,
      title: "Retained fixture",
      project: null,
      deletedAt,
      cleanupEffect,
    };
    const local = cleanupEffect === "varyOnly";
    const name = local ? "Clear VaryAI record" : "Delete forever";
    vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
    vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
      rows: [],
      next: null,
      partial: false,
    });
    vi.spyOn(gatewayTrashApi, "list").mockResolvedValue({ entries: [] });
    let cleared = false;
    vi.spyOn(historyTrashApi, "list").mockImplementation(async () => ({
      entries: cleared ? [] : [entry],
      hiddenMatchKeys: [],
    }));
    const purge = vi.spyOn(historyTrashApi, "purge");
    if (local)
      purge.mockImplementation(async () => {
        cleared = true;
      });
    else purge.mockRejectedValue("sessionHistory.changed");
    await mount([
      {
        agent,
        granted: true,
        hasSavedGrant: true,
        scope: "scope",
        home: "/fixture",
      },
    ]);
    fireEvent.click(await bin(1));
    fireEvent.click(await screen.findByRole("button", { name }));
    const dialog = screen.getByRole("dialog");
    if (local) expect(dialog).not.toHaveTextContent(/start a new session/i);
    fireEvent.click(within(dialog).getByRole("button", { name }));
    if (local)
      await waitFor(() => expect(screen.queryByText(entry.title)).toBeNull());
    else {
      expect(await screen.findByRole("alert")).toHaveTextContent(
        en.sessionHistory.changed,
      );
      expect(screen.getByText(entry.title)).toBeVisible();
    }
    expect(info).not.toHaveBeenCalled();
  },
);

it.each(historyAgents)(
  "removes a confirmed %s purge before refresh and suggests a new session",
  async (agent) => {
    const info = vi.spyOn(toast, "info").mockReturnValue(1);
    const reference = { agent, key: "fixture-trash" };
    const deferred = agent === "workbuddy" || agent === "workbuddy-ai";
    const entry = {
      reference,
      title: "Deleted fixture",
      project: null,
      deletedAt,
      cleanupEffect: deferred
        ? ("workbuddyDeferred" as const)
        : ("nativeRecycle" as const),
      workbuddyToken: deferred ? "fixture-token" : undefined,
    };
    vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
    vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
      rows: [],
      next: null,
      partial: false,
    });
    vi.spyOn(gatewayTrashApi, "list").mockResolvedValue({ entries: [] });
    vi.spyOn(historyTrashApi, "list")
      .mockResolvedValueOnce({ entries: [entry], hiddenMatchKeys: [] })
      .mockImplementation(() => new Promise(() => {}));
    let complete!: () => void;
    vi.spyOn(historyTrashApi, "purge").mockImplementation(
      () =>
        new Promise<void>((resolve) => {
          complete = resolve;
        }),
    );
    await mount([
      {
        agent,
        granted: true,
        hasSavedGrant: true,
        scope: "scope",
        home: "/fixture",
      },
    ]);
    fireEvent.click(await bin(1));
    fireEvent.click(
      await screen.findByRole("button", { name: "Delete forever" }),
    );
    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveTextContent(
      /close .*terminal.*or start a new session in the app/i,
    );
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Delete forever" }),
    );
    await waitFor(() => {
      if (deferred)
        expect(historyTrashApi.purge).toHaveBeenCalledWith(
          reference,
          "fixture-token",
        );
      else expect(historyTrashApi.purge).toHaveBeenCalledWith(reference);
    });
    expect(info).not.toHaveBeenCalled();
    expect(screen.getByText(entry.title)).toBeVisible();
    act(() => complete());
    await waitFor(() => expect(screen.queryByText(entry.title)).toBeNull());
    expect(info).toHaveBeenCalledWith(
      expect.stringMatching(
        /session deleted.*close .*terminal.*or start a new session in the app/i,
      ),
      expect.any(Object),
    );
  },
);

it.each(historyAgents)(
  "shows the %s move outcome in the confirmation and allows a safe retry",
  async (agent) => {
    const reference = { agent, key: "synthetic-session" };
    const entry = {
      reference,
      title: "Fixture conversation",
      project: "/fixture",
      deletedAt,
    };
    let moved = false;
    let rejectMove: ((error: string) => void) | undefined;
    vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
    vi.spyOn(gatewayTrashApi, "list").mockResolvedValue({ entries: [] });
    vi.spyOn(historyTrashApi, "list").mockImplementation(async () => ({
      entries: moved ? [entry] : [],
      hiddenMatchKeys: [],
    }));
    vi.spyOn(nativeHistoryApi, "list").mockImplementation(async () => ({
      rows: moved
        ? []
        : [
            {
              ...entry,
              nativeId: reference.key,
              updated: 1,
              archived: false,
              trashable: true,
            },
          ],
      next: null,
      partial: false,
    }));
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      messages: [{ role: "user", text: "Synthetic question", images: 0 }],
      next: null,
      complete: true,
      revision: "fixture",
      project: "/fixture",
      terminals: [],
      desktopAvailable: false,
      targets: [],
      commandPreview: null,
    });
    const move = vi.mocked(historyTrashApi.move);
    const error = [
      "opencode",
      "openclaw",
      "hermes",
      "trae",
      "trae-intl",
    ].includes(agent)
      ? "sessionHistory.changed"
      : "sessionHistory.nativeActive";
    move.mockImplementationOnce(
      () =>
        new Promise((_, reject) => {
          rejectMove = reject;
        }),
    );
    move.mockImplementationOnce(async () => {
      moved = true;
    });
    await mount([
      {
        agent,
        scope: "fixture",
        home: "/fixture",
        granted: true,
        hasSavedGrant: true,
      },
    ]);
    await screen.findByRole("heading", { name: entry.title });
    if (agent === "workbuddy-ai") {
      fireEvent.keyDown(
        await screen.findByRole("button", {
          name: en.sessionHistory.cleanup.more,
        }),
        {
          key: "Enter",
        },
      );
      fireEvent.click(
        await screen.findByRole("menuitem", {
          name: en.sessionHistory.cleanup.moveOne,
        }),
      );
    } else {
      fireEvent.click(button("Clean up"));
      fireEvent.click(screen.getByRole("checkbox", { name: entry.title }));
      fireEvent.click(button("Move to trash (1)"));
    }
    const dialog = within(screen.getByRole("dialog"));
    expect(move).not.toHaveBeenCalled();
    fireEvent.click(dialog.getByRole("button", { name: "Confirm" }));
    await waitFor(() => expect(move).toHaveBeenCalledWith(agent, [reference]));
    expect(screen.getByRole("dialog")).toHaveAttribute("aria-busy", "true");
    expect(dialog.getByRole("button", { name: "Confirm" })).toBeDisabled();
    act(() => rejectMove?.(error));
    const message =
      error === "sessionHistory.nativeActive"
        ? en.sessionHistory.nativeActive
        : en.sessionHistory.changed;
    expect(await dialog.findByRole("alert")).toHaveTextContent(message);
    let finishRefresh!: () => void;
    const refresh = new Promise<void>((resolve) => {
      finishRefresh = resolve;
    });
    vi.mocked(historyTrashApi.list).mockImplementationOnce(async () => {
      await refresh;
      return { entries: [entry], hiddenMatchKeys: [] };
    });
    fireEvent.click(dialog.getByRole("button", { name: "Retry" }));
    try {
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    } finally {
      finishRefresh();
    }
    expect(move).toHaveBeenCalledTimes(2);
    expect(move).toHaveBeenLastCalledWith(agent, [reference]);
    expect(await bin(1)).toBeVisible();
    expect(
      screen.queryByRole("button", { name: /Fixture conversation/ }),
    ).toBeNull();
  },
);

it("retries only the remaining conversation after a mixed move partially succeeds", async () => {
  const { entries } = fixtures();
  const reference = { agent: "workbuddy" as const, key: "synthetic-session" };
  const entry = {
    reference,
    title: "Fixture conversation",
    project: "/fixture",
    deletedAt,
  };
  let moved = false;
  vi.spyOn(historyTrashApi, "list").mockImplementation(async () => ({
    entries: moved ? [entry] : [],
    hiddenMatchKeys: [],
  }));
  vi.spyOn(nativeHistoryApi, "list").mockImplementation(async () => ({
    rows: moved
      ? []
      : [{ ...entry, nativeId: reference.key, updated: 1, archived: false }],
    next: null,
    partial: false,
  }));
  vi.mocked(historyTrashApi.move)
    .mockRejectedValueOnce("sessionHistory.nativeActive")
    .mockImplementationOnce(async () => {
      moved = true;
    });
  await mount([
    {
      agent: reference.agent,
      scope: "fixture",
      home: "/fixture",
      granted: true,
      hasSavedGrant: true,
    },
  ]);
  await screen.findByRole("button", { name: /Fixture conversation/ });
  await screen.findByRole("button", { name: /First model/ });
  fireEvent.click(button("Clean up"));
  fireEvent.click(screen.getByRole("checkbox", { name: entry.title }));
  fireEvent.click(
    within(button(/First model/).parentElement!).getByRole("checkbox"),
  );
  fireEvent.click(button("Move to trash (2)"));
  const dialog = within(screen.getByRole("dialog"));
  fireEvent.click(dialog.getByRole("button", { name: "Confirm" }));
  expect(await dialog.findByRole("alert")).toHaveTextContent(
    en.sessionHistory.nativeActive,
  );
  expect(entries).toEqual([{ ...first, deletedAt }]);
  fireEvent.click(dialog.getByRole("button", { name: "Retry" }));
  expect(await bin(2)).toBeVisible();
  expect(gatewayTrashApi.move).toHaveBeenCalledTimes(1);
  expect(historyTrashApi.move).toHaveBeenCalledTimes(2);
  expect(historyTrashApi.move).toHaveBeenLastCalledWith(reference.agent, [
    reference,
  ]);
});

it.each(["hermes", "openclaw"] as const)(
  "selects both one-turn %s sessions without selecting the two-turn session",
  async (agent) => {
    vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
    vi.spyOn(historyTrashApi, "list").mockResolvedValue({
      entries: [],
      hiddenMatchKeys: [],
    });
    const rows = [
      "First one-turn chat",
      "Second one-turn chat",
      "Two-turn chat",
    ].map((title, index) => ({
      title,
      reference: { agent, key: `chat-${index}` },
      nativeId: `chat-${index}`,
      project: "/fixture",
      updated: index + 1,
      trashable: true,
      archived: false,
    }));
    vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
      rows,
      next: null,
      partial: false,
    });
    const short = vi
      .spyOn(historyTrashApi, "short")
      .mockResolvedValue(rows.slice(0, 2).map((r) => r.reference));
    await mount([
      {
        agent,
        granted: true,
        hasSavedGrant: true,
        scope: "scope",
        home: "/fixture",
      },
    ]);
    await screen.findByText(rows[0].title);
    fireEvent.click(button("Clean up"));
    const boxes = rows.map((r) =>
      screen.getByRole("checkbox", { name: r.title }),
    );
    boxes.forEach((box) => expect(box).toBeEnabled());
    fireEvent.click(button("Select <2 turns"));
    await waitFor(() => expect(button("Move to trash (2)")).toBeEnabled());
    expect(short).toHaveBeenCalledWith(
      agent,
      expect.arrayContaining(rows.map((r) => r.reference)),
    );
    expect(boxes[0]).toBeChecked();
    expect(boxes[1]).toBeChecked();
    expect(boxes[2]).not.toBeChecked();
  },
);

it.each(["workbuddy", "workbuddy-ai"] as const)(
  "keeps legacy %s trash restorable and disables unsafe permanent deletion",
  async (agent) => {
    await i18n.init({ lng: "en", resources: { en: { translation: en } } });
    const purge = vi.fn();
    const restore = vi.fn();
    render(
      <I18nextProvider i18n={i18n}>
        <HistoryTrashView
          entries={[
            {
              kind: "native",
              reference: { agent, key: "legacy-fixture" },
              title: "Legacy fixture",
              project: "/synthetic",
              deletedAt,
              cleanupEffect: "unsupported",
            },
          ]}
          busy={false}
          loading={false}
          error={null}
          onBack={vi.fn()}
          onRestore={restore}
          onPurge={purge}
          onRetry={vi.fn()}
        />
      </I18nextProvider>,
    );
    expect(button("Delete forever")).toBeDisabled();
    expect(button("Delete forever")).toHaveAttribute(
      "title",
      en.sessionHistory.workbuddyLegacyTrash,
    );
    expect(button("Empty trash")).toBeDisabled();
    fireEvent.click(button("Restore to project"));
    expect(restore).toHaveBeenCalledTimes(1);
    expect(purge).not.toHaveBeenCalled();
  },
);
