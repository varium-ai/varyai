import { copyPendingText, copyText } from "@/lib/clipboard";
import { proxyApi } from "@/lib/api/proxy";
import {
  act as renderAct,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, it, expect, vi } from "vitest";
import { toast } from "sonner";
import { NativeHistoryBrowser } from "@/components/sessions/NativeHistoryBrowser";
import { HistoryScrollPane } from "@/components/sessions/HistoryScrollPane";
import { historyTrashApi, nativeHistoryApi } from "@/lib/api/sessions";

vi.mock("@/lib/clipboard", () => ({
  copyText: vi.fn().mockResolvedValue(undefined),
  copyPendingText: vi.fn(async (command: Promise<string>) => {
    await command;
  }),
}));

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("returns to the conversation heading while preserving the conversation list position", () => {
  render(
    <div>
      <HistoryScrollPane kind="list">Sessions</HistoryScrollPane>
      <HistoryScrollPane>Conversation</HistoryScrollPane>
    </div>,
  );
  const list = screen.getByRole("region", { name: "workspaceNav.sessions" });
  const detail = screen.getByRole("region", { name: "sessionHistory.details" });
  const back = () =>
    within(detail).queryByRole("button", { name: "sessionHistory.backToTop" });
  fireEvent.scroll(list, { target: { scrollTop: 120 } });
  expect(back()).toBeNull();
  fireEvent.scroll(detail, { target: { scrollTop: 250 } });
  fireEvent.click(within(detail).getByRole("button"));
  expect(detail.scrollTop).toBe(0);
  expect(list.scrollTop).toBe(120);
  expect(detail).toHaveFocus();
  fireEvent.scroll(detail, { target: { scrollTop: 80 } });
  fireEvent.click(within(list).getByRole("button"));
  expect(list.scrollTop).toBe(0);
  expect(detail.scrollTop).toBe(80);
  fireEvent.scroll(detail, { target: { scrollTop: 0 } });
  expect(back()).toBeNull();
});

it("shows the detail scrollbar while scrolling and hides it after idle", () => {
  vi.useFakeTimers();
  render(
    <div>
      <HistoryScrollPane>Conversation</HistoryScrollPane>
    </div>,
  );
  const detail = screen.getByRole("region", { name: "sessionHistory.details" });
  expect(detail).not.toHaveAttribute("data-scrolling");

  fireEvent.scroll(detail, { target: { scrollTop: 120 } });
  expect(detail).toHaveAttribute("data-scrolling", "true");

  renderAct(() => {
    vi.advanceTimersByTime(999);
  });
  expect(detail).toHaveAttribute("data-scrolling", "true");

  renderAct(() => {
    vi.advanceTimersByTime(1);
  });
  expect(detail).not.toHaveAttribute("data-scrolling");
});

it.each(["codex", "claude", "openclaw", "hermes", "trae-intl"] as const)(
  "refreshes the %s list and open transcript without switching to a newer session",
  async (agent) => {
    const row = {
      reference: { agent, key: "open-session" },
      nativeId: "open-session",
      model: "fixture-native-model",
      costUsd: "0.125",
      title: "Open session",
      project: "/fixture",
      updated: 1,
      archived: false,
    };
    const list = vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
      rows: [row],
      next: null,
      partial: false,
    });
    const detail = {
      messages: [{ role: "user", text: "First question", images: 0 }],
      next: null,
      complete: true,
      revision: "first",
      project: "/fixture",
      terminals: [],
      desktopAvailable: false,
      targets: [],
      commandPreview: null,
    };
    const read = vi.spyOn(nativeHistoryApi, "read").mockResolvedValue(detail);
    vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
    vi.spyOn(historyTrashApi, "list").mockResolvedValue({
      entries: [],
      hiddenMatchKeys: [],
    });
    render(
      <QueryClientProvider client={new QueryClient()}>
        <NativeHistoryBrowser
          stores={[
            {
              agent,
              scope: "home",
              home: "/home",
              granted: true,
              hasSavedGrant: true,
            },
          ]}
        />
      </QueryClientProvider>,
    );
    await screen.findByText("First question");
    const card = within(screen.getByRole("button", { name: /Open session/ }));
    expect(card.getByText(/fixture-native-model/)).toBeVisible();
    expect(card.getByText(/\$0\.125/)).toBeVisible();
    list.mockResolvedValue({
      rows: [
        {
          ...row,
          reference: { agent, key: "new-session" },
          nativeId: "new-session",
          title: "New session",
          costUsd: "0",
          updated: 2,
        },
        row,
      ],
      next: null,
      partial: false,
    });
    read.mockResolvedValue({
      ...detail,
      revision: "second",
      messages: [
        ...detail.messages,
        { role: "assistant", text: "New CLI reply", images: 0 },
      ],
    });
    if (agent === "codex" || agent === "claude") {
      fireEvent.click(
        screen.getByRole("button", { name: "sessionHistory.refresh" }),
      );
    } else {
      fireEvent.focus(window);
    }
    const newCard = within(
      await screen.findByRole("button", { name: /New session/ }),
    );
    expect(newCard.getByText(/\$0\.00/)).toBeVisible();
    expect(newCard.getByText(/\$0\.00/).getAttribute("title")).toContain(
      "sessionHistory.accountingScopeHelp",
    );
    expect(await screen.findByText("New CLI reply")).toBeVisible();
    expect(screen.getByRole("heading", { name: "Open session" })).toBeVisible();
    expect(read).toHaveBeenLastCalledWith(row.reference, 0);
  },
);

