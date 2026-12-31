import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, onTestFinished, vi } from "vitest";
import { createInstance } from "i18next";
import { toast } from "sonner";
import { emitTauriEvent } from "../msw/tauriMocks";
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
import { I18nextProvider } from "react-i18next";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import * as clipboard from "@/lib/clipboard";
import { proxyApi } from "@/lib/api/proxy";
import { settingsApi } from "@/lib/api/settings";
import { MANAGED_APP_IDS, getAppLabel } from "@/config/appConfig";
import { HistoryAccessPage } from "@/components/sessions/HistoryAccessPage";
import { NativeHistoryBrowser } from "@/components/sessions/NativeHistoryBrowser";
import { HistoryTranscript } from "@/components/sessions/HistoryTranscript";
import { HistoryTrashView } from "@/components/sessions/HistoryTrash";
import {
  historyAccessApi,
  historyTrashApi,
  nativeHistoryApi,
  type HistoryAgent,
  type HistoryDetail,
  type HistoryRow,
  type HistoryAccess,
} from "@/lib/api/sessions";

const launchers = ["codex", "claude", "opencode", "grok", "pi", "omp"] as const;
const inventory = [
  ...MANAGED_APP_IDS.filter((id) => id !== "glm").map((id) =>
    id === "grokbuild" ? ("grok" as const) : id,
  ),
  "omp" as const,
];
const readOnly = inventory.filter(
  (id) => !launchers.some((launcher) => launcher === id),
);
const row = (agent: HistoryAgent, title = agent as string): HistoryRow => ({
  reference: { agent, key: "same-local-key" },
  nativeId: "fixture-id",
  title,
  project: "/fixture",
  updated: 12,
  archived: false,
  trashable: false,
});
const access = (agent: HistoryAgent, granted = true): HistoryAccess => ({
  agent,
  home: "/fixture",
  scope: "reader-scope",
  granted,
  hasSavedGrant: granted,
});
const detail: HistoryDetail = {
  targets: [],
  desktopAvailable: true,
  terminals: ["terminal"],
  commandPreview: "resume fixture",
  originalScope: "cli-scope",
  messages: [{ role: "user", text: "Fixture question", images: 0 }],
  complete: true,
  next: null,
  revision: "r",
  project: "/fixture",
};
function mount(node: React.ReactNode) {
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      {node}
    </QueryClientProvider>,
  );
}
function transcript(agent: HistoryAgent, stores = [access(agent)]) {
  return mount(
    <HistoryTranscript
      row={row(agent)}
      stores={stores}
      trashBusy={false}
      onTrash={vi.fn()}
      onRefresh={vi.fn()}
    />,
  );
}
it.each(inventory)(
  "folds structured steps within each %s turn",
  async (agent) => {
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [
        { role: "user", text: "Thinking", images: 0 },
        {
          role: "assistant",
          text: "",
          images: 0,
          steps: [{ kind: "thinking" }, { kind: "toolCall", name: "Read" }],
        },
        {
          role: "assistant",
          text: "Final answer",
          images: 1,
          steps: [{ kind: "toolResult", name: "Read", failed: true }],
        },
        { role: "user", text: "Next prompt", images: 0 },
        {
          role: "assistant",
          text: "",
          images: 0,
          steps: [{ kind: "thinking" }],
        },
      ],
    });
    const i18n = createInstance();
    await i18n.init({ lng: "en", resources: { en: { translation: en } } });
    const view = mount(
      <I18nextProvider i18n={i18n}>
        <HistoryTranscript
          row={row(agent)}
          stores={[access(agent)]}
          trashBusy={false}
          onTrash={vi.fn()}
          onRefresh={vi.fn()}
        />
      </I18nextProvider>,
    );
    expect(await screen.findByText("Final answer")).toBeVisible();
    const groups = view.container.querySelectorAll<HTMLDetailsElement>(
      "details.history-steps",
    );
    expect(groups).toHaveLength(1);
    expect(groups[0].open).toBe(false);
    expect(groups[0].querySelectorAll(".history-step-entry")).toHaveLength(2);
    expect(groups[0].querySelector("summary")).toHaveTextContent("Thinking");
    expect(groups[0].querySelector("summary")).toHaveTextContent(
      "Tool records (1)",
    );
    expect(view.container.querySelector(".history-thinking")).toBeVisible();
    expect(
      view.container.querySelector(".history-image-unavailable"),
    ).toBeVisible();
    const summary = groups[0].querySelector("summary")!;
    fireEvent.click(summary);
    expect(groups[0].open).toBe(true);
    expect(groups[0].querySelector(".history-step-label")).toHaveTextContent(
      "Thinking",
    );
    expect(groups[0]).not.toHaveTextContent("No thinking details available");
    expect(groups[0]).toHaveTextContent("Read");
    expect(groups[0]).toHaveTextContent("Failed");
    expect(
      groups[0].querySelector(".history-operation-static"),
    ).toHaveTextContent("Read");
    expect(groups[0].querySelector("details.history-operation")).toBeNull();
    expect(groups[0]).not.toHaveTextContent("No additional details available");
    fireEvent.click(summary);
    expect(groups[0].open).toBe(false);
  },
);
const btn = (name: string) => screen.getByRole("button", { name });
it("pairs Claude Desktop visualization results across an inline image and shows recorded thinking", async () => {
  const svg =
    "data:image/svg+xml;base64," +
    btoa('<svg xmlns="http://www.w3.org/2000/svg"><circle r="5"/></svg>');
  const read = "mcp__visualize__read_me";
  const widget = "mcp__visualize__show_widget";
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [
      ...detail.messages,
      {
        role: "assistant",
        text: "Drawing",
        images: 0,
        steps: [
          { kind: "thinking" },
          { kind: "toolCall", name: read, callIndex: 0 },
          { kind: "toolResult", name: read, callIndex: 0, failed: false },
          { kind: "thinking" },
        ],
      },
      {
        role: "assistant",
        text: "",
        images: 1,
        imageUrls: [svg],
        steps: [{ kind: "toolCall", name: widget, callIndex: 1 }],
      },
      {
        role: "assistant",
        text: "Drawing complete",
        images: 0,
        steps: [
          { kind: "toolResult", name: widget, callIndex: 1, failed: false },
          { kind: "thinking" },
        ],
      },
      { role: "user", text: "Export", images: 0 },
      {
        role: "assistant",
        text: "Export in progress",
        images: 0,
        steps: [
          {
            kind: "toolCall",
            name: "mcp__session_info__read_conversation",
            callIndex: 1,
          },
        ],
      },
    ],
  });
  const i18n = createInstance();
  await i18n.init({ lng: "zh", resources: { zh: { translation: zh } } });
  const view = mount(
    <I18nextProvider i18n={i18n}>
      <HistoryTranscript
        row={row("claude-desktop")}
        stores={[access("claude-desktop")]}
        trashBusy={false}
        onTrash={vi.fn()}
        onRefresh={vi.fn()}
      />
    </I18nextProvider>,
  );
  expect(await screen.findByText("Drawing complete")).toBeVisible();
  const groups = view.container.querySelectorAll("details.history-steps");
  expect(groups).toHaveLength(3);
  expect(groups[0].querySelector("summary")).toHaveTextContent("思考步骤");
  expect(groups[0].querySelector("summary")).toHaveTextContent("1 条工具记录");
  for (const group of groups) fireEvent.click(group.querySelector("summary")!);
  expect(screen.getAllByText(widget)).toHaveLength(1);
  expect(groups[0]).toHaveTextContent(read);
  expect(groups[1]).toHaveTextContent(widget);
  expect(groups[1]).toHaveTextContent("已完成");
  expect(groups[2]).toHaveTextContent("暂无结果");
  expect(screen.getByRole("img")).toBeVisible();
  expect(screen.getByRole("img").closest("details")).toBeNull();
  expect(screen.getByText("Export in progress")).toBeVisible();
});
it.each(inventory)(
  "keeps %s message layout and scrolling inside the transcript",
  async (agent) => {
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [
        { role: "user", text: "Synthetic question", images: 0 },
        { role: "assistant", text: "Synthetic answer", images: 0 },
        {
          role: "assistant",
          text: "[Historical tool call: fixture call-id]\nSynthetic tool",
          images: 0,
        },
      ],
    });
    transcript(agent);
    const question = await screen.findByText("Synthetic question");
    const answer = screen.getByText("Synthetic answer");
    expect(question.closest(".history-user-row")).not.toBeNull();
    expect(answer.closest(".history-answer-row")).not.toBeNull();
    const content = answer.closest(".history-scroll-content");
    expect(content).not.toBeNull();
    const root = answer.closest(".history-transcript-root");
    expect(root).not.toBeNull();
    expect(root?.querySelector(".history-detail-title")).not.toBeNull();
    expect(content?.querySelector(".history-detail-title")).toBeNull();
    expect(root?.querySelector(".history-source")).not.toBeNull();
    expect(content?.querySelector(".history-source")).toBeNull();
    const tools = root?.querySelector("details");
    expect(tools).not.toHaveAttribute("open");
    expect(tools?.querySelector("summary")).not.toBeNull();
  },
);

function inventoryLabel(id: HistoryAgent) {
  if (id === "claude") return "Claude Code";
  if (id === "omp") return "oh-my-pi";
  return getAppLabel(id === "grok" ? "grokbuild" : id);
}
function selectAgent(name: string) {
  fireEvent.click(screen.getByRole("combobox"));
  fireEvent.click(screen.getByRole("option", { name }));
}
const browse = (stores: HistoryAccess[]) =>
  mount(<NativeHistoryBrowser stores={stores} />);
beforeEach(() => {
  vi.mocked(toast.success).mockClear();
  vi.mocked(toast.error).mockClear();
  vi.spyOn(proxyApi, "getHistoryAgentInstallations").mockResolvedValue(
    Object.fromEntries([...MANAGED_APP_IDS, "omp"].map((id) => [id, true])),
  );
  vi.spyOn(nativeHistoryApi, "read").mockResolvedValue(detail);
  vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
    rows: [],
    next: null,
    partial: false,
  });
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
  vi.spyOn(nativeHistoryApi, "resumeCommand").mockResolvedValue(
    "resume fixture",
  );
  vi.spyOn(nativeHistoryApi, "act").mockResolvedValue({
    command: "resume fixture",
    id: "fixture",
    opened: true,
  });
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [],
    hiddenMatchKeys: [],
  });
});
afterEach(() => vi.restoreAllMocks());
it.each(inventory)(
  "shows list skeletons until %s history finishes loading",
  async (agent) => {
    let finish!: (
      value: Awaited<ReturnType<typeof nativeHistoryApi.list>>,
    ) => void;
    vi.mocked(nativeHistoryApi.list).mockImplementation(
      () => new Promise((resolve) => (finish = resolve)),
    );
    const { container } = browse([access(agent)]);
    const skeleton = container.querySelector(".history-list-skeleton");
    expect(skeleton).toHaveAttribute("role", "status");
    expect(skeleton).toHaveAttribute("aria-busy", "true");
    expect(
      skeleton?.querySelectorAll(".history-list-skeleton-card"),
    ).toHaveLength(6);
    expect(skeleton?.querySelector("button, input")).toBeNull();
    await act(async () => {
      finish({
        rows: [row(agent, "Loaded fixture")],
        next: null,
        partial: false,
      });
    });
    expect(
      await screen.findByRole("button", { name: /Loaded fixture/ }),
    ).toBeVisible();
    expect(container.querySelector(".history-list-skeleton")).toBeNull();
  },
);

it("shows list skeletons while history access is loading", async () => {
  const { container } = mount(
    <NativeHistoryBrowser stores={[]} accessStatus="loading" />,
  );
  await waitFor(() => expect(nativeHistoryApi.observations).toHaveBeenCalled());
  expect(container.querySelector(".history-list-skeleton")).toHaveAttribute(
    "aria-busy",
    "true",
  );
});

it("shows list skeletons while gateway observations are loading", async () => {
  let finish!: (
    value: Awaited<ReturnType<typeof nativeHistoryApi.observations>>,
  ) => void;
  vi.mocked(nativeHistoryApi.observations).mockImplementation(
    () => new Promise((resolve) => (finish = resolve)),
  );
  const { container } = browse([]);
  expect(container.querySelector(".history-list-skeleton")).not.toBeNull();
  await act(async () => finish([]));
  await waitFor(() =>
    expect(container.querySelector(".history-list-skeleton")).toBeNull(),
  );
});

it.each(["empty", "error", "denied", "paused"])(
  "removes list skeletons when history settles as %s",
  async (state) => {
    if (state === "error") {
      vi.mocked(nativeHistoryApi.list).mockRejectedValue(
        new Error("fixture error"),
      );
    }
    const store = access("codex", state !== "denied" && state !== "paused");
    if (state === "paused") store.globalEnabled = false;
    const { container } = browse([store]);
    await waitFor(() => {
      expect(container.querySelector(".history-list-skeleton")).toBeNull();
      expect(
        container.querySelector(".history-list-content [role=status]"),
      ).not.toBeNull();
    });
  },
);

it("keeps loaded rows visible during background refresh", async () => {
  vi.mocked(nativeHistoryApi.list).mockResolvedValue({
    rows: [row("codex", "Retained fixture")],
    next: null,
    partial: false,
  });
  const { container } = browse([access("codex")]);
  const card = await screen.findByRole("button", { name: /Retained fixture/ });
  vi.mocked(nativeHistoryApi.list).mockImplementation(
    () => new Promise(() => {}),
  );
  fireEvent(window, new Event("focus"));
  await waitFor(() => expect(nativeHistoryApi.list).toHaveBeenCalledTimes(2));
  expect(card).toBeVisible();
  expect(container.querySelector(".history-list-skeleton")).toBeNull();
});

it("shows list skeletons during search and removes them for an empty result", async () => {
  const { container } = browse([access("codex")]);
  await waitFor(() =>
    expect(container.querySelector(".history-list-skeleton")).toBeNull(),
  );
  let finish!: (
    value: Awaited<ReturnType<typeof nativeHistoryApi.list>>,
  ) => void;
  vi.mocked(nativeHistoryApi.list).mockImplementation(
    () => new Promise((resolve) => (finish = resolve)),
  );
  fireEvent.change(
    screen.getByRole("textbox", { name: "sessionHistory.search" }),
    {
      target: { value: "synthetic search" },
    },
  );
  expect(container.querySelector(".history-list-skeleton")).not.toBeNull();
  await waitFor(() => expect(nativeHistoryApi.list).toHaveBeenCalledTimes(2));
  await act(async () => finish({ rows: [], next: null, partial: false }));
  await waitFor(() =>
    expect(container.querySelector(".history-list-skeleton")).toBeNull(),
  );
  expect(
    container.querySelector(".history-list-content [role=status]"),
  ).toHaveTextContent("sessionHistory.searchEmpty");
});

it("shows available Agent rows while another Agent is still loading", async () => {
  vi.mocked(nativeHistoryApi.list).mockImplementation((agent) =>
    agent === "codex"
      ? Promise.resolve({
          rows: [row(agent, "Available fixture")],
          next: null,
          partial: false,
        })
      : new Promise(() => {}),
  );
  const { container } = browse([access("codex"), access("pi")]);
  expect(
    await screen.findByRole("button", { name: /Available fixture/ }),
  ).toBeVisible();
  expect(container.querySelector(".history-list-skeleton")).toBeNull();
});

