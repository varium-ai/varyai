import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import {
  AgentUpdatePanel,
  getAgentUpdateEntries,
} from "@/components/agents/AgentUpdatePanel";
import { MANAGED_APP_IDS } from "@/config/appConfig";
import { settingsApi } from "@/lib/api/settings";
import { toast } from "sonner";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import ja from "@/i18n/locales/ja.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import type { useAgentUpdates } from "@/hooks/useAgentUpdates";

function fixture() {
  return {
    cli: new Map(),
    desktop: {},
    updatable: [],
    active: [],
    deferred: [],
    results: [],
    progress: { index: 0, total: 0 },
    pending: null,
    busy: false,
    updateBusy: false,
    showBar: false,
    isBusy: () => false,
    start: vi.fn(),
    recheck: vi.fn(),
    confirm: vi.fn(),
    cancel: vi.fn(),
  } as unknown as ReturnType<typeof useAgentUpdates>;
}
describe("footer Agent updates", () => {
  it("shows actual desktop download bytes and percentage in the updating row", async () => {
    const updates = fixture();
    updates.active = ["claude-desktop"];
    updates.updateBusy = true;
    updates.isBusy = (app) => app === "claude-desktop";
    Object.assign(updates, {
      updateProgress: {
        "claude-desktop": {
          stage: "downloading",
          downloadedBytes: 128,
          totalBytes: 256,
        },
      },
    });
    render(
      <QueryClientProvider client={new QueryClient()}>
        <AgentUpdatePanel
          installed={["claude-desktop"]}
          updates={updates}
          platform="macos"
        />
      </QueryClientProvider>,
    );
    await userEvent.click(
      screen.getByRole("button", { name: "agentUpdates.panel.trigger" }),
    );
    expect(screen.getByRole("progressbar")).toHaveAttribute("value", "128");
    expect(screen.getByRole("progressbar")).toHaveAttribute("max", "256");
    expect(screen.getByRole("status")).toHaveTextContent("50%");
    expect(screen.getByRole("status")).toHaveTextContent("128 B / 256 B");
  });
  it("keeps download progress indeterminate when the server omits a total", async () => {
    const updates = fixture();
    updates.active = ["claude-desktop"];
    updates.isBusy = (app) => app === "claude-desktop";
    Object.assign(updates, {
      updateProgress: {
        "claude-desktop": {
          stage: "downloading",
          downloadedBytes: 128,
          totalBytes: null,
        },
      },
    });
    render(
      <QueryClientProvider client={new QueryClient()}>
        <AgentUpdatePanel
          installed={["claude-desktop"]}
          updates={updates}
          platform="windows"
        />
      </QueryClientProvider>,
    );
    await userEvent.click(
      screen.getByRole("button", { name: "agentUpdates.panel.trigger" }),
    );
    expect(screen.getByRole("progressbar")).not.toHaveAttribute("value");
    expect(screen.getByRole("status")).toHaveTextContent("128 B");
    expect(screen.getByRole("status")).not.toHaveTextContent("%");
  });
  it.each([en, zh, ja, zhTW])(
    "includes panel actions and matching count interpolation in every locale",
    (locale) => {
      const panel = locale.agentUpdates.panel;
      expect(panel.title).toBeTruthy();
      expect(panel.open).toBeTruthy();
      expect(panel.update).toBeTruthy();
      expect(panel.trigger).toContain("{{count}}");
      expect(panel.all).toContain("{{count}}");
      expect(panel.checkFailed).toBeTruthy();
      expect(Object.keys(locale.agentUpdates.stages).sort()).toEqual(
        [
          "checking",
          "running",
          "downloading",
          "verifying",
          "unpacking",
          "closing",
          "installing",
          "reopening",
          "confirming",
        ].sort(),
      );
    },
  );
  it("keeps busy and deferred rows visible after availability changes", () => {
    const updates = fixture();
    updates.active = ["codex"];
    updates.deferred = ["claude-desktop"];
    const entries = getAgentUpdateEntries(
      ["codex", "claude-desktop"],
      updates,
      "windows",
    );
    expect(entries.map((entry) => entry.app)).toEqual([
      "claude-desktop",
      "codex",
    ]);
  });
  it("opens website-only releases without executing an update and sanitizes failures", async () => {
    const updates = fixture();
    updates.desktop = {
      "deepseek-harness": {
        supported: true,
        installed: true,
        source: "desktop",
        version: "1.0.0",
        latest_version: "1.1.0",
      },
    };
    const website = vi
      .spyOn(settingsApi, "openExternal")
      .mockRejectedValue(new Error("synthetic-private-browser-error"));
    const notice = vi.spyOn(toast, "error").mockReturnValue("notice");
    try {
      render(
        <QueryClientProvider client={new QueryClient()}>
          <AgentUpdatePanel
            installed={["deepseek-harness"]}
            updates={updates}
            platform="windows"
          />
        </QueryClientProvider>,
      );
      await userEvent.click(
        screen.getByRole("button", { name: "agentUpdates.panel.trigger" }),
      );
      await userEvent.click(
        screen.getByRole("button", { name: "agentUpdates.panel.open" }),
      );
      expect(website).toHaveBeenCalledWith("https://www.deepseek.com/harness/");
      expect(notice).toHaveBeenCalledWith("agentUpdates.panel.openFailed");
      expect(updates.start).not.toHaveBeenCalled();
      expect(screen.queryByText(/synthetic-private/)).not.toBeInTheDocument();
    } finally {
      website.mockRestore();
      notice.mockRestore();
    }
  });
  it.each(["macos", "windows", "linux"] as const)(
    "assesses every Agent on %s without fabricating unavailable versions",
    (platform) => {
      const updates = fixture();
      updates.desktop = Object.fromEntries(
        MANAGED_APP_IDS.map((app) => [
          app,
          {
            supported: true,
            installed: true,
            source: "desktop",
            version: "1.0.0",
            latest_version: "1.1.0",
          },
        ]),
      );
      updates.updatable = [...MANAGED_APP_IDS];
      const entries = getAgentUpdateEntries(MANAGED_APP_IDS, updates, platform);
      expect(entries.map((entry) => entry.app)).toEqual(MANAGED_APP_IDS);
      expect(
        entries.find((entry) => String(entry.app) === "glm"),
      ).toBeUndefined();
      for (const entry of entries) {
        expect(entry.automatic).toBe(
          entry.app !== "hermes" &&
            entry.app !== "codex" &&
            (platform === "macos" ||
              (platform === "windows" && entry.app === "claude-desktop")),
        );
      }
      updates.desktop = Object.fromEntries(
        MANAGED_APP_IDS.map((app) => [
          app,
          {
            supported: true,
            installed: true,
            source: "desktop",
            version: null,
            latest_version: "invalid",
          },
        ]),
      );
      updates.updatable = [];
      expect(getAgentUpdateEntries(MANAGED_APP_IDS, updates, platform)).toEqual(
        [],
      );
    },
  );
  it("keeps a CLI upgrade separate from desktop presence and filters missing installations", () => {
    const updates = fixture();
    updates.cli.set("codex", {
      name: "codex",
      version: "1.0.0",
      latest_version: "1.1.0",
    } as never);
    updates.updatable = ["codex"];
    expect(getAgentUpdateEntries(["codex"], updates, "windows")).toEqual([
      expect.objectContaining({ app: "codex", automatic: true, kind: "cli" }),
    ]);
    expect(getAgentUpdateEntries([], updates, "windows")).toEqual([]);
  });
  it.each([true, false])(
    "keeps per-tool update policy intact (disabled: %s)",
    async (disabled) => {
      const updates = fixture();
      updates.cli.set("claude", {
        version: "1.0.0",
        latest_version: "1.1.0",
      } as never);
      updates.updatable = ["claude"];
      render(
        <QueryClientProvider client={new QueryClient()}>
          <AgentUpdatePanel
            installed={["claude"]}
            updates={updates}
            platform="macos"
            disabled={disabled}
          />
        </QueryClientProvider>,
      );
      await userEvent.click(
        screen.getByRole("button", { name: "agentUpdates.panel.trigger" }),
      );
      const update = screen.getByRole("button", {
        name: "agentUpdates.panel.update",
      });
      expect(update).toHaveProperty("disabled", disabled);
      await userEvent.click(update);
      if (disabled) expect(updates.start).not.toHaveBeenCalled();
      else expect(updates.start).toHaveBeenCalledWith(["claude"]);
    },
  );
  it("shows a detection failure without claiming everything is current", async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <AgentUpdatePanel
          installed={[]}
          updates={fixture()}
          platform="windows"
          detectionFailed
        />
      </QueryClientProvider>,
    );
    await userEvent.click(
      screen.getByRole("button", { name: "agentUpdates.panel.trigger" }),
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "agentUpdates.panel.checkFailed",
    );
    expect(
      screen.queryByText("agentUpdates.panel.empty"),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "agentUpdates.panel.all" }),
    ).toBeDisabled();
  });
  it("opens above its trigger, batches automatic entries only, and restores focus on Escape", async () => {
    const updates = fixture();
    updates.cli.set("claude", {
      version: "1.0.0",
      latest_version: "1.1.0",
    } as never);
    updates.desktop = {
      "deepseek-harness": {
        supported: true,
        installed: true,
        source: "desktop",
        version: "1.0.0",
        latest_version: "1.1.0",
      },
    };
    updates.updatable = ["claude", "deepseek-harness"];
    render(
      <QueryClientProvider client={new QueryClient()}>
        <AgentUpdatePanel
          installed={["claude", "deepseek-harness"]}
          updates={updates}
          platform="windows"
        />
      </QueryClientProvider>,
    );
    const trigger = screen.getByRole("button", {
      name: "agentUpdates.panel.trigger",
    });
    expect(trigger).toHaveTextContent("2");
    expect(updates.start).not.toHaveBeenCalled();
    await userEvent.click(trigger);
    const dialog = screen.getByRole("dialog", {
      name: "agentUpdates.panel.title",
    });
    expect(within(dialog).getAllByRole("listitem")).toHaveLength(2);
    await userEvent.click(
      within(dialog).getByRole("button", { name: "agentUpdates.panel.all" }),
    );
    expect(updates.start).toHaveBeenCalledWith(["claude"]);
    await userEvent.keyboard("{Escape}");
    expect(trigger).toHaveFocus();
  });
});