it("labels an unnamed conversation in the list and detail but preserves its native resume ID", async () => {
  const id = "a1418610-8126-4663-be98-c5614d6a52dd";
  vi.spyOn(nativeHistoryApi, "resumeCommand").mockResolvedValue(
    `cd /fixture && codex resume ${id}`,
  );
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
  vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
    rows: [
      {
        reference: { key: "opaque", agent: "codex" },
        nativeId: id,
        title: null,
        project: "/fixture",
        updated: 1,
        archived: false,
      },
    ],
    next: null,
    partial: false,
  });
  vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
    messages: [],
    next: null,
    complete: false,
    revision: "r1",
    terminals: ["terminal", "iterm2"],
    targets: [],
    desktopAvailable: false,
    commandPreview: `cd /fixture && codex resume ${id}`,
    project: "/fixture",
  });
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <NativeHistoryBrowser
          stores={[
            {
              agent: "codex",
              home: "/fixture",
              scope: "test",
              granted: true,
              hasSavedGrant: true,
            },
          ]}
        />
      </QueryClientProvider>,
    );
    expect(
      await screen.findByRole("button", { name: /sessionHistory.untitled/ }),
    ).toBeVisible();
    await waitFor(() =>
      expect(
        screen.getByRole("heading", { name: "sessionHistory.untitled" }),
      ).toBeVisible(),
    );
    const card = within(
      screen.getByRole("button", { name: /sessionHistory.untitled/ }),
    );
    expect(card.getByText(/sessionHistory.modelUnknown/)).toBeVisible();
    expect(card.queryByText("—")).toBeNull();
    expect(card.queryByText("sessionHistory.costUnknown")).toBeNull();
    expect(screen.queryByText(`cd /fixture && codex resume ${id}`)).toBeNull();
    fireEvent.click(
      screen.getByRole("button", { name: "sessionHistory.continue" }),
    );
    expect(
      await screen.findByText(`cd /fixture && codex resume ${id}`),
    ).toBeVisible();
  } finally {
    vi.restoreAllMocks();
  }
});

it("shows recent gateway metadata with no native scan, transcript or continuation", async () => {
  const observations = vi
    .spyOn(nativeHistoryApi, "observations")
    .mockResolvedValue([
      {
        agent: "claude",
        key: "gateway-fixture",
        model: "fixture model",
        costUsd: "0.000001",
        updated: 100,
      },
    ]);
  const list = vi.spyOn(nativeHistoryApi, "list");
  const read = vi.spyOn(nativeHistoryApi, "read");
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <NativeHistoryBrowser
          stores={[
            {
              agent: "claude",
              home: null,
              scope: null,
              granted: false,
              hasSavedGrant: false,
            },
          ]}
        />
      </QueryClientProvider>,
    );
    const detail = within(
      screen.getByRole("region", { name: "sessionHistory.details" }),
    );
    expect(
      await detail.findByRole("heading", { name: "fixture model" }),
    ).toBeVisible();
    expect(detail.getByText(/sessionHistory.metadataOnly/)).toBeVisible();
    const card = within(screen.getByRole("button", { name: /fixture model/ }));
    expect(card.getByText(/0\.000001/)).toBeVisible();
    expect(list).not.toHaveBeenCalled();
    expect(read).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", { name: "sessionHistory.continue" }),
    ).not.toBeInTheDocument();
  } finally {
    observations.mockRestore();
    list.mockRestore();
    read.mockRestore();
  }
});