it("does not include unrelated unsupported rows in a single-conversation cleanup confirmation", async () => {
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  vi.mocked(nativeHistoryApi.list).mockImplementation(async (agent) => ({
    rows: [
      {
        ...row(agent),
        trashable: agent === "pi",
        cleanupEffect: agent === "pi" ? "nativeRecycle" : "unsupported",
      },
    ],
    next: null,
    partial: false,
  }));
  mount(
    <I18nextProvider i18n={i18n}>
      <NativeHistoryBrowser stores={[access("pi"), access("bosagent")]} />
    </I18nextProvider>,
  );
  await screen.findByRole("heading", { name: "pi" });
  fireEvent.keyDown(
    await screen.findByRole("button", { name: "More conversation actions" }),
    { key: "Enter" },
  );
  fireEvent.click(
    await screen.findByRole("menuitem", { name: "Move to trash" }),
  );
  const dialog = await screen.findByRole("dialog");
  expect(
    within(dialog).queryByText(/conversation cannot be deleted/),
  ).toBeNull();
});
it("recycles mixed native and visibility-only conversations without excluding any Agent", async () => {
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  const agents = ["pi", "opencode", "bosagent"] as const;
  vi.mocked(nativeHistoryApi.list).mockImplementation(async (agent) => ({
    rows: [
      {
        ...row(agent),
        trashable: agent !== "bosagent",
        cleanupEffect:
          agent === "pi"
            ? "nativeRecycle"
            : agent === "opencode"
              ? "varyOnly"
              : "unsupported",
      },
    ],
    next: null,
    partial: false,
  }));
  const move = vi.spyOn(historyTrashApi, "move").mockResolvedValue();
  mount(
    <I18nextProvider i18n={i18n}>
      <NativeHistoryBrowser stores={agents.map((id) => access(id))} />
    </I18nextProvider>,
  );
  await screen.findByRole("button", { name: /bosagent/ });
  fireEvent.click(btn("Clean up"));
  const unsupported = screen.getByRole("checkbox", { name: "bosagent" });
  expect(unsupported).toBeEnabled();
  expect(unsupported).toHaveAttribute(
    "title",
    "Move to the VaryAI recycle bin.",
  );
  expect(screen.queryByText(/conversation cannot be deleted/)).toBeNull();
  fireEvent.click(unsupported);
  fireEvent.click(screen.getByRole("checkbox", { name: "pi" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "opencode" }));

  fireEvent.click(btn("Move to trash (3)"));
  const dialog = await screen.findByRole("dialog");

  expect(move).not.toHaveBeenCalled();
  fireEvent.click(within(dialog).getByRole("button", { name: "Confirm" }));
  await waitFor(() => expect(move).toHaveBeenCalledTimes(3));
  expect(move).toHaveBeenCalledWith("pi", [row("pi").reference]);
  expect(move).toHaveBeenCalledWith("opencode", [row("opencode").reference]);
  expect(move).toHaveBeenCalledWith("bosagent", [row("bosagent").reference]);
});

it("keeps legacy Vary-only trash receipts explicit when emptying mixed trash", async () => {
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  const purge = vi.fn();
  const entries = [
    {
      kind: "native" as const,
      reference: row("opencode").reference,
      title: "Legacy hidden",
      project: null,
      deletedAt: 1,
    },
    {
      kind: "native" as const,
      reference: row("pi").reference,
      title: "Native recycled",
      project: null,
      deletedAt: 2,
      cleanupEffect: "nativeRecycle" as const,
    },
    {
      kind: "gateway" as const,
      reference: { agent: "pi" as const, key: "gateway", updated: 1 },
      deletedAt: 3,
    },
  ];
  mount(
    <I18nextProvider i18n={i18n}>
      <HistoryTrashView
        entries={entries}
        busy={false}
        loading={false}
        error={null}
        onBack={vi.fn()}
        onRestore={vi.fn()}
        onPurge={purge}
        onRetry={vi.fn()}
      />
    </I18nextProvider>,
  );
  expect(
    screen.getAllByRole("button", { name: "Clear VaryAI record" }),
  ).toHaveLength(2);
  fireEvent.click(btn("Empty trash"));
  const dialog = await screen.findByRole("dialog");
  expect(
    within(dialog).getByText(/Native Agent history stays unchanged/),
  ).toBeVisible();
  expect(within(dialog).getByText(/VaryAI gateway record/)).toBeVisible();
  expect(purge).not.toHaveBeenCalled();
  fireEvent.click(
    within(dialog).getByRole("button", { name: "Delete forever" }),
  );
  expect(purge).toHaveBeenCalledWith(entries);
});

it.each(inventory)(
  "explains retained native %s history only in the recycle bin",
  async (agent) => {
    const i18n = createInstance();
    await i18n.init({ lng: "en", resources: { en: { translation: en } } });
    const onPurge = vi.fn();
    const entry = {
      kind: "native" as const,
      reference: row(agent).reference,
      title: "Synthetic recycled conversation",
      project: null,
      deletedAt: 1,
      cleanupEffect: "varyOnly" as const,
    };
    mount(
      <I18nextProvider i18n={i18n}>
        <HistoryTrashView
          entries={[entry]}
          busy={false}
          loading={false}
          error={null}
          onBack={vi.fn()}
          onRestore={vi.fn()}
          onPurge={onPurge}
          onRetry={vi.fn()}
        />
      </I18nextProvider>,
    );
    expect(
      screen.getByText(en.sessionHistory.cleanup.nativeRetained),
    ).toBeVisible();
    fireEvent.click(btn("Clear VaryAI record"));
    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText(/Native Agent history stays unchanged/),
    ).toBeVisible();
    expect(onPurge).not.toHaveBeenCalled();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Clear VaryAI record" }),
    );
    expect(onPurge).toHaveBeenCalledWith([entry]);
  },
);

it.each(inventory)(
  "allows recycling %s without native deletion support",
  async (agent) => {
    transcript(agent);
    await screen.findByText("Fixture question");
    fireEvent.keyDown(btn("sessionHistory.cleanup.more"), { key: "Enter" });
    const item = await screen.findByRole("menuitem", {
      name: "sessionHistory.cleanup.moveOne",
    });
    expect(item).not.toHaveAttribute("data-disabled");
  },
);

it.each(inventory)(
  "selects short %s conversations independently of native deletion support",
  async (agent) => {
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [row(agent)],
      next: null,
      partial: false,
    });
    const short = vi
      .spyOn(historyTrashApi, "short")
      .mockImplementation(async (_agent, refs) => refs);
    browse([access(agent)]);
    await screen.findByRole("heading", { name: agent });
    fireEvent.click(btn("sessionHistory.cleanup.start"));
    expect(screen.getByRole("checkbox", { name: agent })).toBeEnabled();
    fireEvent.click(btn("sessionHistory.cleanup.short"));
    await waitFor(() =>
      expect(screen.getByRole("checkbox", { name: agent })).toBeChecked(),
    );
    expect(short).toHaveBeenCalledWith(agent, [row(agent).reference]);
    expect(btn("sessionHistory.cleanup.moveCount")).toBeEnabled();
  },
);

it.each(inventory)(
  "hides confirmed empty %s history and preserves image-only rows",
  async (agent) => {
    const empty = row(agent, "Empty fixture");
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [
        empty,
        {
          ...row(agent, "Image fixture"),
          reference: { agent, key: "image" },
          updated: 1,
        },
      ],
      next: null,
      partial: false,
    });
    vi.mocked(nativeHistoryApi.read).mockImplementation(async (reference) => ({
      ...detail,
      messages:
        reference.key === "image"
          ? [{ role: "user", text: "", images: 1 }]
          : [],
    }));
    browse([access(agent)]);
    await screen.findByRole("button", { name: /Image fixture/ });
    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: /Empty fixture/ }),
      ).toBeNull(),
    );
    expect(screen.getByRole("button", { name: /Image fixture/ })).toBeVisible();
  },
);

it("removes a confirmed empty Doubao main chat and keeps another conversation selectable", async () => {
  const main = { ...row("doubaowork", "豆包"), nativeId: "123", project: null };
  vi.mocked(nativeHistoryApi.list).mockResolvedValue({
    rows: [
      main,
      {
        ...row("doubaowork", "Other chat"),
        reference: { ...main.reference, key: "other" },
        updated: 1,
      },
    ],
    next: null,
    partial: false,
  });
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [],
  });
  vi.spyOn(nativeHistoryApi, "readDoubaoAccount").mockResolvedValue({
    messages: [],
    next: null,
    complete: true,
    preserved: true,
  });
  browse([access("doubaowork")]);
  await screen.findByRole("button", { name: /Other chat/ });
  await waitFor(() =>
    expect(screen.queryByRole("button", { name: /豆包/ })).toBeNull(),
  );
});

it("retries a failed Doubao page at the same cursor and retains the newest reply", async () => {
  const account = vi
    .spyOn(nativeHistoryApi, "readDoubaoAccount")
    .mockResolvedValueOnce({
      messages: [{ role: "assistant", text: "Latest reply", images: 0 }],
      next: "20",
      complete: false,
    })
    .mockRejectedValueOnce("sessionHistory.doubaoAccountUnavailable")
    .mockResolvedValueOnce({
      messages: [{ role: "user", text: "Recovered question", images: 0 }],
      next: null,
      complete: true,
    });
  const selected = { ...row("doubaowork"), nativeId: "123" };
  mount(
    <HistoryTranscript
      row={selected}
      stores={[access("doubaowork")]}
      trashBusy={false}
      onTrash={vi.fn()}
      onRefresh={vi.fn()}
    />,
  );
  fireEvent.click(
    await screen.findByRole("button", { name: "sessionHistory.retryEarlier" }),
  );
  await screen.findByText("Recovered question");
  expect(screen.getByText("Latest reply")).toBeVisible();
  expect(account.mock.calls.map((call) => call[1])).toEqual([null, "20", "20"]);
});

it.each(["list", "menu", "focus"])(
  "refreshes appended Doubao messages via %s without a catalog change",
  async (entry) => {
    const selected = { ...row("doubaowork"), nativeId: "123" };
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [selected],
      next: null,
      partial: false,
    });
    const original = { role: "user", text: "Original prompt", images: 0 };
    const account = vi
      .spyOn(nativeHistoryApi, "readDoubaoAccount")
      .mockResolvedValueOnce({
        messages: [original],
        next: null,
        complete: true,
      })
      .mockResolvedValue({
        messages: [
          original,
          { role: "user", text: "Appended prompt", images: 0 },
          { role: "assistant", text: "Appended reply", images: 0 },
        ],
        next: null,
        complete: true,
      });
    browse([access("doubaowork")]);
    await screen.findByText("Original prompt");
    if (entry === "focus") fireEvent(window, new Event("focus"));
    else if (entry === "list") fireEvent.click(btn("sessionHistory.refresh"));
    else {
      fireEvent.keyDown(btn("sessionHistory.cleanup.more"), { key: "Enter" });
      fireEvent.click(
        await screen.findByRole("menuitem", { name: "sessionHistory.refresh" }),
      );
    }
    await screen.findByText("Appended reply");
    expect(screen.getByText("Appended prompt")).toBeVisible();
    expect(screen.getByText("Original prompt")).toBeVisible();
    expect(account).toHaveBeenNthCalledWith(2, selected.reference, null);
  },
);

it.each([true, false])(
  "restores Doubao clipboard images only for matching prompts (match %s)",
  async (match) => {
    const source = "data:image/png;base64,iVBORw0KGgo=";
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [
        { role: "user", text: "Question", images: 1, imageUrls: [source] },
        {
          role: "assistant",
          text: "Desktop reply",
          images: 0,
          steps: [{ kind: "progress", text: "Checking the image" }],
        },
      ],
    });
    vi.spyOn(nativeHistoryApi, "readDoubaoAccount").mockResolvedValue({
      messages: [
        { role: "user", text: match ? "Question" : "Other", images: 1 },
        { role: "assistant", text: "Desktop reply", images: 0 },
      ],
      next: null,
      complete: true,
    });
    mount(
      <HistoryTranscript
        row={{ ...row("doubaowork"), nativeId: "123" }}
        stores={[access("doubaowork")]}
        trashBusy={false}
        onTrash={vi.fn()}
        onRefresh={vi.fn()}
      />,
    );
    await screen.findByText("Desktop reply");
    await waitFor(() =>
      expect(!!screen.queryByText("sessionHistory.stepRecords")).toBe(match),
    );
    expect(screen.queryAllByRole("img")).toHaveLength(match ? 1 : 0);
    expect(!!screen.queryByText("sessionHistory.imagesUnavailable")).toBe(
      !match,
    );
  },
);

it.each(inventory)(
  "shows recorded web searches and their outcomes for %s",
  async (agent) => {
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [
        ...detail.messages,
        {
          role: "assistant",
          text: "Search answer",
          images: 0,
          steps: [
            { kind: "toolCall", name: "WebSearch", callIndex: 0 },
            {
              kind: "toolResult",
              name: "WebSearch",
              callIndex: 0,
              failed: false,
            },
            { kind: "toolCall", name: "web_search", callIndex: 1 },
            {
              kind: "toolResult",
              name: "web_search",
              callIndex: 1,
              failed: true,
            },
          ],
        },
      ],
    });
    const view = transcript(agent);
    await screen.findByText("Search answer");
    const summary = view.container.querySelector(".history-steps > summary")!;
    expect(summary).toHaveTextContent("sessionHistory.activityWebSearches");
    expect(summary).toHaveTextContent("sessionHistory.activityWebSearchFailed");
    fireEvent.click(summary);
    expect(
      screen.getAllByText("sessionHistory.activityWebSearch"),
    ).toHaveLength(2);
    expect(
      view.container.querySelectorAll('[data-outcome="failed"]'),
    ).toHaveLength(1);
  },
);

it("identifies tool discovery and failed Cowork web searches in the collapsed activity", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [
      ...detail.messages,
      {
        role: "assistant",
        text: "Search failed",
        images: 0,
        steps: [
          {
            kind: "toolCall",
            name: "ToolSearch",
            detail: "WebSearch",
            callIndex: 0,
          },
          {
            kind: "toolResult",
            name: "ToolSearch",
            callIndex: 0,
            failed: false,
          },
          { kind: "toolCall", name: "WebSearch", callIndex: 1 },
          { kind: "toolCall", name: "WebSearch", callIndex: 2 },
          { kind: "toolResult", name: "WebSearch", callIndex: 2, failed: true },
          { kind: "toolResult", name: "WebSearch", callIndex: 1, failed: true },
        ],
      },
    ],
  });
  const view = transcript("claude-desktop");
  await screen.findByText("Search failed");
  const summary = view.container.querySelector(".history-steps > summary")!;
  expect(summary).toHaveTextContent("sessionHistory.activityToolSearches");
  expect(summary).toHaveTextContent("sessionHistory.activityWebSearchFailed");
  fireEvent.click(summary);
  expect(screen.getAllByText("sessionHistory.stepStatusFailed")).toHaveLength(
    2,
  );
});

