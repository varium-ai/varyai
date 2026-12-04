import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createInstance } from "i18next";
import { toast } from "sonner";
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
import { I18nextProvider } from "react-i18next";
import en from "@/i18n/locales/en.json";
import { proxyApi } from "@/lib/api/proxy";
import { MANAGED_APP_IDS, getAppLabel } from "@/config/appConfig";
import { HistoryAccessPage } from "@/components/sessions/HistoryAccessPage";
import { NativeHistoryBrowser } from "@/components/sessions/NativeHistoryBrowser";
import { HistoryTranscript } from "@/components/sessions/HistoryTranscript";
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
  messages: [],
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
function transcript(agent: HistoryAgent) {
  mount(
    <HistoryTranscript
      row={row(agent)}
      stores={[access(agent)]}
      trashBusy={false}
      onTrash={vi.fn()}
      onRefresh={vi.fn()}
    />,
  );
}
const btn = (name: string) => screen.getByRole("button", { name });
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
    expiredCount: 0,
  });
});
afterEach(() => vi.restoreAllMocks());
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
      expect(
        await within(await screen.findByRole("status")).findByText(
          "resume fixture",
        ),
      ).toBeVisible();
      expect(toast.success).toHaveBeenCalledTimes(1);
    }
  },
);
it.each([
  ["sessionHistory.cliMissing", "sessionHistory.cliMissing"],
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
      screen.queryByRole("button", { name: "sessionHistory.exportMenu.title" }),
    ).toBeNull();
    expect(nativeHistoryApi.resumeCommand).not.toHaveBeenCalled();
  },
);
it("keeps empty native transcripts distinct from gateway metadata and never guesses a new original scope", async () => {
  vi.mocked(nativeHistoryApi.read).mockResolvedValue({
    ...detail,
    originalScope: null,
  });
  transcript("pi");
  expect(
    await screen.findByText("sessionHistory.noReadableMessages"),
  ).toBeVisible();
  fireEvent.click(btn("sessionHistory.continue"));
  expect(btn("sessionHistory.methods.originalCli")).toBeDisabled();
  expect(btn("sessionHistory.methods.copy")).toBeDisabled();
  expect(nativeHistoryApi.resumeCommand).not.toHaveBeenCalled();
});
it("merges native pages and observation-only agents, namespaces equal keys, and gates cleanup per row", async () => {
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
  expect(screen.getAllByRole("checkbox")).toHaveLength(1);
  fireEvent.click(btn("sessionHistory.cleanup.short"));
  await waitFor(() =>
    expect(historyTrashApi.short).toHaveBeenCalledWith("pi", [
      row("pi").reference,
    ]),
  );
  fireEvent.click(btn("sessionHistory.cleanup.exit"));
  fireEvent.click(screen.getByTitle("sessionHistory.allProjects"));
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
    const native = screen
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
    expect(pane.queryByRole("button")).toBeNull();
  }
  expect(nativeHistoryApi.read).not.toHaveBeenCalled();
});

it("offers only backend-approved single-row cleanup and hides opaque native IDs as titles", async () => {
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
    screen.queryByRole("button", { name: "sessionHistory.cleanup.start" }),
  ).toBeNull();
  fireEvent.keyDown(btn("sessionHistory.cleanup.more"), { key: "Enter" });
  expect(
    await screen.findByRole("menuitem", { name: "sessionHistory.refresh" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("menuitem", { name: "sessionHistory.cleanup.moveOne" }),
  ).toBeNull();
});

it("counts native and unmatched gateway sessions once and marks incomplete counts until the last page", async () => {
  const i18n = createInstance();
  await i18n.init({ lng: "en", resources: { en: { translation: en } } });
  vi.mocked(nativeHistoryApi.list).mockImplementation(
    async (agent, offset) => ({
      rows: [
        {
          ...row(agent),
          reference: { agent, key: String(offset) },
          matchKey: offset ? null : "match",
        },
      ],
      next: agent === "pi" && !offset ? 4 : null,
      partial: false,
    }),
  );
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
  fireEvent.click(btn("Load more"));
  expect(
    await screen.findByText("By project · 1 projects, 4 conversations"),
  ).toBeVisible();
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