it("places redactions and cost in a dedicated metrics row after the model in native and gateway cards", async () => {
  vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
    rows: [
      {
        reference: { agent: "claude", key: "redacted-native" },
        nativeId: "redacted-native",
        model: "zai-org/GLM-5-FP8",
        provider: "bosapi",
        costUsd: "0.020836",
        metrics: { redactions: 4 },
        title: "Native redacted session",
        project: "/fixture",
        updated: 2,
        archived: false,
      },
    ],
    next: null,
    partial: false,
  });
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([
    {
      agent: "codex",
      key: "redacted-gateway",
      model: "zai-org/GLM-5.1-FP8",
      costUsd: "0.001261",
      metrics: { redactions: 1 },
      updated: 1000,
    },
  ]);
  vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
    messages: [],
    next: null,
    complete: true,
    revision: "r1",
    project: "/fixture",
    terminals: [],
    desktopAvailable: false,
    targets: [],
    commandPreview: null,
  });
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [],
    hiddenMatchKeys: [],
  });

  render(
    <QueryClientProvider client={new QueryClient()}>
      <NativeHistoryBrowser
        stores={[
          {
            agent: "claude",
            scope: "home",
            home: "/home",
            granted: true,
            hasSavedGrant: true,
          },
        ]}
      />
    </QueryClientProvider>,
  );

  const nativeCard = await screen.findByRole("button", {
    name: /Native redacted session/,
  });
  const gatewayCard = await screen.findByRole("button", {
    name: /zai-org\/GLM-5\.1-FP8/,
  });

  for (const card of [nativeCard, gatewayCard]) {
    const meta = card.querySelector(".history-card-meta");
    expect(meta).not.toBeNull();
    const children = Array.from(meta!.children);
    expect(children.map((el) => el.className)).toEqual([
      "history-card-model",
      "history-card-metrics",
    ]);
    const metrics = children[1];
    expect(metrics.querySelector(".history-redactions")).not.toBeNull();
    expect(metrics.querySelector(".history-card-cost")).not.toBeNull();
  }
});