it("shows a concise activity summary and opens a tool's recorded detail", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [
      ...detail.messages,
      {
        role: "assistant",
        text: "Final answer",
        images: 0,
        steps: [
          {
            kind: "toolCall",
            name: "bash",
            callIndex: 0,
            detail: "Inspect generated file",
          },
          { kind: "toolResult", name: "bash", callIndex: 0, failed: false },
          {
            kind: "toolCall",
            name: "write",
            callIndex: 1,
            detail: "scene.svg",
          },
          { kind: "toolResult", name: "write", callIndex: 1, failed: false },
        ],
      },
    ],
  });
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  const view = mount(
    <I18nextProvider i18n={i18n}>
      <HistoryTranscript
        row={row("deepseek-harness")}
        stores={[access("deepseek-harness")]}
        trashBusy={false}
        onTrash={vi.fn()}
        onRefresh={vi.fn()}
      />
    </I18nextProvider>,
  );
  expect(await screen.findByText("Final answer")).toBeVisible();
  const group =
    view.container.querySelector<HTMLDetailsElement>(".history-steps")!;
  expect(group.querySelector("summary")).toHaveTextContent("Ran commands");
  expect(group.querySelector("summary")).toHaveTextContent("Wrote files");
  fireEvent.click(group.querySelector("summary")!);
  const command =
    view.container.querySelector<HTMLDetailsElement>(".history-operation")!;
  expect(command.querySelector("summary")).toHaveTextContent(
    "Inspect generated file",
  );
  expect(command.open).toBe(false);
  fireEvent.click(command.querySelector("summary")!);
  expect(command.open).toBe(true);
  expect(command.querySelector(".history-operation-body")).toHaveTextContent(
    "Inspect generated file",
  );
  expect(command.querySelector(".history-operation-body")).toHaveTextContent(
    "bash completed",
  );
  const write = view.container.querySelectorAll(".history-operation")[1];
  expect(write.querySelector("summary")).toHaveTextContent("scene.svg");
  expect(screen.getByText("Final answer")).toBeVisible();
});

it("shows WorkBuddy AI discovery and deferred tool names without empty disclosures", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [
      {
        role: "assistant",
        text: "Image delivered",
        images: 0,
        steps: [
          { kind: "thinking" },
          {
            kind: "toolCall",
            name: "ToolSearch",
            detail: "ImageGen",
            callIndex: 0,
          },
          {
            kind: "toolResult",
            name: "ToolSearch",
            failed: false,
            callIndex: 0,
          },
          {
            kind: "toolCall",
            name: "DeferExecuteTool",
            detail: "ImageGen",
            callIndex: 1,
          },
          {
            kind: "toolResult",
            name: "DeferExecuteTool",
            failed: false,
            callIndex: 1,
          },
          { kind: "toolResult", name: "UnknownTool", failed: false },
        ],
      },
    ],
  });
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  const view = mount(
    <I18nextProvider i18n={i18n}>
      <HistoryTranscript
        row={row("workbuddy-ai")}
        stores={[access("workbuddy-ai")]}
        trashBusy={false}
        onTrash={vi.fn()}
        onRefresh={vi.fn()}
      />
    </I18nextProvider>,
  );
  expect(await screen.findByText("Image delivered")).toBeVisible();
  const group = view.container.querySelector(".history-steps")!;
  fireEvent.click(group.querySelector("summary")!);
  const recorded = group.querySelectorAll("details.history-operation");
  expect(recorded).toHaveLength(2);
  for (const operation of recorded) {
    fireEvent.click(operation.querySelector("summary")!);
    expect(
      operation.querySelector(".history-operation-body"),
    ).toHaveTextContent("ImageGen");
  }
  expect(group.querySelector(".history-operation-static")).toHaveTextContent(
    "UnknownTool",
  );
  expect(group).not.toHaveTextContent("No additional details available");
  expect(group).not.toHaveTextContent("No thinking details available");
});

it.each(["t3code", "kimi"] as const)(
  "shows saved command details for %s when its operation is expanded",
  async (agent) => {
    const name = agent === "t3code" ? "command_execution" : "Bash";
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [
        {
          role: "assistant",
          text: "Final answer",
          images: 0,
          steps: [
            { kind: "toolCall", name, callIndex: 0, command: "printf fixture" },
            { kind: "toolCall", name, callIndex: 1 },
            { kind: "toolResult", name, callIndex: 1, failed: false },
            {
              kind: "toolResult",
              name,
              callIndex: 0,
              failed: true,
              output: "first line\n<redacted>",
            },
          ],
        },
      ],
    });
    const i18n = createInstance();
    await i18n.init({ lng: "en", resources: { en: { translation: en } } });
    const view = mount(
      <I18nextProvider i18n={i18n}>
        <HistoryTranscript
          row={row(agent)}
          stores={[access(agent)]}
          trashBusy={false}
          onTrash={vi.fn()}
          onRefresh={vi.fn()}
        />
      </I18nextProvider>,
    );
    expect(await screen.findByText("Final answer")).toBeVisible();
    fireEvent.click(view.container.querySelector(".history-steps > summary")!);
    const [first, second] =
      view.container.querySelectorAll(".history-operation");
    expect(first).toHaveAttribute("data-outcome", "failed");
    fireEvent.click(first.querySelector("summary")!);
    expect(first.querySelectorAll("pre")[0].textContent).toBe("printf fixture");
    expect(first.querySelectorAll("pre")[1].textContent).toBe(
      "first line\n<redacted>",
    );
    expect(second).toHaveTextContent("Completed");
    expect(second.querySelector("summary")).toBeNull();
    expect(second.querySelector("pre")).toBeNull();
  },
);

it("shows each concurrent Kimi media read once, including its outcome", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [
      ...detail.messages,
      {
        role: "assistant",
        text: "Answer",
        images: 0,
        steps: [
          { kind: "toolCall", name: "ReadMediaFile", callIndex: 0 },
          { kind: "toolCall", name: "ReadMediaFile", callIndex: 1 },
          {
            kind: "toolResult",
            name: "ReadMediaFile",
            failed: false,
            callIndex: 1,
          },
          {
            kind: "toolResult",
            name: "ReadMediaFile",
            failed: true,
            callIndex: 0,
          },
        ],
      },
    ],
  });
  const view = transcript("kimi");
  await screen.findByText("Answer");
  const operations = view.container.querySelectorAll(".history-step-entry");
  expect(operations).toHaveLength(2);
  expect(operations[0]).toHaveTextContent("sessionHistory.stepStatusFailed");
  expect(operations[1]).toHaveTextContent("sessionHistory.stepStatusCompleted");
});

it("renders a timed Doubao file operation and keeps the answer visible", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [
      ...detail.messages,
      {
        role: "assistant",
        text: "Answer",
        images: 0,
        steps: [
          { kind: "elapsed", seconds: 11 },
          { kind: "fileRead", file: "photo.png", failed: false },
        ],
      },
    ],
  });
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  const view = mount(
    <I18nextProvider i18n={i18n}>
      <HistoryTranscript
        row={row("doubaowork")}
        stores={[access("doubaowork")]}
        trashBusy={false}
        onRefresh={vi.fn()}
        onTrash={vi.fn()}
      />
    </I18nextProvider>,
  );
  expect(await screen.findByText("Answer")).toBeVisible();
  const summary = view.container.querySelector("summary")!;
  expect(summary).toHaveTextContent("11");
  fireEvent.click(summary);
  expect(screen.getByText("Read file contents")).toBeVisible();
  expect(screen.getByText("photo.png")).toBeVisible();
  expect(screen.getByText("Answer")).toBeVisible();
});

it("automatically reads Doubao desktop text without a CLI action", async () => {
  const account = vi
    .spyOn(nativeHistoryApi, "readDoubaoAccount")
    .mockResolvedValue({
      messages: [
        { role: "user", text: "Suggested prompt", images: 0 },
        { role: "assistant", text: "Desktop reply", images: 0 },
      ],
      next: null,
      complete: true,
    });
  const selected = { ...row("doubaowork"), nativeId: "123" };
  mount(
    <HistoryTranscript
      row={selected}
      stores={[access("doubaowork")]}
      trashBusy={false}
      onTrash={vi.fn()}
      onRefresh={vi.fn()}
    />,
  );
  await screen.findByText("Desktop reply");
  expect(account).toHaveBeenCalledWith(selected.reference, null);
  expect(screen.queryByText("Fixture question")).not.toBeInTheDocument();
  expect(
    screen.queryByText("sessionHistory.doubaoCopyResume"),
  ).not.toBeInTheDocument();
});

it("keeps the saved reply after a partial Doubao sync and can show desktop pages", async () => {
  const question = { role: "user", text: "Same question", images: 0 };
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [
      question,
      { role: "assistant", text: "Saved complete answer", images: 0 },
    ],
  });
  vi.spyOn(nativeHistoryApi, "readDoubaoAccount").mockResolvedValue({
    messages: [
      question,
      { role: "assistant", text: "Some desktop text", images: 0 },
    ],
    next: null,
    complete: false,
    preserved: false,
  });
  mount(
    <HistoryTranscript
      row={{ ...row("doubaowork"), nativeId: "123" }}
      stores={[access("doubaowork")]}
      trashBusy={false}
      onTrash={vi.fn()}
      onRefresh={vi.fn()}
    />,
  );
  await screen.findByText("sessionHistory.partialTranscript");
  expect(screen.getByText("Saved complete answer")).toBeVisible();
  fireEvent.click(btn("sessionHistory.doubaoShowDesktopHistory"));
  expect(screen.getByText("Some desktop text")).toBeVisible();
  fireEvent.click(btn("sessionHistory.doubaoShowSavedHistory"));
  expect(screen.getByText("Saved complete answer")).toBeVisible();
});

it("shows a recovered Doubao repository prompt before its desktop reply", async () => {
  vi.spyOn(nativeHistoryApi, "readDoubaoAccount").mockResolvedValue({
    messages: [
      {
        role: "user",
        text: "[fixture/project](https://github.com/fixture/project) · main\n\nHow do I download the release?",
        images: 0,
      },
      { role: "assistant", text: "Open the Releases page.", images: 0 },
    ],
    next: null,
    complete: true,
    preserved: true,
  });
  mount(
    <HistoryTranscript
      row={{ ...row("doubaowork"), nativeId: "123" }}
      stores={[access("doubaowork")]}
      trashBusy={false}
      onTrash={vi.fn()}
      onRefresh={vi.fn()}
    />,
  );
  const question = await screen.findByText("How do I download the release?");
  const answer = screen.getByText("Open the Releases page.");
  expect(
    question.compareDocumentPosition(answer) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  expect(screen.getByRole("link", { name: "fixture/project" })).toHaveAttribute(
    "href",
    "https://github.com/fixture/project",
  );
});

it.each([
  "sessionHistory.bodyNativeDisconnected",
  "sessionHistory.doubaoAccountMismatch",
])(
  "handles a reopened Doubao conversation when the second sync returns %s",
  async (reason) => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const selected = { ...row("doubaowork"), nativeId: "123" };
    const store = access("doubaowork");
    const account = vi
      .spyOn(nativeHistoryApi, "readDoubaoAccount")
      .mockResolvedValueOnce({
        messages: [
          { role: "assistant", text: "Synced image description", images: 0 },
        ],
        next: null,
        complete: true,
        preserved: true,
      })
      .mockRejectedValue(reason);
    const panel = (visible: boolean) => (
      <QueryClientProvider client={client}>
        {visible && (
          <HistoryTranscript
            row={selected}
            stores={[store]}
            trashBusy={false}
            onTrash={vi.fn()}
            onRefresh={vi.fn()}
          />
        )}
      </QueryClientProvider>
    );
    const view = render(panel(true));
    expect(await screen.findByText("Synced image description")).toBeVisible();
    view.rerender(panel(false));
    view.rerender(panel(true));
    await waitFor(() => expect(account).toHaveBeenCalledTimes(2));
    expect(
      await screen.findByText(
        reason === "sessionHistory.bodyNativeDisconnected"
          ? "sessionHistory.doubaoHistoryDisconnected"
          : reason,
      ),
    ).toBeVisible();
    if (reason === "sessionHistory.bodyNativeDisconnected") {
      expect(screen.getByText("Synced image description")).toBeVisible();
      expect(
        screen.getByText("sessionHistory.desktopHistoryPreviousSync"),
      ).toBeVisible();
    } else {
      expect(screen.queryByText("Synced image description")).toBeNull();
      expect(screen.getByText("Fixture question")).toBeVisible();
    }
    client.clear();
  },
);

it.each([
  "sessionHistory.doubaoAccountUnavailable",
  "sessionHistory.doubaoAccountMismatch",
])("retains local Doubao text and explains %s", async (reason) => {
  vi.spyOn(nativeHistoryApi, "readDoubaoAccount").mockRejectedValue(reason);
  mount(
    <HistoryTranscript
      row={{ ...row("doubaowork"), nativeId: "123" }}
      stores={[access("doubaowork")]}
      trashBusy={false}
      onTrash={vi.fn()}
      onRefresh={vi.fn()}
    />,
  );
  expect(await screen.findByText(reason)).toBeVisible();
  expect(screen.getByText("Fixture question")).toBeVisible();
  expect(btn("sessionHistory.doubaoSyncFullHistory")).toBeEnabled();
  const status = screen.getByRole("status");
  expect(
    within(status).getByText("sessionHistory.desktopHistoryLocal"),
  ).toBeVisible();
  expect(
    within(status).getByText("sessionHistory.desktopHistorySyncUnavailable"),
  ).toBeVisible();
  expect(
    screen.queryByText("sessionHistory.desktopHistoryUnavailable"),
  ).toBeNull();
  expect(within(status).getByText(reason)).toBeVisible();
  expect(
    within(status).getByRole("button", {
      name: "sessionHistory.doubaoSyncFullHistory",
    }),
  ).toBeEnabled();
  expect(status).not.toHaveAttribute("data-tone", "warning");
  expect(
    screen.queryByText("sessionHistory.doubaoNoLocalTranscript"),
  ).toBeNull();
});

it("only reports unavailable Doubao text when there is no visible transcript", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [],
  });
  vi.spyOn(nativeHistoryApi, "readDoubaoAccount").mockRejectedValue(
    "sessionHistory.doubaoAccountUnavailable",
  );
  mount(
    <HistoryTranscript
      row={{ ...row("doubaowork"), nativeId: "123" }}
      stores={[access("doubaowork")]}
      trashBusy={false}
      onTrash={vi.fn()}
      onRefresh={vi.fn()}
    />,
  );
  expect(
    await screen.findByText("sessionHistory.desktopHistoryUnavailable"),
  ).toBeVisible();
  expect(screen.queryByText("sessionHistory.desktopHistoryLocal")).toBeNull();
  expect(btn("sessionHistory.doubaoReadAccount")).toBeEnabled();
});

it("does not read Doubao desktop messages without a local reading grant", async () => {
  const account = vi.spyOn(nativeHistoryApi, "readDoubaoAccount");
  mount(
    <HistoryTranscript
      row={{ ...row("doubaowork"), nativeId: "123" }}
      stores={[{ ...access("doubaowork"), granted: false }]}
      trashBusy={false}
      onTrash={vi.fn()}
      onRefresh={vi.fn()}
    />,
  );
  expect(await screen.findByText("sessionHistory.denied")).toBeVisible();
  expect(account).not.toHaveBeenCalled();
});

it("loads earlier Doubao pages in chronological order without claiming a complete first page", async () => {
  const account = vi
    .spyOn(nativeHistoryApi, "readDoubaoAccount")
    .mockResolvedValueOnce({
      messages: [
        { role: "assistant", text: "Newest desktop reply", images: 0 },
      ],
      next: "20",
      complete: false,
    })
    .mockResolvedValueOnce({
      messages: [{ role: "user", text: "Earlier desktop question", images: 0 }],
      next: null,
      complete: true,
    });
  const selected = { ...row("doubaowork"), nativeId: "123" };
  mount(
    <HistoryTranscript
      row={selected}
      stores={[access("doubaowork")]}
      trashBusy={false}
      onTrash={vi.fn()}
      onRefresh={vi.fn()}
    />,
  );
  await screen.findByText("Newest desktop reply");
  await screen.findByText("Earlier desktop question");
  expect(account).toHaveBeenLastCalledWith(selected.reference, "20");
});

it.each(["en", "zh", "ja", "zh-TW"])(
  "shows a plain dollar sign for session cost and cache savings in %s",
  async (language) => {
    const i18n = createInstance();
    await i18n.init({
      lng: language,
      fallbackLng: "en",
      resources: { en: { translation: en } },
    });
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [
        {
          ...row("codex", "Priced session"),
          costUsd: "0.123456",
          metrics: { cacheSavedUsd: "0.08", redactions: 0 },
        },
      ],
      next: null,
      partial: false,
    });
    mount(
      <I18nextProvider i18n={i18n}>
        <NativeHistoryBrowser stores={[access("codex")]} />
      </I18nextProvider>,
    );
    const card = await screen.findByRole("button", { name: /Priced session/ });
    expect(within(card).getByText("$0.123456")).toBeVisible();
    expect(await screen.findByText(/≈\$0\.08 saved/)).toBeVisible();
  },
);
it.each(inventory)(
  "keeps %s cost and redaction metrics in a separate stable row",
  async (agent) => {
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [
        {
          ...row(agent, "Metric layout fixture"),
          costUsd: "0.000023",
          metrics: { redactions: 2 },
        },
      ],
      next: null,
      partial: false,
    });
    browse([access(agent)]);
    const card = await screen.findByRole("button", {
      name: /Metric layout fixture/,
    });
    const model = card.querySelector(".history-card-model");
    expect(card.querySelector("strong")).toHaveAttribute(
      "title",
      "Metric layout fixture",
    );
    expect(model).toHaveAttribute("title", model?.textContent);
    const metrics = card.querySelector(".history-card-metrics");
    expect(model).not.toContainElement(metrics as HTMLElement);
    expect(metrics?.firstElementChild).toHaveClass("history-card-cost");
    expect(metrics?.lastElementChild).toHaveClass("history-redactions");
    expect(metrics?.firstElementChild).toHaveTextContent("0.000023");
    expect(metrics?.lastElementChild).toHaveTextContent(
      "sessionHistory.redactionCount",
    );
  },
);

it("omits missing card metrics while retaining an independently available redaction count", async () => {
  vi.mocked(nativeHistoryApi.list).mockResolvedValue({
    rows: [
      row("codex", "No metrics"),
      {
        ...row("codex", "Redactions only"),
        reference: { agent: "codex", key: "redactions-only" },
        metrics: { redactions: 1 },
      },
      {
        ...row("codex", "Zero cost"),
        reference: { agent: "codex", key: "zero-cost" },
        costUsd: "0",
      },
    ],
    next: null,
    partial: false,
  });
  browse([access("codex")]);
  const empty = await screen.findByRole("button", { name: /No metrics/ });
  expect(empty.querySelector(".history-card-metrics")).toBeNull();
  const masked = screen.getByRole("button", { name: /Redactions only/ });
  expect(masked.querySelector(".history-card-cost")).toBeNull();
  expect(masked.querySelector(".history-redactions")).not.toBeNull();
  expect(
    screen
      .getByRole("button", { name: /Zero cost/ })
      .querySelector(".history-card-cost"),
  ).toHaveTextContent("0.00");
});

it.each(["workbuddy", "workbuddy-ai"] as const)(
  "prefers USD and falls back to native credits for %s",
  async (agent) => {
    const i18n = createInstance();
    await i18n.init({ lng: "en", resources: { en: { translation: en } } });
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [
        { ...row(agent, "Credit session"), costCredits: "1.75" },
        {
          ...row(agent, "Priced session"),
          reference: { agent, key: "second" },
          costCredits: "1.75",
          costUsd: "0.07",
          metrics: { redactions: 2 },
        },
      ],
      next: null,
      partial: false,
    });
    mount(
      <I18nextProvider i18n={i18n}>
        <NativeHistoryBrowser stores={[access(agent)]} />
      </I18nextProvider>,
    );
    const credit = await screen.findByRole("button", {
      name: /Credit session/,
    });
    expect(within(credit).getByText("1.75 credits")).toBeVisible();
    const priced = screen.getByRole("button", { name: /Priced session/ });
    expect(within(priced).getByText(/\$0\.07/)).toBeVisible();
    expect(within(priced).queryByText("1.75 credits")).toBeNull();
    expect(priced.querySelector(".history-redactions")).not.toBeNull();
  },
);
it("keeps short matches from another Agent when one scan fails", async () => {
  vi.mocked(nativeHistoryApi.list).mockImplementation(async (agent) => ({
    rows: [{ ...row(agent), trashable: true }],
    next: null,
    partial: false,
  }));
  vi.spyOn(historyTrashApi, "short").mockImplementation(async (agent, refs) => {
    if (agent === "gemini") throw "sessionHistory.denied";
    return refs;
  });
  browse([access("pi"), access("gemini")]);
  await screen.findByRole("heading", { name: /^(pi|gemini)$/ });
  fireEvent.click(btn("sessionHistory.cleanup.start"));
  fireEvent.click(btn("sessionHistory.cleanup.short"));
  await waitFor(() =>
    expect(screen.getByRole("checkbox", { name: "pi" })).toBeChecked(),
  );
  expect(screen.getByRole("checkbox", { name: "gemini" })).not.toBeChecked();
  expect(screen.getByRole("alert")).toBeVisible();
});

it("selects short native conversations from both TRAE editions in All Agents", async () => {
  const agents = ["trae", "trae-intl", "codex"] as const;
  vi.mocked(nativeHistoryApi.list).mockImplementation(async (agent) => ({
    rows: [{ ...row(agent), trashable: true }],
    next: null,
    partial: false,
  }));
  const short = vi
    .spyOn(historyTrashApi, "short")
    .mockImplementation(async (_agent, refs) => refs);
  const move = vi.spyOn(historyTrashApi, "move").mockResolvedValue();
  browse(agents.map((agent) => access(agent)));
  await screen.findByRole("heading", { name: /^(trae|trae-intl|codex)$/ });
  fireEvent.click(btn("sessionHistory.cleanup.start"));
  fireEvent.click(btn("sessionHistory.cleanup.short"));
  for (const agent of agents) {
    await waitFor(() =>
      expect(screen.getByRole("checkbox", { name: agent })).toBeChecked(),
    );
    expect(short).toHaveBeenCalledWith(agent, [row(agent).reference]);
  }
  expect(move).not.toHaveBeenCalled();
});

it("starts turn one with the first user even after an assistant greeting", async () => {
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [
      { role: "assistant", text: "Welcome", images: 0 },
      { role: "user", text: "First question", images: 0 },
      { role: "assistant", text: "First reply", images: 0 },
    ],
  });
  mount(
    <I18nextProvider i18n={i18n}>
      <HistoryTranscript
        row={row("pi")}
        stores={[access("pi")]}
        trashBusy={false}
        onTrash={vi.fn()}
        onRefresh={vi.fn()}
      />
    </I18nextProvider>,
  );
  expect(await screen.findByText(/Turns: 1$/)).toBeVisible();
  expect(screen.getByText("You · Turn 1")).toBeVisible();
  expect(screen.getByText("Welcome")).toBeVisible();
});

it.each(inventory)(
  "shows the confirmed native user turn count for %s history",
  async (agent) => {
    const i18n = createInstance();
    await i18n.init({ lng: "en", resources: { en: { translation: en } } });
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      complete: false,
      turnCount: 2,
      messages: [{ role: "user", text: "First", images: 0 }],
    });
    mount(
      <I18nextProvider i18n={i18n}>
        <HistoryTranscript
          row={row(agent)}
          stores={[access(agent)]}
          trashBusy={false}
          onTrash={vi.fn()}
          onRefresh={vi.fn()}
        />
      </I18nextProvider>,
    );
    expect(await screen.findByText(/Turns: 2$/)).toBeVisible();
  },
);
it.each(launchers)(
  "allows retry after a clipboard failure for %s",
  async (agent) => {
    const write = vi
      .spyOn(clipboard, "copyText")
      .mockRejectedValueOnce(new Error("clipboard fixture"))
      .mockResolvedValue(undefined);
    transcript(agent);
    fireEvent.click(
      await screen.findByRole("button", { name: "sessionHistory.continue" }),
    );
    const panel = within(await screen.findByRole("dialog"));
    const button = panel.getByRole("button", {
      name: "sessionHistory.copyCommand",
    });
    fireEvent.click(button);
    expect(await panel.findByRole("alert")).toHaveTextContent(
      "sessionHistory.copyCommandFailed",
    );
    expect(button).not.toHaveAttribute("data-copied", "true");
    expect(panel.getByText("sessionHistory.methods.recommended")).toBeVisible();
    fireEvent.click(button);
    expect(
      await panel.findByRole("button", { name: "sessionHistory.copied" }),
    ).toBe(button);
    expect(panel.queryByRole("alert")).toBeNull();
    expect(write).toHaveBeenCalledTimes(2);
  },
);

it.each(launchers)(
  "confirms a partial copy from %s with the create button",
  async (agent) => {
    const other = agent === "opencode" ? "claude" : "opencode";
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      complete: false,
      messages: [{ role: "user", text: "Recoverable turn", images: 0 }],
      targets: [
        { agent: other, scope: "target", home: "/target", cliAvailable: true },
      ],
    });
    transcript(agent);
    fireEvent.click(
      await screen.findByRole("button", { name: "sessionHistory.continue" }),
    );
    const enter = () =>
      fireEvent.click(
        screen.getByRole("button", { name: /sessionHistory.switchAgent/ }),
      );
    enter();
    expect(screen.getByText("sessionHistory.partialCopyNotice")).toBeVisible();
    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(btn("sessionHistory.methods.convertCopy")).toBeEnabled();
    expect(btn("sessionHistory.methods.convertOpen")).toBeEnabled();
    fireEvent.click(btn("common.back"));
    expect(nativeHistoryApi.act).not.toHaveBeenCalled();
    enter();
    fireEvent.click(btn("sessionHistory.methods.convertOpen"));
    await waitFor(() =>
      expect(nativeHistoryApi.act).toHaveBeenCalledWith(
        expect.objectContaining({
          allowPartial: true,
          target: other,
          revision: "r",
          open: true,
        }),
      ),
    );
  },
);

it.each(["convertOpen", "convertCopy"] as const)(
  "keeps %s busy until the reviewed copy is ready and then closes",
  async (method) => {
    let finishCreation!: () => void;
    const creation = new Promise<void>((resolve) => {
      finishCreation = resolve;
    });
    vi.mocked(nativeHistoryApi.act).mockImplementation(async () => {
      await creation;
      return {
        command: "fixture command",
        id: "fixture",
        opened: method === "convertOpen",
      };
    });
    vi.mocked(nativeHistoryApi.act).mockRejectedValueOnce(
      "sessionHistory.changed",
    );
    let finishWrite!: () => void;
    const write = new Promise<void>((resolve) => {
      finishWrite = resolve;
    });
    vi.spyOn(clipboard, "copyPendingText").mockImplementation(
      async (command) => {
        await command;
        await write;
      },
    );
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      continuationRevision: "reviewed-history",
      targets: [
        {
          agent: "opencode",
          scope: "target",
          home: "/target",
          cliAvailable: true,
        },
      ],
    });
    transcript("codex");
    fireEvent.click(
      await screen.findByRole("button", { name: "sessionHistory.continue" }),
    );
    fireEvent.click(btn("sessionHistory.switchAgent"));
    fireEvent.click(btn("sessionHistory.methods." + method));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("sessionHistory.changed"),
    );
    const panel = screen.getByRole("dialog");
    const selected = btn("sessionHistory.methods." + method);
    await waitFor(() => expect(selected).toBeEnabled());
    expect(toast.success).not.toHaveBeenCalled();
    fireEvent.click(selected);
    expect(selected).toHaveAttribute("aria-busy", "true");
    expect(selected.querySelector("svg")).toBeInTheDocument();
    expect(btn("sessionHistory.methods.convertOpen")).toBeDisabled();
    expect(btn("sessionHistory.methods.convertCopy")).toBeDisabled();
    fireEvent.click(selected);
    fireEvent.keyDown(panel, { key: "Escape" });
    expect(panel).toBeVisible();
    expect(toast.success).not.toHaveBeenCalled();
    expect(screen.queryByText("sessionHistory.methods.preparing")).toBeNull();
    await waitFor(() =>
      expect(nativeHistoryApi.act).toHaveBeenCalledWith(
        expect.objectContaining({
          revision: "reviewed-history",
          target: "opencode",
          open: method === "convertOpen",
        }),
      ),
    );
    expect(nativeHistoryApi.act).toHaveBeenCalledTimes(2);
    await act(async () => finishCreation());
    if (method === "convertCopy") {
      expect(selected).toBeDisabled();
      expect(panel).toBeVisible();
      expect(toast.success).not.toHaveBeenCalled();
    }
    await act(async () => finishWrite());
    await waitFor(() => expect(panel).not.toBeInTheDocument());
    expect(toast.success).toHaveBeenCalledTimes(1);
  },
);
it("keeps a reviewed handoff available when another detail page was read after an append", async () => {
  vi.mocked(nativeHistoryApi.read).mockImplementation(async (_ref, offset) => ({
    ...detail,
    continuationRevision: offset ? undefined : "reviewed-history",
    revision: offset ? "newer" : "original",
    next: offset ? null : 40,
    targets: [
      {
        agent: "opencode",
        scope: "target",
        home: "/target",
        cliAvailable: true,
      },
    ],
    messages: [
      {
        role: "user",
        text: offset ? "Later page" : "Reviewed page",
        images: 0,
      },
    ],
  }));
  transcript("codex");
  fireEvent.click(
    await screen.findByRole("button", { name: "sessionHistory.more" }),
  );
  await screen.findByText("sessionHistory.newerMessages");
  expect(screen.queryByText("Later page")).toBeNull();
  fireEvent.click(btn("sessionHistory.continue"));
  fireEvent.click(btn("sessionHistory.switchAgent"));
  fireEvent.click(btn("sessionHistory.methods.convertOpen"));
  await waitFor(() =>
    expect(nativeHistoryApi.act).toHaveBeenCalledWith(
      expect.objectContaining({
        revision: "reviewed-history",
        target: "opencode",
      }),
    ),
  );
});
it.each(launchers)(
  "retries the converted command from %s without creating another session",
  async (agent) => {
    const write = vi
      .spyOn(clipboard, "copyPendingText")
      .mockRejectedValueOnce(new Error("clipboard unavailable"))
      .mockResolvedValueOnce(undefined);
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      targets: [
        {
          agent: agent === "opencode" ? "claude" : "opencode",
          scope: "target",
          home: "/target",
          cliAvailable: true,
        },
      ],
    });
    vi.mocked(nativeHistoryApi.act).mockResolvedValue({
      command: "converted fixture command",
      id: "fixture",
      opened: false,
    });
    transcript(agent);
    fireEvent.click(
      await screen.findByRole("button", { name: "sessionHistory.continue" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: /sessionHistory.switchAgent/ }),
    );
    fireEvent.click(btn("sessionHistory.methods.convertCopy"));
    expect(await screen.findByText("converted fixture command")).toBeVisible();
    expect(toast.success).not.toHaveBeenCalled();
    fireEvent.click(btn("sessionHistory.copyCommand"));
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledExactlyOnceWith(
        "sessionHistory.convertedCommandCopied",
        expect.objectContaining({ duration: 6000 }),
      ),
    );
    expect(
      screen.queryByText("sessionHistory.convertedCommandCopied"),
    ).toBeNull();
    await expect(write.mock.calls[1][0]).resolves.toBe(
      "converted fixture command",
    );
    expect(nativeHistoryApi.act).toHaveBeenCalledTimes(1);
  },
);