it.each(["codex", "claude"] as const)(
  "confirms handoff from %s and never publishes on cancellation",
  async (agent) => {
    const success = vi.spyOn(toast, "success").mockReturnValue("toast");
    const other = agent === "codex" ? "claude" : "codex";
    const ref = { agent, key: "fixture-key" } as const;
    const observations = vi
      .spyOn(nativeHistoryApi, "observations")
      .mockResolvedValue([]);
    const list = vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
      rows: [
        {
          reference: ref,
          title: "A fixture conversation",
          project: "/fixture",
          updated: 1,
          archived: false,
          nativeId: "fixture",
        },
        {
          reference: { agent, key: "second" },
          title: "Second conversation",
          project: "/fixture",
          updated: 0,
          archived: false,
          nativeId: "second",
        },
      ],
      partial: false,
      next: null,
    });
    const read = vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
      messages: [
        { role: "user", text: "early fixture", images: 0 },
        { role: "assistant", text: "Earlier reply", images: 0 },
        { role: "user", text: "latest fixture", images: 0 },
      ],
      next: null,
      complete: true,
      revision: "r1",
      terminals: ["terminal", "iterm2"],
      targets: [
        { agent: other, home: "/target", scope: "b", cliAvailable: true },
        { agent: "pi", home: "/pi", scope: "pi-scope", cliAvailable: true },
      ],
      desktopAvailable: false,
      commandPreview: "fixture command",
      project: "/fixture",
    });
    vi.spyOn(nativeHistoryApi, "resumeCommand").mockResolvedValue(
      "fixture command",
    );
    const act = vi.spyOn(nativeHistoryApi, "act").mockResolvedValue({
      command: "converted target command",
      id: "target",
      opened: false,
    });
    try {
      vi.spyOn(proxyApi, "getHistoryAgentInstallations").mockResolvedValue({
        codex: true,
        claude: true,
      });
      render(
        <QueryClientProvider client={new QueryClient()}>
          <NativeHistoryBrowser
            stores={[
              {
                agent,
                scope: "a",
                home: "/c",
                granted: true,
                hasSavedGrant: true,
              },
              {
                agent: other,
                scope: "b",
                home: "/d",
                granted: false,
                hasSavedGrant: false,
              },
            ]}
          />
        </QueryClientProvider>,
      );
      expect(
        await screen.findByRole("button", { name: /A fixture conversation/ }),
      ).toHaveAttribute("aria-pressed", "true");
      expect(await screen.findByText("latest fixture")).toBeVisible();
      fireEvent.click(
        screen.getByRole("combobox", { name: "sessionHistory.filterAgents" }),
      );
      fireEvent.click(
        await screen.findByRole("option", {
          name: agent === "codex" ? "Codex" : "Claude Code",
        }),
      );
      expect(await screen.findByText("early fixture")).toBeVisible();
      expect(
        screen.queryByRole("button", { name: "sessionHistory.earlier" }),
      ).toBeNull();
      expect(list.mock.calls).toEqual([[agent, 0]]);
      const header = screen.getByRole("button", {
        name: "sessionHistory.continue",
      });
      fireEvent.click(header);
      const panel = await screen.findByRole("dialog", {
        name: "sessionHistory.methods.title",
      });
      expect(within(panel).getByText("fixture command")).toBeVisible();
      fireEvent.keyDown(panel, { key: "Escape" });
      await waitFor(() => expect(panel).not.toBeInTheDocument());
      expect(act).not.toHaveBeenCalled();

      fireEvent.click(header);
      fireEvent.click(
        await screen.findByRole("button", {
          name: /sessionHistory.switchAgent/,
        }),
      );
      expect(act).not.toHaveBeenCalled();
      expect(
        screen.getByRole("button", {
          name: "sessionHistory.methods.convertCopy",
        }),
      ).toBeVisible();
      fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
      expect(act).not.toHaveBeenCalled();
      for (const open of [false, true]) {
        fireEvent.click(header);
        fireEvent.change(
          within(await screen.findByRole("dialog")).getByRole("combobox", {
            name: "settings.terminal.title",
          }),
          { target: { value: "iterm2" } },
        );
        fireEvent.change(
          screen.getByRole("combobox", { name: "sessionHistory.targetAgent" }),
          { target: { value: open ? "pi" : other } },
        );
        fireEvent.click(
          await screen.findByRole("button", {
            name: /sessionHistory.switchAgent/,
          }),
        );
        const key = open
          ? "sessionHistory.methods.convertOpen"
          : "sessionHistory.methods.convertCopy";
        fireEvent.click(await screen.findByRole("button", { name: key }));
        await waitFor(() =>
          expect(act).toHaveBeenLastCalledWith({
            reference: ref,
            revision: "r1",
            target: open ? "pi" : other,
            targetScope: open ? "pi-scope" : "b",
            open,
            ...(open ? { terminal: "iterm2" } : {}),
          }),
        );
        await waitFor(() => expect(header).toBeEnabled());
        if (!open) {
          const pending = vi.mocked(copyPendingText).mock.lastCall?.[0];
          await expect(pending).resolves.toBe("converted target command");
          expect(success).toHaveBeenCalledExactlyOnceWith(
            "sessionHistory.convertedCommandCopied",
            expect.objectContaining({ duration: 6000 }),
          );
          expect(
            screen.queryByText("sessionHistory.convertedCommandCopied"),
          ).toBeNull();
        } else {
          expect(
            await screen.findByText("sessionHistory.openFailed"),
          ).toBeVisible();
          expect(screen.getByText("converted target command")).toBeVisible();
          expect(success).toHaveBeenCalledTimes(1);
        }
      }
      fireEvent.click(
        screen.getByRole("button", { name: /Second conversation/ }),
      );
      await screen.findByRole("heading", { name: "Second conversation" });
      fireEvent.click(
        await screen.findByRole("button", { name: "sessionHistory.continue" }),
      );
      fireEvent.click(
        await screen.findByRole("button", {
          name: /sessionHistory.methods.terminal/,
        }),
      );
      await waitFor(() =>
        expect(act).toHaveBeenLastCalledWith({
          reference: { agent, key: "second" },
          target: agent,
          revision: "r1",
          targetScope: "a",
          open: true,
          terminal: "terminal",
        }),
      );
    } finally {
      observations.mockRestore();
      list.mockRestore();
      read.mockRestore();
      act.mockRestore();
    }
  },
);

it.each([
  ["codex", "iterm2"],
  ["claude", "iterm2"],
  ["codex", "warp"],
  ["claude", "warp"],
] as const)(
  "copies and opens the selected %s session in %s",
  async (agent, terminal) => {
    const reference = { agent, key: "selected" };
    const scope = "source";
    vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
    vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
      rows: [
        {
          reference,
          nativeId: "native",
          title: "Example",
          project: "/fixture",
          updated: 1,
          archived: false,
        },
      ],
      next: null,
      partial: false,
    });
    vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
      messages: [{ role: "user", text: "Fixture session", images: 0 }],
      next: null,
      complete: false,
      revision: "r2",
      project: "/fixture",
      terminals: ["terminal", terminal],
      targets: [],
      desktopAvailable: agent === "codex" && terminal === "warp",
      commandPreview: "verified command",
    });
    vi.spyOn(nativeHistoryApi, "resumeCommand").mockResolvedValue(
      "verified command",
    );
    const act = vi.spyOn(nativeHistoryApi, "act").mockResolvedValue({
      id: "native",
      command: "verified command",
      opened: false,
    });
    let finishCopy!: () => void;
    vi.mocked(copyText)
      .mockClear()
      .mockImplementationOnce(
        () =>
          new Promise<void>((resolve) => {
            finishCopy = resolve;
          }),
      );
    render(
      <QueryClientProvider client={new QueryClient()}>
        <NativeHistoryBrowser
          stores={[
            {
              agent,
              scope,
              home: "/fixture",
              granted: true,
              hasSavedGrant: true,
            },
          ]}
        />
      </QueryClientProvider>,
    );
    const header = await screen.findByRole("button", {
      name: "sessionHistory.continue",
    });
    fireEvent.click(header);
    let panel = within(
      await screen.findByRole("dialog", {
        name: "sessionHistory.methods.title",
      }),
    );
    expect(
      panel.getByRole("button", { name: /sessionHistory.switchOther/ }),
    ).toBeEnabled();
    fireEvent.click(
      panel.getByRole("button", { name: "sessionHistory.copyCommand" }),
    );
    await waitFor(() =>
      expect(copyText).toHaveBeenCalledWith("verified command"),
    );
    expect(panel.getByText(/sessionHistory.methods.recognized/)).toBeVisible();
    expect(panel.getByText("sessionHistory.methods.recommended")).toBeVisible();
    expect(panel.getByRole("combobox")).toBeEnabled();
    const copyButton = panel.getByRole("button", {
      name: "sessionHistory.copyCommand",
    });
    expect(copyButton).toBeDisabled();
    vi.useFakeTimers();
    await renderAct(async () => {
      finishCopy();
      await vi.advanceTimersByTimeAsync(10);
    });
    expect(copyButton).toHaveAccessibleName("sessionHistory.copied");
    expect(copyButton).toHaveAttribute("data-copied", "true");
    expect(copyButton.firstChild).toHaveClass("lucide-check");
    expect(copyButton.firstChild).toHaveAttribute("aria-hidden", "true");
    renderAct(() => vi.advanceTimersByTime(1900));
    expect(copyButton).toHaveAccessibleName("sessionHistory.copied");
    await renderAct(async () => {
      await vi.advanceTimersByTimeAsync(110);
    });
    expect(copyButton).toHaveAccessibleName("sessionHistory.copyCommand");
    expect(copyButton).not.toHaveAttribute("data-copied", "true");
    expect(copyButton.querySelector("svg")).toBeNull();
    vi.useRealTimers();
    expect(nativeHistoryApi.resumeCommand).toHaveBeenLastCalledWith(
      reference,
      "r2",
      scope,
    );
    panel = within(
      await screen.findByRole("dialog", {
        name: "sessionHistory.methods.title",
      }),
    );
    fireEvent.change(panel.getByRole("combobox"), {
      target: { value: terminal },
    });
    expect(act).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toBeVisible();
    fireEvent.click(
      panel.getByRole("button", { name: /sessionHistory.methods.terminal/ }),
    );
    await waitFor(() =>
      expect(act).toHaveBeenLastCalledWith({
        reference,
        target: agent,
        targetScope: scope,
        revision: "r2",
        open: true,
        terminal,
      }),
    );
    expect(
      await screen.findByText("sessionHistory.openFailed"),
    ).toHaveAttribute("data-tone", "error");
    fireEvent.click(header);
    const desktop = agent === "codex" && terminal === "warp";
    const key = desktop
      ? "sessionHistory.methods.originalApp"
      : "sessionHistory.methods.originalCli";
    fireEvent.click(await screen.findByRole("button", { name: key }));
    await waitFor(() =>
      expect(act).toHaveBeenLastCalledWith({
        reference,
        target: agent,
        targetScope: scope,
        revision: "r2",
        open: true,
        ...(desktop ? { desktop: true } : {}),
      }),
    );
  },
);