it("does not copy an old command after its source revision becomes stale", async () => {
  const write = vi.spyOn(clipboard, "copyText").mockResolvedValue(undefined);
  vi.mocked(nativeHistoryApi.resumeCommand).mockResolvedValueOnce(
    "checked fixture",
  );
  transcript("codex");
  fireEvent.click(
    await screen.findByRole("button", { name: "sessionHistory.continue" }),
  );
  const panel = within(await screen.findByRole("dialog"));
  await panel.findByText("checked fixture", { selector: "code" });
  vi.mocked(nativeHistoryApi.resumeCommand).mockRejectedValueOnce(
    "sessionHistory.changed",
  );
  fireEvent.click(
    panel.getByRole("button", { name: "sessionHistory.copyCommand" }),
  );
  expect(await panel.findByRole("alert")).toHaveTextContent(
    "sessionHistory.changed",
  );
  expect(write).not.toHaveBeenCalled();
});

it.each(launchers)(
  "uses the original scope and backend target order for %s",
  async (agent) => {
    const others = launchers.filter((a) => a !== agent).reverse();
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      targets: others.map((x) => ({
        agent: x,
        scope: x + "-scope",
        home: "/" + x,
        cliAvailable: true,
      })),
    });
    transcript(agent);
    const open = await screen.findByRole("button", {
      name: "sessionHistory.continue",
    });
    expect(btn("sessionHistory.exportMenu.title")).toBeVisible();
    fireEvent.click(open);
    expect(vi.mocked(nativeHistoryApi.resumeCommand)).toHaveBeenCalledWith(
      row(agent).reference,
      "r",
      "cli-scope",
    );
    const menu = within(await screen.findByRole("dialog"));
    const options = menu.getByRole("combobox", {
      name: "sessionHistory.targetAgent",
    });
    expect(
      within(options)
        .getAllByRole("option")
        .map((el) => (el as HTMLOptionElement).value),
    ).toEqual(others);
    fireEvent.click(
      menu.getByRole("button", {
        name:
          agent === "codex"
            ? "sessionHistory.methods.originalApp"
            : "sessionHistory.methods.originalCli",
      }),
    );
    await waitFor(() =>
      expect(nativeHistoryApi.act).toHaveBeenCalledWith({
        reference: row(agent).reference,
        target: agent,
        targetScope: "cli-scope",
        revision: "r",
        open: true,
        ...(agent === "codex" ? { desktop: true } : {}),
      }),
    );
    const receiptKey =
      agent === "codex"
        ? "sessionHistory.desktopOpened"
        : "sessionHistory.opened";
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledExactlyOnceWith(receiptKey),
    );
    expect(screen.queryByText(receiptKey)).toBeNull();
    for (const other of others) {
      await waitFor(() => expect(open).toBeEnabled());
      fireEvent.click(open);
      fireEvent.change(
        await screen.findByRole("combobox", {
          name: "sessionHistory.targetAgent",
        }),
        { target: { value: other } },
      );
      fireEvent.click(btn("sessionHistory.switchAgent"));
      fireEvent.click(btn("sessionHistory.methods.convertOpen"));
      await waitFor(() =>
        expect(nativeHistoryApi.act).toHaveBeenLastCalledWith({
          reference: row(agent).reference,
          target: other,
          targetScope: other + "-scope",
          revision: "r",
          open: true,
          terminal: "terminal",
        }),
      );
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
      expect(toast.success).toHaveBeenLastCalledWith(
        "sessionHistory.convertedOpened",
      );
    }
  },
);
it.each([
  ["sessionHistory.cliMissing", "sessionHistory.cliMissing"],
  [
    "sessionHistory.openCodeVersionUnsupported",
    "sessionHistory.openCodeVersionUnsupported",
  ],
  [
    "sessionHistory.openCodeLauncherUnsupported",
    "sessionHistory.openCodeLauncherUnsupported",
  ],
  ["sessionHistory.PrivateFixture", "sessionHistory.readFailed"],
])(
  "notifies once for a rejected operation, without echoing unknown error keys",
  async (error, expected) => {
    vi.mocked(nativeHistoryApi.act).mockRejectedValueOnce(error);
    transcript("codex");
    fireEvent.click(
      await screen.findByRole("button", { name: "sessionHistory.continue" }),
    );
    fireEvent.click(btn("sessionHistory.methods.originalApp"));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledExactlyOnceWith(expected),
    );
    expect(screen.queryByRole("alert")).toBeNull();
    expect(nativeHistoryApi.read).toHaveBeenCalledTimes(2);
  },
);
it.each(readOnly)(
  "browses %s with no continuation or historical export",
  async (agent) => {
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [{ role: "assistant", text: "Readable fixture", images: 0 }],
    });
    transcript(agent);
    expect(await screen.findByText("Readable fixture")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "sessionHistory.continue" }),
    ).toBeNull();
    expect(
      screen.getByText("sessionHistory.continuationUnavailable"),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "sessionHistory.exportMenu.title" }),
    ).toBeNull();
    expect(nativeHistoryApi.resumeCommand).not.toHaveBeenCalled();
  },
);
it.each(inventory)(
  "groups empty %s history and continuation guidance into one status",
  async (agent) => {
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [],
      bodyUnavailable: "sessionHistory.bodyNotRecorded",
    });
    transcript(agent);
    expect(
      await screen.findByText("sessionHistory.bodyNotRecorded"),
    ).toBeVisible();
    const status = screen.getByRole("status");
    expect(
      within(status).getByText("sessionHistory.emptyTranscriptTitle"),
    ).toBeVisible();
    expect(
      within(status).getByText("sessionHistory.bodyNotRecorded"),
    ).toBeVisible();
    if (readOnly.includes(agent)) {
      expect(
        within(status).getByText("sessionHistory.continuationUnavailable"),
      ).toBeVisible();
    }
  },
);
it.each(inventory)(
  "preserves the full %s native model and provider ahead of a shorter gateway name",
  async (agent) => {
    const label = "Fixture/Model · 示例供应商（API）";
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [
        { ...row(agent, "Named session"), model: label, matchKey: "same" },
      ],
      next: null,
      partial: false,
    });
    vi.mocked(nativeHistoryApi.observations).mockResolvedValue([
      { agent, key: "same", model: "short-name", updated: 99999 },
    ]);
    browse([access(agent)]);
    const card = await screen.findByRole("button", { name: /Named session/ });
    expect(card).toHaveTextContent(label);
  },
);

it.each(["Fixture", "Fixture · Example Provider"])(
  "shows a separately recorded supplier exactly once for %s",
  async (model) => {
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [
        {
          ...row("deepseek-harness", "Saved turn"),
          model,
          provider: "Example Provider",
        },
      ],
      next: null,
      partial: false,
    });
    browse([access("deepseek-harness")]);
    const card = await screen.findByRole("button", { name: /Saved turn/ });
    expect(card).toHaveTextContent("Fixture · Example Provider");
    expect(card.textContent?.match(/Example Provider/g)).toHaveLength(1);
  },
);

it("keeps empty native transcripts distinct from gateway metadata and never guesses a new original scope", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [],
    originalScope: null,
  });
  transcript("pi");
  expect(
    await screen.findByText("sessionHistory.noReadableMessages"),
  ).toBeVisible();
  fireEvent.click(btn("sessionHistory.continue"));
  expect(btn("sessionHistory.methods.originalCli")).toBeDisabled();
  expect(btn("sessionHistory.copyCommand")).toBeDisabled();
  expect(nativeHistoryApi.resumeCommand).not.toHaveBeenCalled();
});
it.each(inventory)(
  "shows the confirmed unreadable-body reason for %s",
  async (agent) => {
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [],
      bodyUnavailable: "sessionHistory.bodySourceMissing",
    });
    transcript(agent);
    expect(
      await screen.findByText("sessionHistory.bodySourceMissing"),
    ).toBeVisible();
  },
);
it.each(inventory)(
  "groups readable partial %s history without an empty-body warning",
  async (agent) => {
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      complete: false,
      bodyUnavailable: "sessionHistory.bodyNativeDisconnected",
    });
    transcript(agent);
    await screen.findByText("Fixture question");
    const status = screen.getByRole("status");
    expect(
      within(status).getByText("sessionHistory.availableTranscriptTitle"),
    ).toBeVisible();
    expect(
      within(status).getByText("sessionHistory.bodyNativeDisconnected"),
    ).toBeVisible();
    expect(
      screen.queryByText("sessionHistory.emptyTranscriptTitle"),
    ).toBeNull();
    expect(screen.queryByText("sessionHistory.partialTranscript")).toBeNull();
  },
);
it.each(inventory)(
  "presents %s read errors with a grouped retry action",
  async (agent) => {
    vi.mocked(nativeHistoryApi.read).mockRejectedValue(
      "sessionHistory.readFailed",
    );
    transcript(agent);
    const status = await screen.findByRole("alert");
    expect(
      within(status).getByText("sessionHistory.historyReadFailedTitle"),
    ).toBeVisible();
    expect(
      within(status).getByRole("button", { name: "common.retry" }),
    ).toBeEnabled();
  },
);
it("does not render untrusted native diagnostic text", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [],
    bodyUnavailable: "private diagnostic fixture",
  });
  transcript("zcode");
  expect(
    await screen.findByText("sessionHistory.noReadableMessages"),
  ).toBeVisible();
  expect(screen.queryByText("private diagnostic fixture")).toBeNull();
});
it("keeps recovered content visible alongside the native connection reason", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    complete: false,
    bodyUnavailable: "sessionHistory.bodyNativeDisconnected",
  });
  transcript("trae");
  expect(await screen.findByText("Fixture question")).toBeVisible();
  expect(
    screen.getByText("sessionHistory.bodyNativeDisconnected"),
  ).toBeVisible();
});
it("merges pages and namespaces selection without gating on native deletion", async () => {
  vi.mocked(nativeHistoryApi.list).mockImplementation(
    async (agent, offset) => ({
      rows: [
        {
          ...row(agent, agent + " " + offset),
          reference: { agent, key: offset ? "page-two" : "same-local-key" },
          matchKey: offset ? null : "same-match",
          trashable: agent === "pi" && !offset,
        },
      ],
      next: offset ? null : agent === "pi" ? 7 : 13,
      partial: false,
    }),
  );
  vi.mocked(nativeHistoryApi.observations).mockResolvedValue([
    { agent: "pi", key: "same-match", model: "Pi model", updated: 1000 },
    {
      agent: "claude-desktop",
      key: "same-match",
      model: "Desktop model",
      updated: 1001,
    },
    { agent: "qwen", key: "same-match", model: "Qwen model", updated: 1002 },
  ]);
  vi.spyOn(historyTrashApi, "short").mockResolvedValue([row("pi").reference]);
  browse([access("pi"), access("gemini"), access("codex", false)]);
  await screen.findByRole("button", { name: /gemini 0/ });
  expect(screen.getByRole("button", { name: /pi 0/ })).toHaveTextContent(
    "Pi model",
  );
  expect(
    screen.getByRole("button", { name: /gemini 0/ }),
  ).not.toHaveTextContent("Pi model");
  fireEvent.click(btn("sessionHistory.more"));
  await screen.findByRole("button", { name: /gemini 13/ });
  expect(screen.getByRole("button", { name: /pi 7/ })).toBeVisible();
  expect(nativeHistoryApi.list).not.toHaveBeenCalledWith("codex", 0);
  fireEvent.click(btn("sessionHistory.cleanup.start"));
  const native = screen.getByRole("checkbox", { name: "pi 0" });
  const gateway = screen.getAllByRole("checkbox", {
    name: "sessionHistory.cleanup.gatewayRecord",
  });
  expect(gateway).toHaveLength(2);
  fireEvent.click(native);
  fireEvent.click(gateway[0]);
  fireEvent.click(btn("sessionHistory.cleanup.clearSelection"));
  expect(native).not.toBeChecked();
  expect(gateway[0]).not.toBeChecked();
  fireEvent.click(btn("sessionHistory.cleanup.short"));
  await waitFor(() =>
    expect(historyTrashApi.short).toHaveBeenCalledWith("pi", [
      row("pi").reference,
      { agent: "pi", key: "page-two" },
    ]),
  );
  await waitFor(() => expect(native).toBeChecked());
  for (const checkbox of gateway) expect(checkbox).not.toBeChecked();
  expect(screen.getByRole("status")).toHaveTextContent(
    "sessionHistory.cleanup.skippedUnverified",
  );
  fireEvent.click(btn("sessionHistory.cleanup.exit"));
  selectAgent("Claude Desktop");
  const pane = within(
    screen.getByRole("region", { name: "sessionHistory.details" }),
  );
  expect(pane.getByRole("heading", { name: "Desktop model" })).toBeVisible();
  expect(pane.getByText("sessionHistory.metadataOnly")).toBeVisible();
  expect(pane.queryByRole("button")).toBeNull();
  selectAgent("Qwen Code");
  expect(pane.getByRole("heading", { name: "Qwen model" })).toBeVisible();
});
it("offers the full Agent inventory in one collapsed filter and can clear a selection", async () => {
  browse(inventory.map((agent) => access(agent, false)));
  const projects = screen.getByRole("region", {
    name: "sessionHistory.projects",
  });
  const filter = within(projects).getByRole("combobox", {
    name: "sessionHistory.filterAgents",
  });
  expect(filter).toHaveTextContent("sessionHistory.allAgents");
  expect(screen.queryByRole("listbox")).toBeNull();
  await waitFor(() => expect(filter).toBeEnabled());
  fireEvent.keyDown(filter, { key: "ArrowDown" });
  await screen.findByRole("option", { name: "Pi" });
  const options = within(screen.getByRole("listbox")).getAllByRole("option");
  expect(options).toHaveLength(inventory.length + 1);
  const names = [
    "sessionHistory.allAgents",
    ...inventory
      .map(inventoryLabel)
      .sort((a, b) =>
        a.localeCompare(b, "zh", { sensitivity: "base", numeric: true }),
      ),
  ];
  for (const [index, option] of options.entries()) {
    expect(option).toHaveAccessibleName(names[index]);
    expect(
      option.querySelector(
        ".history-agent-label svg, .history-agent-label img",
      ),
    ).toBeTruthy();
  }
  const omp = screen.getByRole("option", { name: "oh-my-pi" });
  const icon = omp.querySelector("img")?.getAttribute("src");
  expect(icon).toBeTruthy();
  fireEvent.click(omp);
  expect(filter).toHaveTextContent("oh-my-pi");
  expect(filter.querySelector("img")).toHaveAttribute("src", icon);
  selectAgent("sessionHistory.allAgents");
  expect(filter).toHaveTextContent("sessionHistory.allAgents");
});
it("uses the filter logo on native and gateway-only cards for each history agent", async () => {
  vi.mocked(nativeHistoryApi.list).mockImplementation(async (agent) => ({
    rows: [row(agent, `Native fixture ${agent}`)],
    next: null,
    partial: false,
  }));
  vi.mocked(nativeHistoryApi.observations).mockResolvedValue(
    inventory.map((agent) => ({
      agent,
      key: "gateway",
      model: `Gateway fixture ${agent}`,
      updated: 1700000000000,
    })),
  );
  browse(inventory.map((agent) => access(agent)));
  await screen.findByText("Native fixture omp");
  const cards = inventory.map((agent) => {
    const native = within(
      screen.getByRole("region", { name: "workspaceNav.sessions" }),
    )
      .getByText(`Native fixture ${agent}`)
      .closest("button")!;
    const gateway = screen
      .getByText(`${inventoryLabel(agent)} · Gateway fixture ${agent}`)
      .closest("button")!;
    expect(native).toHaveAccessibleName(/sessionHistory.local/);
    return { agent, native, gateway };
  });
  fireEvent.click(screen.getByRole("combobox"));
  for (const { agent, native, gateway } of cards) {
    const option = screen.getByRole("option", { name: inventoryLabel(agent) });
    const logo = option.querySelector(
      ".history-agent-label img, .history-agent-label svg",
    );
    expect(logo).toBeTruthy();
    for (const card of [native, gateway]) {
      const displayed = card.querySelector(
        ".history-card-top img, .history-card-top svg",
      );
      expect(displayed?.isEqualNode(logo)).toBe(true);
      expect(displayed?.closest('[aria-hidden="true"]')).toBeTruthy();
    }
  }
});
it("uses only installation status even when history or native folders disagree", async () => {
  vi.mocked(proxyApi.getHistoryAgentInstallations).mockResolvedValue({
    pi: true,
    omp: false,
    doubaowork: true,
  });
  vi.mocked(nativeHistoryApi.observations).mockResolvedValue([
    { agent: "omp", key: "old", model: "Historical", updated: 1 },
  ]);
  vi.spyOn(historyAccessApi, "list").mockResolvedValue([
    { ...access("pi", false), home: null, scope: null },
    access("omp"),
    access("doubaowork"),
  ]);
  mount(<HistoryAccessPage />);
  await waitFor(() => expect(screen.getByRole("combobox")).toBeEnabled());
  fireEvent.click(screen.getByRole("combobox"));
  await screen.findByRole("option", { name: "Pi" });
  const options = within(screen.getByRole("listbox")).getAllByRole("option");
  expect(options).toHaveLength(3);
  for (const name of ["sessionHistory.allAgents", "Pi", "豆包工作"]) {
    expect(screen.getByRole("option", { name })).toBeVisible();
  }
  fireEvent.click(options[0]);
  fireEvent.click(btn("sessionHistory.permissions"));
  const dialog = within(await screen.findByRole("dialog"));
  await dialog.findByRole("group", { name: "Pi" });
  expect(dialog.queryByRole("group", { name: "oh-my-pi" })).toBeNull();
  expect(dialog.getAllByRole("group")).toHaveLength(2);
});
it("lists the returned read permissions under each distinct inventory name", async () => {
  vi.spyOn(historyAccessApi, "list").mockResolvedValue(
    inventory.map((agent) => access(agent, false)),
  );
  mount(<HistoryAccessPage />);
  fireEvent.click(btn("sessionHistory.permissions"));
  const menu = within(await screen.findByRole("dialog"));
  expect(screen.queryByRole("group", { name: "GLM" })).toBeNull();
  await menu.findByRole("group", { name: "Pi" });
  const labels = menu
    .getAllByRole("group")
    .map((el) => el.getAttribute("aria-label")!);
  expect(labels).toEqual(
    [...labels].sort((a, b) =>
      a.localeCompare(b, "zh", { sensitivity: "base", numeric: true }),
    ),
  );
  for (const id of inventory) {
    expect(
      await menu.findByRole("group", { name: inventoryLabel(id) }),
    ).toBeVisible();
  }
});