it("matches T3 Code native rows against bound gateway observations across matchKey and extraMatchKeys without duplicating gateway cards", async () => {
  vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
    rows: [
      {
        reference: { agent: "t3code", key: "t3-priced" },
        nativeId: "thread-priced",
        matchKey: "bound-active-key",
        extraMatchKeys: ["bound-older-key", "app-thread-key"],
        model: "zai-org/GLM-5.3-Flash",
        provider: "Fixture Supplier",
        costUsd: "0.02",
        metrics: { inputTokens: 140, outputTokens: 30, cacheReadTokens: 50 },
        title: "Reply Request 1",
        project: null,
        updated: 20,
        archived: false,
      },
      {
        reference: { agent: "t3code", key: "t3-extra-only" },
        nativeId: "thread-extra-only",
        matchKey: "unseen-active-key",
        extraMatchKeys: ["observed-extra-key"],
        model: "zai-org/GLM-5-FP8",
        provider: "Fixture Supplier",
        costUsd: null,
        metrics: { inputTokens: 80, outputTokens: 15 },
        title: "Initial Greeting",
        project: null,
        updated: 10,
        archived: false,
      },
    ],
    next: null,
    partial: false,
  });
  vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
    messages: [{ role: "user", text: "Hello from T3 Code", images: 0 }],
    next: null,
    complete: true,
    revision: "rev-1",
    project: null,
    terminals: [],
    desktopAvailable: false,
    targets: [],
    commandPreview: null,
  });
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([
    {
      agent: "t3code",
      key: "bound-active-key",
      model: "zai-org/GLM-5.3-Flash",
      provider: "Fixture Supplier",
      costUsd: "0.012",
      updated: 20_000,
    },
    {
      agent: "t3code",
      key: "bound-older-key",
      model: "zai-org/GLM-5.3-Flash",
      provider: "Fixture Supplier",
      costUsd: "0.008",
      updated: 15_000,
    },
    {
      agent: "t3code",
      key: "observed-extra-key",
      model: "zai-org/GLM-5-FP8",
      provider: "Fixture Supplier",
      costUsd: null,
      updated: 10_000,
    },
  ]);
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [],
    hiddenMatchKeys: [],
  });

  render(
    <QueryClientProvider client={new QueryClient()}>
      <NativeHistoryBrowser
        stores={[
          {
            agent: "t3code",
            scope: "t3-home",
            home: "/t3",
            granted: true,
            hasSavedGrant: true,
          },
        ]}
      />
    </QueryClientProvider>,
  );

  await screen.findByText("Hello from T3 Code");
  expect(screen.queryByText("sessionHistory.metadataOnly")).toBeNull();
  const detail = screen.getByRole("article");
  expect(within(detail).getByText(/sessionHistory\.observed/)).toBeVisible();
  expect(
    within(detail).getByText(/zai-org\/GLM-5\.3-Flash · Fixture Supplier/),
  ).toBeVisible();

  const pricedCard = within(
    screen.getByRole("button", { name: /Reply Request 1/ }),
  );
  expect(pricedCard.getByText(/\$0\.02/)).toBeVisible();

  const unpricedCard = screen.getByRole("button", { name: /Initial Greeting/ });
  expect(within(unpricedCard).queryByText(/\$/)).toBeNull();
  fireEvent.click(unpricedCard);
  await waitFor(() =>
    expect(
      within(screen.getByRole("article")).getByText(
        /zai-org\/GLM-5-FP8 · Fixture Supplier/,
      ),
    ).toBeVisible(),
  );
  expect(
    within(screen.getByRole("article")).getByText(/sessionHistory\.observed/),
  ).toBeVisible();
});

it("renders distinct labels, data attributes, and tooltips for all five cost statuses across native and gateway cards", async () => {
  vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
    rows: [
      {
        reference: { agent: "codex", key: "partial-key" },
        title: "Mixed model partial cost",
        project: "/fixture",
        updated: 500,
        archived: false,
        nativeId: "partial-id",
        model: "DeepSeek-V4.1-Flash",
        models: ["DeepSeek-V4.1-Flash", "GPT-6.2 Sol"],
        costUsd: "26.56396",
        costStatus: "partial",
        modelCosts: [
          {
            model: "GPT-6.2 Sol",
            costUsd: "26.56396",
            costStatus: "complete",
          },
          {
            model: "DeepSeek-V4.1-Flash",
          },
        ],
      },
      {
        reference: { agent: "codex", key: "complete-key" },
        title: "Complete recorded cost",
        project: "/fixture",
        updated: 400,
        archived: false,
        nativeId: "complete-id",
        model: "gpt-6.2-sol",
        costUsd: "0.15",
        costStatus: "complete",
      },
      {
        reference: { agent: "codex", key: "estimated-key" },
        title: "Estimated catalog cost",
        project: "/fixture",
        updated: 300,
        archived: false,
        nativeId: "estimated-id",
        model: "gpt-6.2-sol",
        costUsd: "0.176",
        costStatus: "estimated",
      },
      {
        reference: { agent: "codex", key: "free-key" },
        title: "Confirmed free session",
        project: "/fixture",
        updated: 200,
        archived: false,
        nativeId: "free-id",
        model: "fixture-free-model",
        costUsd: "0",
        costStatus: "free",
      },
      {
        reference: { agent: "codex", key: "unknown-key" },
        title: "Unknown unpriced session",
        project: "/fixture",
        updated: 100,
        archived: false,
        nativeId: "unknown-id",
        model: "unpriced-model",
        costUsd: null,
        costStatus: null,
      },
    ],
    next: null,
    partial: false,
  });
  vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
    messages: [{ role: "user", text: "Fixture", images: 0 }],
    next: null,
    complete: true,
    revision: "r1",
    project: "/fixture",
    terminals: [],
    desktopAvailable: false,
    targets: [],
    commandPreview: null,
  });
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([
    {
      agent: "codex",
      key: "gw-partial-only",
      model: "DeepSeek-V4.1-Flash",
      costUsd: "1.25",
      costStatus: "partial",
      updated: 600_000,
    },
  ]);
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [],
    hiddenMatchKeys: [],
  });

  render(
    <QueryClientProvider client={new QueryClient()}>
      <NativeHistoryBrowser
        stores={[
          {
            agent: "codex",
            scope: "codex-home",
            home: "/codex",
            granted: true,
            hasSavedGrant: true,
          },
        ]}
      />
    </QueryClientProvider>,
  );

  const partialCard = await screen.findByRole("button", {
    name: /Mixed model partial cost/,
  });
  const partialModel = partialCard.querySelector(".history-card-model");
  expect(partialModel).toHaveTextContent("sessionHistory.multiModelSummary");
  expect(partialModel).toHaveAttribute(
    "title",
    expect.stringContaining("DeepSeek-V4.1-Flash / GPT-6.2 Sol"),
  );
  const partialCost = partialCard.querySelector(".history-card-cost");
  expect(partialCost).toHaveAttribute("data-cost-status", "partial");
  expect(partialCost).toHaveTextContent("sessionHistory.costPartialLabel");
  expect(partialCost).toHaveAttribute(
    "title",
    expect.stringContaining("GPT-6.2 Sol: $26.56396"),
  );
  expect(partialCost).toHaveAttribute(
    "title",
    expect.stringContaining("DeepSeek-V4.1-Flash: sessionHistory.costUnpriced"),
  );

  const completeCard = screen.getByRole("button", {
    name: /Complete recorded cost/,
  });
  const completeCost = completeCard.querySelector(".history-card-cost");
  expect(completeCost).toHaveAttribute("data-cost-status", "complete");
  expect(completeCost).toHaveTextContent("$0.15");
  expect(completeCost).toHaveAttribute(
    "title",
    expect.stringContaining("sessionHistory.costComplete"),
  );

  const estimatedCard = screen.getByRole("button", {
    name: /Estimated catalog cost/,
  });
  const estimatedCost = estimatedCard.querySelector(".history-card-cost");
  expect(estimatedCost).toHaveAttribute("data-cost-status", "estimated");
  expect(estimatedCost).toHaveTextContent("sessionHistory.costEstimatedLabel");
  expect(estimatedCost).toHaveAttribute(
    "title",
    expect.stringContaining("sessionHistory.costEstimated"),
  );

  const freeCard = screen.getByRole("button", {
    name: /Confirmed free session/,
  });
  const freeCost = freeCard.querySelector(".history-card-cost");
  expect(freeCost).toHaveAttribute("data-cost-status", "free");
  expect(freeCost).toHaveTextContent("sessionHistory.costFreeLabel");
  expect(freeCost).toHaveAttribute(
    "title",
    expect.stringContaining("sessionHistory.costFree"),
  );

  const unknownCard = screen.getByRole("button", {
    name: /Unknown unpriced session/,
  });
  expect(unknownCard.querySelector(".history-card-cost")).toBeNull();

  const gwCard = screen.getByRole("button", {
    name: /sessionHistory\.metadataOnly/,
  });
  const gwCost = gwCard.querySelector(".history-card-cost");
  expect(gwCost).toHaveAttribute("data-cost-status", "partial");
  expect(gwCost).toHaveTextContent("sessionHistory.costPartialLabel");
});