it("refreshes changed cursors without displaying detached pages, and counts only the filtered source", async () => {
  const first = { pi: 5, omp: 8 };
  vi.mocked(nativeHistoryApi.list).mockImplementation(
    async (agent, offset) => ({
      rows: [
        {
          ...row(agent, agent + " page " + offset),
          reference: { agent, key: String(offset) },
        },
      ],
      partial: false,
      next: offset ? null : first[agent as keyof typeof first],
    }),
  );
  browse([access("pi"), access("omp")]);
  await screen.findByRole("button", { name: /pi page 0/ });
  selectAgent("Pi");
  fireEvent.click(btn("sessionHistory.more"));
  await screen.findByRole("button", { name: /pi page 5/ });
  expect(nativeHistoryApi.list).not.toHaveBeenCalledWith("omp", 8);
  expect(
    screen.queryByRole("button", { name: "sessionHistory.more" }),
  ).toBeNull();
  first.pi = 3;
  fireEvent.click(btn("sessionHistory.refresh"));
  await waitFor(() =>
    expect(screen.queryByRole("button", { name: /pi page 5/ })).toBeNull(),
  );
  fireEvent.click(btn("sessionHistory.more"));
  expect(
    await screen.findByRole("button", { name: /pi page 3/ }),
  ).toBeVisible();
  expect(screen.queryByRole("button", { name: /pi page 5/ })).toBeNull();
});

it("exits cleanup when changing Agent and ignores the previous Agent's pending scan", async () => {
  vi.mocked(nativeHistoryApi.list).mockImplementation(async (agent) => ({
    rows: [{ ...row(agent), trashable: agent === "kimi" }],
    next: null,
    partial: false,
  }));
  let finishScan!: (refs: HistoryRow["reference"][]) => void;
  vi.spyOn(historyTrashApi, "short").mockImplementation(
    () =>
      new Promise((resolve) => {
        finishScan = resolve;
      }),
  );
  browse([access("kimi"), access("doubaowork")]);
  await waitFor(() => expect(screen.getByRole("combobox")).toBeEnabled());
  selectAgent(inventoryLabel("kimi"));
  fireEvent.click(btn("sessionHistory.cleanup.start"));
  fireEvent.click(screen.getByRole("checkbox", { name: "kimi" }));
  fireEvent.click(btn("sessionHistory.cleanup.short"));
  selectAgent(inventoryLabel("doubaowork"));
  expect(
    screen.queryByRole("button", { name: "sessionHistory.cleanup.exit" }),
  ).toBeNull();
  expect(
    screen.getByRole("button", { name: "sessionHistory.cleanup.start" }),
  ).toBeVisible();
  expect(screen.queryByRole("checkbox")).toBeNull();
  expect(screen.queryByText("sessionHistory.readOnly")).toBeNull();
  selectAgent(inventoryLabel("kimi"));
  expect(screen.queryByRole("checkbox")).toBeNull();
  fireEvent.click(btn("sessionHistory.cleanup.start"));
  await act(async () => finishScan([row("kimi").reference]));
  expect(screen.getByRole("checkbox", { name: "kimi" })).not.toBeChecked();
  expect(btn("sessionHistory.cleanup.moveCount")).toBeDisabled();
});

it("switches away from a project the selected Agent does not have", async () => {
  vi.mocked(nativeHistoryApi.list).mockImplementation(async (agent) => ({
    rows: [{ ...row(agent), project: `/fixture/${agent}-project` }],
    next: null,
    partial: false,
  }));
  browse([access("pi"), access("codex")]);
  fireEvent.click(await screen.findByRole("button", { name: /pi-project/ }));
  selectAgent("Codex");
  expect(await screen.findByRole("heading", { name: "codex" })).toBeVisible();
});
it("keeps a failed reader separate from working readers and an unavailable native home", async () => {
  vi.mocked(nativeHistoryApi.list).mockImplementation(async (agent) => {
    if (agent === "pi") throw "sessionHistory.denied";
    return {
      rows: [row(agent, "Readable OpenCode")],
      partial: false,
      next: null,
    };
  });
  browse([
    access("pi"),
    access("opencode"),
    { ...access("grok", false), scope: null, home: null },
  ]);
  await screen.findByRole("heading", { name: "Readable OpenCode" });
  expect(screen.getByRole("alert")).toHaveTextContent("sessionHistory.denied");
  selectAgent("Grok Build");
  const pane = within(
    screen.getByRole("region", { name: "sessionHistory.details" }),
  );
  expect(
    pane.getByRole("heading", { name: "sessionHistory.unavailable" }),
  ).toBeVisible();
  expect(
    pane.queryByRole("button", { name: "sessionHistory.continue" }),
  ).toBeNull();
});

it("keeps two gateway-only records for the same model individually selectable and view-only", async () => {
  const timestamp = 1_700_000_000_000;
  vi.mocked(nativeHistoryApi.observations).mockResolvedValue(
    ["one", "two"].map((key, i) => ({
      agent: "grok",
      key,
      model: "same model",
      metrics: i === 0 ? { redactions: 2, cacheHitRate: 0.25 } : undefined,
      updated: timestamp + i * 60000,
    })),
  );
  browse([]);
  const cards = await screen.findAllByRole("button", { name: /same model/ });
  expect(cards).toHaveLength(2);
  const pane = within(
    screen.getByRole("region", { name: "sessionHistory.details" }),
  );
  for (const [i, card] of cards.entries()) {
    fireEvent.click(card);
    expect(card).toHaveAttribute("aria-pressed", "true");
    expect(card.querySelector("time")?.dateTime).toBe(
      new Date(timestamp + i * 60000).toISOString(),
    );
    expect(pane.getByText("sessionHistory.metadataOnly")).toBeVisible();
    expect(pane.queryByText(/sessionHistory.redactionCount/) !== null).toBe(
      i === 0,
    );
    expect(pane.queryByText(/sessionHistory.cacheHit/) !== null).toBe(i === 0);
    expect(pane.queryByRole("button")).toBeNull();
  }
  expect(nativeHistoryApi.read).not.toHaveBeenCalled();
});

it("offers local recycling without native deletion and hides opaque native IDs as titles", async () => {
  const id = "facade00000000000000000000000000";
  vi.mocked(nativeHistoryApi.list).mockResolvedValue({
    rows: [{ ...row("gemini", id), nativeId: id }],
    partial: false,
    next: null,
  });
  browse([access("gemini")]);
  await screen.findByRole("heading", { name: "sessionHistory.untitled" });
  expect(screen.queryByText(id)).toBeNull();
  expect(
    screen.getByRole("button", { name: "sessionHistory.cleanup.start" }),
  ).toBeVisible();
  fireEvent.keyDown(
    await screen.findByRole("button", { name: "sessionHistory.cleanup.more" }),
    { key: "Enter" },
  );
  expect(
    await screen.findByRole("menuitem", { name: "sessionHistory.refresh" }),
  ).toBeVisible();
  expect(
    screen.getByRole("menuitem", { name: "sessionHistory.cleanup.moveOne" }),
  ).not.toHaveAttribute("data-disabled");
});

it("counts native and unmatched gateway sessions once and marks incomplete counts until the last page", async () => {
  let finishPage!: () => void;
  const nextPage = new Promise<void>((resolve) => {
    finishPage = resolve;
  });
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  vi.mocked(nativeHistoryApi.list).mockImplementation(async (agent, offset) => {
    if (offset) await nextPage;
    return {
      rows: [
        {
          ...row(agent),
          reference: { agent, key: String(offset) },
          matchKey: offset ? null : "match",
        },
      ],
      next: agent === "pi" && !offset ? 4 : null,
      partial: false,
    };
  });
  vi.mocked(nativeHistoryApi.observations).mockResolvedValue([
    { agent: "pi", key: "match", model: "matched", updated: 100 },
    { agent: "omp", key: "one", model: "gateway", updated: 200 },
  ]);
  mount(
    <I18nextProvider i18n={i18n}>
      <NativeHistoryBrowser stores={[access("pi"), access("gemini")]} />
    </I18nextProvider>,
  );
  expect(
    await screen.findByText("By project · 1+ projects, 3+ conversations"),
  ).toBeVisible();
  selectAgent("Pi");
  expect(
    screen.getByRole("heading", { name: "All projects · 1+ chats" }),
  ).toBeVisible();
  const footer = btn("Load more");
  fireEvent.click(footer);
  expect(footer).toBeInTheDocument();
  expect(footer).toBeDisabled();
  expect(footer).toHaveTextContent(i18n.t("common.loading"));
  expect(footer).toHaveAttribute("aria-busy", "true");
  finishPage();
  expect(
    await screen.findByText("By project · 1 projects, 4 conversations"),
  ).toBeVisible();
  expect(footer).not.toBeInTheDocument();
  expect(
    screen.getByRole("heading", { name: "All projects · 2 chats" }),
  ).toBeVisible();
});

it("drops the previous transcript when the authorized home changes for the same local key", async () => {
  const store = access("opencode");
  const ref = row("opencode");
  const client = new QueryClient();
  const page = (s: HistoryAccess) => (
    <QueryClientProvider client={client}>
      <HistoryTranscript
        row={ref}
        stores={[s]}
        trashBusy={false}
        onTrash={vi.fn()}
        onRefresh={vi.fn()}
      />
    </QueryClientProvider>
  );
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [{ role: "user", text: "First home body", images: 0 }],
  });
  const view = render(page(store));
  await screen.findByText("First home body");
  let done!: (v: HistoryDetail) => void;
  vi.mocked(nativeHistoryApi.read).mockReturnValueOnce(
    new Promise((resolve) => {
      done = resolve;
    }),
  );
  view.rerender(page({ ...store, scope: "second-scope", home: "/second" }));
  expect(screen.queryByText("First home body")).toBeNull();
  await waitFor(() => expect(nativeHistoryApi.read).toHaveBeenCalledTimes(2));
  done({
    ...detail,
    messages: [{ role: "user", text: "Second home body", images: 0 }],
  });
  expect(await screen.findByText("Second home body")).toBeVisible();
  view.rerender(page({ ...store, scope: null, granted: false }));
  expect(screen.queryByText("Second home body")).toBeNull();
  expect(
    screen.queryByRole("button", { name: "sessionHistory.continue" }),
  ).toBeNull();
});