it("defines localized cost status labels and tooltips in all four runtime locales", async () => {
  const locales = await Promise.all([
    import("@/i18n/locales/en.json"),
    import("@/i18n/locales/zh.json"),
    import("@/i18n/locales/ja.json"),
    import("@/i18n/locales/zh-TW.json"),
  ]);
  for (const mod of locales) {
    const sh = mod.default.sessionHistory as Record<string, unknown>;
    for (const key of [
      "costPartialLabel",
      "costEstimatedLabel",
      "costFreeLabel",
      "costComplete",
      "costPartial",
      "costEstimated",
      "costFree",
      "multiModelSummary",
      "costUnpriced",
      "costBreakdownLabel",
      "costBreakdownModel",
      "costBreakdownResult",
      "costBreakdownStatus",
      "costStatusComplete",
      "costStatusPartial",
      "costStatusEstimated",
      "costStatusFree",
      "clearSearch",
    ]) {
      expect(typeof sh[key]).toBe("string");
      expect((sh[key] as string).trim().length).toBeGreaterThan(0);
    }
  }
});

it("shows a quick clear button in global search when non-empty and clears on click or Escape", async () => {
  vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
    rows: [],
    next: null,
    partial: false,
  });
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [],
    hiddenMatchKeys: [],
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <NativeHistoryBrowser
        stores={[
          {
            agent: "codex",
            scope: "codex-home",
            home: "/codex",
            granted: true,
            hasSavedGrant: true,
          },
        ]}
      />
    </QueryClientProvider>,
  );
  const input = (await screen.findByPlaceholderText(
    "sessionHistory.search",
  )) as HTMLInputElement;
  expect(
    screen.queryByRole("button", { name: "sessionHistory.clearSearch" }),
  ).toBeNull();
  const wrapper = input.closest(".history-global-search");
  expect(wrapper?.querySelector("kbd")).not.toBeNull();

  fireEvent.change(input, { target: { value: "回答和建设工程" } });
  expect(input.value).toBe("回答和建设工程");
  expect(wrapper?.querySelector("kbd")).toBeNull();
  const clearButton = screen.getByRole("button", {
    name: "sessionHistory.clearSearch",
  });
  fireEvent.click(clearButton);
  expect(input.value).toBe("");
  expect(document.activeElement).toBe(input);
  expect(
    screen.queryByRole("button", { name: "sessionHistory.clearSearch" }),
  ).toBeNull();
  expect(wrapper?.querySelector("kbd")).not.toBeNull();

  fireEvent.change(input, { target: { value: "another query" } });
  expect(input.value).toBe("another query");
  fireEvent.keyDown(input, { key: "Escape" });
  expect(input.value).toBe("");
  expect(
    screen.queryByRole("button", { name: "sessionHistory.clearSearch" }),
  ).toBeNull();
});