it.each(launchers)(
  "keeps the redacted export available independently of %s continuation readiness",
  async (agent) => {
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      originalScope: null,
      commandPreview: null,
      targets: [],
      desktopAvailable: false,
      terminals: [],
      project: null,
      messages: [{ role: "user", text: "Fixture conversation", images: 0 }],
    });
    transcript(agent);
    fireEvent.click(
      await screen.findByRole("button", {
        name: "sessionHistory.exportMenu.title",
      }),
    );
    expect(
      await screen.findByRole("radio", {
        name: "sessionHistory.exportMenu.qa",
      }),
    ).toBeChecked();
    expect(nativeHistoryApi.act).not.toHaveBeenCalled();
    expect(nativeHistoryApi.resumeCommand).not.toHaveBeenCalled();
  },
);

it.each(inventory)(
  "shows session-specific cache savings and redactions for %s",
  async (agent) => {
    const i18n = createInstance();
    await i18n.init({ lng: "en", resources: { en: { translation: en } } });
    mount(
      <I18nextProvider i18n={i18n}>
        <HistoryTranscript
          row={{
            ...row(agent),
            model: "fixture-model",
            provider: "Example Provider",
            metrics: {
              cacheHitRate: 0.625,
              cacheSavedUsd: "0.12",
              redactions: 2,
            },
          }}
          stores={[access(agent)]}
          route={{ model: "short-name" }}
          trashBusy={false}
          onTrash={vi.fn()}
          onRefresh={vi.fn()}
        />
      </I18nextProvider>,
    );
    const summary = (await screen.findByText(/fixture-model/)).closest(
      ".history-source",
    )!;
    expect(summary).toHaveTextContent("fixture-model · Example Provider");
    expect(summary.textContent?.match(/Example Provider/g)).toHaveLength(1);
    expect(summary).toHaveTextContent("62.5% cache hit");
    expect(summary).toHaveTextContent("≈$0.12 saved");
    expect(summary).toHaveTextContent("2 redactions");
  },
);

it.each(inventory)(
  "shows %s native redaction count on its conversation card",
  async (agent) => {
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [
        {
          ...row(agent, "Native redacted fixture"),
          metrics: { redactions: 1 },
        },
      ],
      next: null,
      partial: false,
    });
    browse([access(agent)]);
    const card = await screen.findByRole("button", {
      name: /Native redacted fixture/,
    });
    expect(
      within(card).getByText(/sessionHistory.redactionCount/),
    ).toBeVisible();
    expect(card.querySelector(".history-redactions")).toBeInTheDocument();
  },
);

it("identifies the gateway in the detail when the upstream supplier was not recorded", async () => {
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  mount(
    <I18nextProvider i18n={i18n}>
      <HistoryTranscript
        row={{
          ...row("deepseek-harness"),
          model: "Served",
          modelGateway: "Magpie",
        }}
        stores={[access("deepseek-harness")]}
        trashBusy={false}
        onTrash={vi.fn()}
        onRefresh={vi.fn()}
      />
    </I18nextProvider>,
  );
  expect(
    await screen.findByText(/Provider not recorded \(via Magpie\)/),
  ).toHaveTextContent("Served");
});

it("finds an unopened conversation from a later page by body text and clears the filter", async () => {
  const first = row("codex", "Recent fixture");
  const older = {
    ...row("codex", "Older fixture"),
    reference: { agent: "codex" as const, key: "older" },
  };
  vi.mocked(nativeHistoryApi.list).mockImplementation(
    async (_agent, offset, search) => {
      if (!search) return { rows: [first], next: 60, partial: false };
      return offset === 0
        ? { rows: [], next: 60, partial: false }
        : { rows: [older], next: null, partial: false };
    },
  );
  browse([access("codex"), access("claude", false)]);
  await screen.findByRole("button", { name: /Recent fixture/ });
  const input = screen.getByRole("textbox", { name: "sessionHistory.search" });
  fireEvent.change(input, { target: { value: "部署失败" } });
  expect(
    await screen.findByRole("button", { name: /Older fixture/ }),
  ).toBeVisible();
  expect(screen.getByText("部署失败", { selector: "mark" })).toBeVisible();
  expect(screen.queryByRole("button", { name: /Recent fixture/ })).toBeNull();
  expect(nativeHistoryApi.list).not.toHaveBeenCalledWith(
    "claude",
    expect.anything(),
    expect.anything(),
  );
  fireEvent.change(input, { target: { value: "" } });
  expect(
    await screen.findByRole("button", { name: /Recent fixture/ }),
  ).toBeVisible();
  expect(screen.queryByRole("button", { name: /Older fixture/ })).toBeNull();
});

it("keeps body results within the selected project, Agent and current keyword", async () => {
  let releaseOld!: () => void;
  const delayed = new Promise<void>((resolve) => {
    releaseOld = resolve;
  });
  const list = vi.mocked(nativeHistoryApi.list);
  list.mockImplementation(async (agent, _offset, search) => {
    if (search?.text === "old phrase") await delayed;
    const title = search
      ? search.text === "old phrase"
        ? "Outdated result"
        : "Current result"
      : "Browse fixture";
    return { rows: [row(agent, title)], next: null, partial: false };
  });
  browse([access("codex"), access("claude")]);
  fireEvent.click(await screen.findByTitle("/fixture"));
  selectAgent("Codex");
  const input = screen.getByRole("textbox", { name: "sessionHistory.search" });
  fireEvent.change(input, { target: { value: "Old phrase" } });
  await waitFor(() =>
    expect(list).toHaveBeenCalledWith("codex", 0, {
      text: "old phrase",
      project: "/fixture",
    }),
  );
  fireEvent.change(input, { target: { value: "New phrase" } });
  await screen.findByRole("button", { name: /Current result/ });
  await act(async () => releaseOld());
  expect(screen.queryByRole("button", { name: /Outdated result/ })).toBeNull();
  expect(screen.getByRole("button", { name: /Current result/ })).toBeVisible();
  expect(list).not.toHaveBeenCalledWith("claude", 0, expect.anything());
});

it("renders Doubao Work answer formatting and highlights literal search text without loading remote media", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [
      {
        role: "assistant",
        text: "## Result\n\n- **a+b**\n- `code`\n\n![private](https://example.invalid/image.png)",
        images: 0,
      },
    ],
  });
  mount(
    <HistoryTranscript
      row={row("doubaowork")}
      stores={[access("doubaowork")]}
      term="A+B"
      trashBusy={false}
      onTrash={vi.fn()}
      onRefresh={vi.fn()}
    />,
  );
  expect(
    await screen.findByRole("heading", { name: "Result", level: 2 }),
  ).toBeVisible();
  expect(screen.getByText("a+b", { selector: "li strong mark" })).toBeVisible();
  expect(screen.getByText("code", { selector: "li code" })).toBeVisible();
  expect(screen.queryByRole("img", { name: "private" })).toBeNull();
});

it("shows one hundred rounds initially and loads the next hundred on demand", async () => {
  vi.mocked(nativeHistoryApi.read).mockImplementation(async (_, offset) => ({
    ...detail,
    next: offset ? null : 200,
    messages: Array.from({ length: 100 }, (_, i) => [
      {
        role: "user" as const,
        text: `Question ${i + (offset ? 100 : 0)}`,
        images: 0,
      },
      {
        role: "assistant" as const,
        text: `Answer ${i + (offset ? 100 : 0)}`,
        images: 0,
      },
    ]).flat(),
  }));
  transcript("claude");
  expect(await screen.findByText("Question 99")).toBeVisible();
  expect(screen.getByText("Question 0")).toBeVisible();
  expect(screen.queryByText("Question 100")).toBeNull();
  fireEvent.click(btn("sessionHistory.more"));
  expect(await screen.findByText("Question 199")).toBeVisible();
  expect(screen.getByText("Question 0")).toBeVisible();
  expect(nativeHistoryApi.read).toHaveBeenLastCalledWith(
    row("claude").reference,
    200,
  );
});

it("expands the loaded Claude transcript on the first load-more click", async () => {
  vi.mocked(nativeHistoryApi.read).mockImplementation(async (_, offset) => ({
    ...detail,
    next: offset ? null : 100,
    messages: (offset ? ["Second", "Third"] : ["First"]).map((text) => ({
      role: "user" as const,
      text,
      images: 0,
    })),
  }));
  transcript("claude");
  fireEvent.click(
    await screen.findByRole("button", { name: "sessionHistory.more" }),
  );
  expect(await screen.findByText("Third")).toBeVisible();
  expect(screen.getByText("Second")).toBeVisible();
  expect(screen.getByText("First")).toBeVisible();
});

it("omits continue for an empty Claude file", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [],
  });
  transcript("claude");
  await screen.findByText("sessionHistory.noReadableMessages");
  expect(
    screen.queryByRole("button", { name: "sessionHistory.continue" }),
  ).toBeNull();
});

it("opens a matched Claude Desktop widget tool even when it has only a status", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [
      {
        role: "assistant",
        text: "Done",
        images: 0,
        steps: [
          {
            kind: "toolResult",
            name: "mcp__visualize__show_widget",
            failed: false,
          },
        ],
      },
    ],
  });
  mount(
    <HistoryTranscript
      row={row("claude-desktop")}
      stores={[access("claude-desktop")]}
      term="show_widget"
      onRefresh={vi.fn()}
      trashBusy={false}
      onTrash={vi.fn()}
    />,
  );
  const hit = await screen.findByText("show_widget", { selector: "mark" });
  await waitFor(() => expect(hit.closest("details")?.open).toBe(true));
});

it("opens a matching public step without loading unrelated transcript pages", async () => {
  const read = vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    next: 1,
    messages: [
      ...detail.messages,
      {
        role: "assistant",
        images: 0,
        text: "Answer",
        steps: [{ kind: "progress", text: "Checking files" }],
      },
    ],
  });
  mount(
    <HistoryTranscript
      row={row("zcode")}
      stores={[access("zcode")]}
      term="Checking"
      onRefresh={vi.fn()}
      trashBusy={false}
      onTrash={vi.fn()}
    />,
  );
  const hit = await screen.findByText("Checking", { selector: "mark" });
  await waitFor(() => expect(hit.closest("details")?.open).toBe(true));
  expect(read).toHaveBeenCalledTimes(1);
});

it("opens the matching turn even when the search hit is on another transcript page", async () => {
  const original = HTMLElement.prototype.scrollIntoView;
  const scroll = vi.fn();
  HTMLElement.prototype.scrollIntoView = scroll;
  onTestFinished(() => {
    HTMLElement.prototype.scrollIntoView = original;
  });
  vi.mocked(nativeHistoryApi.read).mockImplementation(async (_, offset) => ({
    ...detail,
    next: offset ? null : 1,
    messages: [
      {
        role: "user",
        text: offset ? "Earlier needle" : "Recent question",
        images: 0,
      },
    ],
  }));
  mount(
    <HistoryTranscript
      row={row("claude")}
      stores={[access("claude")]}
      term="needle"
      onRefresh={vi.fn()}
      trashBusy={false}
      onTrash={vi.fn()}
    />,
  );
  const match = await screen.findByText("needle", { selector: "mark" });
  expect(match).toBeVisible();
  await waitFor(() => expect(scroll.mock.contexts).toContain(match));
});

it.each(inventory)(
  "selects verified short %s sessions and reports incomplete records in mixed results",
  async (agent) => {
    const shortRow = {
      ...row(agent),
      title: "Verified short",
      trashable: true,
    };
    const unknown = {
      ...row(agent),
      title: "Unknown length",
      nativeId: "other",
      reference: { agent, key: "synthetic-other" },
      trashable: true,
    };
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [shortRow, unknown],
      next: null,
      partial: false,
    });
    vi.spyOn(historyTrashApi, "short").mockResolvedValue({
      matches: [shortRow.reference],
      skippedUnverified: 1,
    });
    browse([access(agent)]);
    await screen.findByRole("heading", { name: "Verified short" });
    fireEvent.click(btn("sessionHistory.cleanup.start"));
    fireEvent.click(btn("sessionHistory.cleanup.short"));
    await waitFor(() =>
      expect(
        screen.getByRole("checkbox", { name: "Verified short" }),
      ).toBeChecked(),
    );
    expect(
      screen.getByRole("checkbox", { name: "Unknown length" }),
    ).not.toBeChecked();
    expect(screen.getByRole("status")).toHaveTextContent(
      "sessionHistory.cleanup.shortResult",
    );
    expect(screen.getByRole("status")).toHaveTextContent(
      "sessionHistory.cleanup.skippedUnverified",
    );
  },
);

it.each(inventory)(
  "reports skipped short-scan records for %s without selecting them",
  async (agent) => {
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [{ ...row(agent), trashable: true }],
      next: null,
      partial: false,
    });
    vi.spyOn(historyTrashApi, "short").mockResolvedValue({
      matches: [],
      skippedUnverified: 1,
    });
    browse([access(agent)]);
    await screen.findByRole("heading", { name: agent });
    fireEvent.click(btn("sessionHistory.cleanup.start"));
    fireEvent.click(btn("sessionHistory.cleanup.short"));
    await waitFor(() =>
      expect(screen.getByRole("status")).toHaveTextContent(
        "sessionHistory.cleanup.skippedUnverified",
      ),
    );
    expect(screen.getByRole("status")).toHaveTextContent(
      "sessionHistory.cleanup.noShortMatches",
    );
    expect(screen.getByRole("checkbox", { name: agent })).not.toBeChecked();
  },
);

it.each(inventory)(
  "refreshes the native redaction badge after delayed attribution for %s",
  async (agent) => {
    let redactions = 0;
    vi.mocked(nativeHistoryApi.list).mockImplementation(async () => ({
      rows: [{ ...row(agent), metrics: { redactions } }],
      next: null,
      partial: false,
    }));
    browse([access(agent)]);
    await screen.findByRole("heading", { name: agent });
    expect(screen.queryByText("sessionHistory.redactionCount")).toBeNull();
    redactions = 2;
    await act(async () => emitTauriEvent("security-audit-recorded", undefined));
    expect(
      await screen.findByText("sessionHistory.redactionCount"),
    ).toBeVisible();
  },
);

it.each(inventory)(
  "keeps %s user and assistant hyperlinks inline through the native transcript entry point",
  async (agent) => {
    const open = vi.spyOn(settingsApi, "openExternal").mockResolvedValue();
    const text =
      "Before [linked words](https://example.invalid/guide?q=1#part) after.";
    const messages = [
      { role: "user", text, images: 0 },
      { role: "assistant", text, images: 0 },
      { role: "user", text: "https://www.baidu.com", images: 0 },
      { role: "assistant", text: "`https://www.baidu.com`", images: 0 },
      {
        role: "assistant",
        text: "[unsupported](javascript:alert%281%29) [incomplete](https://)",
        images: 0,
      },
      {
        role: "assistant",
        text: "[Historical tool result: fixture]\n[literal](https://example.invalid/tool)",
        images: 0,
      },
    ];
    const native = { ...detail, messages };
    vi.mocked(nativeHistoryApi.read).mockResolvedValue(native);
    mount(
      <HistoryTranscript
        row={row(agent)}
        stores={[access(agent)]}
        term="linked"
        trashBusy={false}
        onTrash={vi.fn()}
        onRefresh={vi.fn()}
      />,
    );
    const links = await screen.findAllByRole("link", { name: "linked words" });
    expect(links).toHaveLength(2);
    for (const link of links) {
      expect(link.parentElement?.tagName).toBe("P");
      expect(link.parentElement?.textContent).toBe(
        "Before linked words after.",
      );
      expect(link).toHaveAttribute(
        "href",
        "https://example.invalid/guide?q=1#part",
      );
      expect(link.querySelector("mark")).toHaveTextContent("linked");
    }
    expect(
      screen.getAllByRole("link", { name: "https://www.baidu.com" }),
    ).toHaveLength(2);
    expect(document.querySelector("code a")).toHaveAttribute(
      "href",
      "https://www.baidu.com",
    );
    expect(screen.queryByRole("link", { name: "unsupported" })).toBeNull();
    expect(screen.queryByRole("link", { name: "incomplete" })).toBeNull();
    expect(open).not.toHaveBeenCalled();
    fireEvent.click(links[0]);
    fireEvent.click(
      screen.getAllByRole("link", { name: "https://www.baidu.com" })[0],
    );
    await waitFor(() => expect(open).toHaveBeenCalledTimes(2));
    expect(open).toHaveBeenNthCalledWith(
      1,
      "https://example.invalid/guide?q=1#part",
    );
    expect(open).toHaveBeenNthCalledWith(2, "https://www.baidu.com");
    expect(nativeHistoryApi.read).toHaveBeenCalledWith(row(agent).reference, 0);
    expect(native.messages).toEqual(messages);
    expect(
      screen.getByText(
        (_, element) =>
          element?.tagName === "PRE" &&
          element.textContent ===
            "[Historical tool result: fixture]\n[literal](https://example.invalid/tool)",
      ),
    ).toBeInTheDocument();
  },
);

it.each(inventory)(
  "does not read or render links when %s history access is disabled",
  (agent) => {
    mount(
      <HistoryTranscript
        row={row(agent)}
        stores={[access(agent, false)]}
        trashBusy={false}
        onTrash={vi.fn()}
        onRefresh={vi.fn()}
      />,
    );
    expect(screen.getByRole("status")).toHaveTextContent(
      "sessionHistory.denied",
    );
    expect(nativeHistoryApi.read).not.toHaveBeenCalled();
    expect(screen.queryByRole("link")).toBeNull();
  },
);

it.each(["hermes", "openclaw"] as const)(
  "retains configured %s in the history filter without granting local reads",
  async (agent) => {
    vi.mocked(proxyApi.getHistoryAgentInstallations).mockResolvedValue({
      [agent]: true,
    });
    vi.spyOn(historyAccessApi, "list").mockResolvedValue([
      access(agent, false),
    ]);
    mount(<HistoryAccessPage />);
    await waitFor(() => expect(screen.getByRole("combobox")).toBeEnabled());
    fireEvent.click(screen.getByRole("combobox"));
    const name = inventoryLabel(agent);
    fireEvent.click(await screen.findByRole("option", { name }));
    expect(nativeHistoryApi.list).not.toHaveBeenCalled();
    fireEvent.click(btn("sessionHistory.permissions"));
    const group = await within(await screen.findByRole("dialog")).findByRole(
      "group",
      { name },
    );
    expect(within(group).getByRole("switch")).not.toBeChecked();
    expect(nativeHistoryApi.read).not.toHaveBeenCalled();
  },
);

it("explains disabled legacy Qoder trash without showing WorkBuddy instructions", async () => {
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  mount(
    <I18nextProvider i18n={i18n}>
      <HistoryTrashView
        entries={[
          {
            kind: "native",
            reference: row("qoder").reference,
            title: "Old Qoder",
            project: null,
            deletedAt: 1,
            cleanupEffect: "unsupported",
          },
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
  const button = screen.getByRole("button", { name: "Delete forever" });
  expect(button).toBeDisabled();
  expect(button).toHaveAttribute("title", en.sessionHistory.qoderLegacyTrash);
});

it.each(inventory)(
  "shows recorded %s tokens only in the selected detail without a price",
  async (agent) => {
    const i18n = createInstance();
    await i18n.init({ lng: "en", resources: { en: { translation: en } } });
    vi.mocked(nativeHistoryApi.list).mockResolvedValue({
      rows: [
        {
          ...row(agent, "Token usage"),
          metrics: {
            inputTokens: 100,
            outputTokens: 25,
            cacheReadTokens: 20,
            cacheCreationTokens: 10,
          },
        },
      ],
      next: null,
      partial: false,
    });
    mount(
      <I18nextProvider i18n={i18n}>
        <NativeHistoryBrowser stores={[access(agent)]} />
      </I18nextProvider>,
    );
    const card = await screen.findByRole("button", { name: /Token usage/ });
    expect(within(card).queryByText("155 tokens")).toBeNull();
    expect(card.querySelector(".history-card-cost")).toBeNull();
    expect(card.querySelector(".history-card-tokens")).toBeNull();
    const pane = within(
      screen.getByRole("region", { name: "Conversation details" }),
    );
    const total = await pane.findByText("Total 155 tokens");
    expect(total).toBeVisible();
    expect(total.closest(".history-source")).toBeInTheDocument();
    expect(pane.queryByText("Uncached input 100")).toBeNull();
    expect(pane.getByRole("button", { name: "Token usage" })).toBeVisible();
    expect(pane.getByText("Cache 30")).toBeVisible();
    expect(pane.getByText("Output 25")).toBeVisible();
  },
);

it.each([
  ["openclaw", 5372, 39, "5.4K recorded tokens (partial)"],
  ["hermes", 11098, 55, "11.2K recorded tokens (partial)"],
] as const)(
  "renders the fresh native %s counters in details",
  async (agent, input, output, total) => {
    const i18n = createInstance();
    await i18n.init({ lng: "en", resources: { en: { translation: en } } });
    mount(
      <I18nextProvider i18n={i18n}>
        <HistoryTranscript
          row={{
            ...row(agent),
            metrics: { inputTokens: input, outputTokens: output },
          }}
          stores={[access(agent)]}
          trashBusy={false}
          onTrash={vi.fn()}
          onRefresh={vi.fn()}
        />
      </I18nextProvider>,
    );
    expect(await screen.findByText(total)).toBeVisible();
  },
);

it("shows gateway-only token consumption in details while keeping its card compact", async () => {
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  vi.mocked(nativeHistoryApi.list).mockResolvedValue({
    rows: [],
    next: null,
    partial: false,
  });
  vi.mocked(nativeHistoryApi.observations).mockResolvedValue([
    {
      agent: "hermes",
      key: "usage-only",
      model: "Gateway fixture",
      updated: 1000,
      metrics: { inputTokens: 40, outputTokens: 2 },
    },
  ]);
  mount(
    <I18nextProvider i18n={i18n}>
      <NativeHistoryBrowser stores={[access("hermes")]} />
    </I18nextProvider>,
  );
  const card = await screen.findByRole("button", { name: /Gateway fixture/ });
  expect(within(card).queryByText("42 recorded tokens (partial)")).toBeNull();
  fireEvent.click(card);
  expect(
    await within(
      screen.getByRole("region", { name: "Conversation details" }),
    ).findByText("42 recorded tokens (partial)"),
  ).toBeVisible();
});

it.each(inventory)(
  "shows available original raster attachments for %s",
  async (agent) => {
    const source =
      "data:image/png;base64,iVBORw0KGgoA" + "A".repeat(6 * 1024 * 1024);
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [
        {
          role: "user",
          text: "Synthetic image question",
          images: 1,
          imageUrls: [source],
        },
      ],
    });
    transcript(agent);
    const image = await screen.findByRole("img");
    expect(image).toHaveAttribute("src", source);
    expect(screen.getByText("Synthetic image question")).toBeInTheDocument();
    expect(
      screen.queryByText("sessionHistory.imagesUnavailable"),
    ).not.toBeInTheDocument();
    expect(document.querySelector(".history-image-preview")).toBeNull();
    fireEvent.click(image.closest("button")!);
    const preview = screen.getByRole("dialog");
    expect(within(preview).getByRole("img")).toHaveAttribute("src", source);
    fireEvent.click(
      within(preview).getByRole("button", {
        name: "sessionHistory.imageZoomIn",
      }),
    );
    expect(within(preview).getByRole("status")).toHaveTextContent("125%");
    fireEvent.click(
      within(preview).getByRole("button", {
        name: "sessionHistory.imageZoomOut",
      }),
    );
    expect(within(preview).getByRole("status")).toHaveTextContent("100%");
    fireEvent.click(
      within(preview).getByRole("button", { name: "common.close" }),
    );
    expect(document.querySelector(".history-image-preview")).toBeNull();
    expect(screen.getByRole("img")).toHaveAttribute("src", source);
  },
);

it.each(inventory)(
  "rejects unsafe attachment preview sources for %s",
  async (agent) => {
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [
        {
          role: "user",
          text: "Synthetic unchanged text",
          images: 5,
          imageUrls: [
            "https://invalid.example/image.png",
            "file:///synthetic.png",
            "data:image/svg+xml;base64,PHN2Zy8+",
            "data:text/html;base64,PGgxLz4=",
            "data:image/png;base64,***",
          ],
        },
      ],
    });
    transcript(agent);
    expect(await screen.findByText("Synthetic unchanged text")).toBeVisible();
    expect(screen.queryByRole("img")).toBeNull();
    expect(document.querySelector(".history-image-preview")).toBeNull();
    expect(screen.getByText("sessionHistory.imagesUnavailable")).toBeVisible();
  },
);

it.each(inventory)(
  "preserves pure and multiple image counts and consent for %s",
  async (agent) => {
    const source = "data:image/png;base64,iVBORw0KGgo=";
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [
        { role: "user", text: "", images: 3, imageUrls: [source, source] },
      ],
    });
    const view = transcript(agent);
    expect(await screen.findAllByRole("img")).toHaveLength(2);
    expect(screen.getByText("sessionHistory.imagesUnavailable")).toBeVisible();
    view.unmount();
    vi.mocked(nativeHistoryApi.read).mockClear();
    transcript(agent, [access(agent, false)]);
    expect(screen.queryByRole("img")).not.toBeInTheDocument();
    expect(nativeHistoryApi.read).not.toHaveBeenCalled();
  },
);

it.each(inventory)(
  "shows one %s SVG preview alongside its working file link",
  async (agent) => {
    const path = "/fixture/bird.svg";
    const svg = "data:image/svg+xml;base64," + btoa("<svg><circle/></svg>");
    vi.spyOn(settingsApi, "localFileExists").mockResolvedValue(true);
    const reveal = vi.spyOn(settingsApi, "revealLocalFile").mockResolvedValue();
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [
        {
          role: "assistant",
          text: `[Download SVG](${path})`,
          images: 1,
          imageUrls: [svg],
        },
      ],
    });
    transcript(agent);
    const link = await screen.findByRole("link", { name: "Download SVG" });
    expect(screen.getByRole("img")).toHaveAttribute("src", svg);
    expect(screen.queryByText("sessionHistory.imagesUnavailable")).toBeNull();
    fireEvent.click(link);
    await waitFor(() => expect(reveal).toHaveBeenCalledWith(path));
  },
);

it.each(inventory)(
  "keeps %s visual results visible between replies with tool details collapsed",
  async (agent) => {
    const png = "data:image/png;base64,iVBORw0KGgo=";
    const svg =
      "data:image/svg+xml;base64," +
      btoa('<svg xmlns="http://www.w3.org/2000/svg"><circle r="5"/></svg>');
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [
        { role: "assistant", text: "Before", images: 0 },
        { role: "assistant", text: "", images: 1, imageUrls: [svg] },
        {
          role: "assistant",
          text: "[Historical tool call: fixture a]\nCall",
          images: 0,
        },
        {
          role: "assistant",
          text: "[Historical tool result: fixture a]\nResult",
          images: 2,
          imageUrls: [png, "https://invalid.example/hidden.png"],
        },
        {
          role: "assistant",
          text: "[Historical tool result: fixture b]\nSecond",
          images: 1,
          imageUrls: [png],
        },
        { role: "assistant", text: "After", images: 0 },
      ],
    });
    transcript(agent);
    await screen.findByText("After");
    const images = screen.getAllByRole("img");
    expect(images.map((image) => image.getAttribute("src"))).toEqual([
      svg,
      png,
      png,
    ]);
    expect(images[0]).toHaveAttribute("loading", "eager");
    expect(images[0].closest(".history-svg-preview")).toBeVisible();
    expect(screen.getByText("sessionHistory.imagesUnavailable")).toBeVisible();
    const steps = document.querySelectorAll("details.history-steps");
    expect(steps).toHaveLength(1);
    expect(steps[0]).not.toHaveAttribute("open");
    expect(steps[0].querySelectorAll("pre")).toHaveLength(3);
    expect(steps[0].querySelector("img")).toBeNull();
    fireEvent.click(images[1].closest("button")!);
    expect(within(screen.getByRole("dialog")).getByRole("img")).toHaveAttribute(
      "src",
      png,
    );
  },
);

it("renders the corrected Codex history detail through the browser entry", async () => {
  vi.mocked(nativeHistoryApi.list).mockResolvedValue({
    rows: [row("codex", "Attachment fixture")],
    next: null,
    partial: false,
  });
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    messages: [
      {
        role: "user",
        text: "这是什么模型",
        images: 1,
        imageUrls: ["data:image/png;base64,iVBORw0KGgo="],
      },
    ],
  });
  browse([access("codex")]);
  fireEvent.click(
    await screen.findByRole("heading", { name: "Attachment fixture" }),
  );
  expect(await screen.findByText("这是什么模型")).toBeVisible();
  expect(await screen.findAllByRole("img")).toHaveLength(1);
  expect(
    screen.queryByText(
      /Files mentioned by the user|codex-clipboard|Image attachment|Distinguish instructions|My request:|<image|unavailable/i,
    ),
  ).not.toBeInTheDocument();
});

it.each(inventory)(
  "shows assistant attachments, SVGs and manual image links for %s",
  async (agent) => {
    const source = "data:image/png;base64,iVBORw0KGgo=";
    vi.mocked(nativeHistoryApi.read).mockResolvedValue({
      ...detail,
      messages: [
        {
          role: "assistant",
          text: '<svg viewBox="0 0 10 10"><circle r="2"/></svg>\n\n![figure](https://example.invalid/image.svg)',
          images: 1,
          imageUrls: [source],
        },
      ],
    });
    transcript(agent);
    const link = await screen.findByRole("link", { name: "figure" });
    expect(link).toHaveAttribute("href", "https://example.invalid/image.svg");
    const images = screen.getAllByRole("img");
    expect(images.map((image) => image.getAttribute("src"))).toEqual([
      expect.stringMatching(/^data:image\/svg\+xml;base64,/),
      source,
    ]);
    expect(screen.queryByText("sessionHistory.imagesUnavailable")).toBeNull();
  },
);
