import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AgentConnectionsPage } from "@/components/agents/AgentConnectionsPage";
import { updatePromptState } from "@/components/agents/updatePrompts";
import { settingsApi } from "@/lib/api/settings";
import { proxyApi } from "@/lib/api/proxy";
import { agentConnectionsApi } from "@/lib/api/agentConnections";
import { toast } from "sonner";
import { MANAGED_APP_IDS } from "@/config/appConfig";

vi.mock("@/lib/api/agentConnections", () => ({
  agentConnectionsApi: {
    nativeModels: vi.fn(async () => []),
    nativeModel: vi.fn(async (app: string) => ({
      app,
      model: null,
      available: true,
    })),
    get: vi.fn(async (app: string) => {
      const entries = await agentConnectionsApi.list();
      return (
        entries.find((entry) => entry.app === app) ?? {
          app,
          enabled: false,
          configured: false,
          model: null,
          recoveryPending: false,
          restartRequired: false,
        }
      );
    }),
    list: vi.fn(async () => []),
    models: vi.fn(async () => []),
    set: vi.fn(),
  },
}));
vi.mock("@/lib/api/proxy", () => ({
  proxyApi: {
    getAgentInstallations: vi.fn(),
    getProxyStatus: vi.fn(async () => ({ running: true })),
  },
}));
vi.mock("@/lib/api/settings", () => ({
  settingsApi: {
    getToolVersions: vi.fn(),
    getAgentVersions: vi.fn(),
    getDesktopAgentInstallers: vi.fn(async () => ({})),
    installDesktopAgent: vi.fn(),
    runToolLifecycleAction: vi.fn(),
    probeToolInstallations: vi.fn(),
    openExternal: vi.fn(),
  },
}));
let detected: Record<string, boolean>;
function version(name: string, value: string | null) {
  return [
    {
      name,
      version: value,
      latest_version: null,
      error: null,
      installed_but_broken: false,
      env_type: "macos" as const,
      wsl_distro: null,
    },
  ];
}
function mount(compact = false) {
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <AgentConnectionsPage compact={compact} />
    </QueryClientProvider>,
  );
}
async function openInstallations(compact = false) {
  if (compact) {
    const summary = await screen.findByText("agentConnections.moreTools");
    fireEvent.click(summary);
    return summary.closest("details");
  }
  fireEvent.mouseDown(
    screen.getByRole("tab", {
      name: /^agentConnections.directory.notInstalled/,
    }),
    { button: 0 },
  );
  return screen.getByRole("tabpanel");
}
async function row(app: string) {
  await openInstallations();
  return screen.findByRole("group", { name: `apps.${app}` });
}
beforeEach(() => {
  updatePromptState.visible = true;
  vi.clearAllMocks();
  for (const kind of ["success", "info", "warning", "error"] as const) {
    vi.spyOn(toast, kind).mockReturnValue("notice");
  }
  vi.mocked(agentConnectionsApi.list).mockResolvedValue([]);
  detected = Object.fromEntries(MANAGED_APP_IDS.map((app) => [app, false]));
  vi.mocked(proxyApi.getAgentInstallations).mockImplementation(async () => ({
    ...detected,
  }));
  vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({});
  vi.mocked(settingsApi.getToolVersions).mockImplementation(async (tools) =>
    version(tools![0], null),
  );
  vi.mocked(settingsApi.runToolLifecycleAction).mockResolvedValue();
  vi.mocked(settingsApi.openExternal).mockResolvedValue();
});
describe("Agent installation shortcuts", () => {
  it("shows WorkBuddy AI independently when only the international edition is installed", async () => {
    detected["workbuddy-ai"] = true;
    mount();
    const international = await screen.findByRole("article", {
      name: "apps.workbuddy-ai",
    });
    expect(
      within(international).getByRole("switch", {
        name: "apps.workbuddy-ai",
      }),
    ).toBeEnabled();
    const domestic = await row("workbuddy");
    expect(
      within(domestic).getByRole("button", { name: "agentInstall.install" }),
    ).toBeEnabled();
    expect(agentConnectionsApi.set).not.toHaveBeenCalled();
  });
  it.each([
    ["workbuddy", "https://www.workbuddy.cn/"],
    ["workbuddy-ai", "https://www.workbuddy.ai/"],
    ["qoder", "https://qoder.cn/"],
  ])("opens %s’s own website from Not installed", async (app, website) => {
    mount();
    const desktop = await row(app);
    fireEvent.click(
      within(desktop).getByRole("button", {
        name: "agentConnections.website",
      }),
    );
    await waitFor(() =>
      expect(settingsApi.openExternal).toHaveBeenCalledWith(website),
    );
  });
  it.each([false, true])(
    "keeps a missing tool's reload failure visible (compact: %s)",
    async (compact) => {
      vi.mocked(agentConnectionsApi.list).mockResolvedValue([
        {
          app: "codex",
          enabled: false,
          configured: false,
          model: null,
          recoveryPending: false,
          restartRequired: false,
          reloadState: "failed",
        },
      ]);
      mount(compact);
      const panel = await openInstallations(compact);
      const failed = await screen.findByRole("group", { name: "apps.codex" });
      expect(await within(failed).findByRole("status")).toHaveTextContent(
        "agentConnections.states.reloadFailed",
      );
      expect(within(failed).queryByRole("switch")).not.toBeInTheDocument();
      expect(panel).toContainElement(failed);
      expect(
        screen.queryByRole("article", { name: "apps.codex" }),
      ).not.toBeInTheDocument();
      expect(
        within(failed).queryByRole("button", {
          name: "agentConnections.sorting.handle",
        }),
      ).not.toBeInTheDocument();
      expect(agentConnectionsApi.set).not.toHaveBeenCalled();
      expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
    },
  );
  it.each(["website", "install"])(
    "opens Doubao Work's product page from the %s shortcut",
    async (shortcut) => {
      mount();
      const desktop = await row("doubaowork");
      fireEvent.click(
        within(desktop).getByRole("button", {
          name:
            shortcut === "website"
              ? "agentConnections.website"
              : "agentInstall.install",
        }),
      );
      if (shortcut === "install") {
        fireEvent.click(
          await screen.findByRole("button", {
            name: "agentInstall.openWebsite",
          }),
        );
      }
      await waitFor(() =>
        expect(settingsApi.openExternal).toHaveBeenCalledWith(
          "https://www.doubao.com/work",
        ),
      );
      expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
    },
  );
  it.each([
    { app: "opencode", compact: false, recoveryPending: true },
    { app: "opencode", compact: true, recoveryPending: true },
    { app: "workbuddy", compact: false, recoveryPending: false },
    { app: "workbuddy", compact: true, recoveryPending: false },
    { app: "workbuddy-ai", compact: false, recoveryPending: false },
    { app: "workbuddy-ai", compact: true, recoveryPending: false },
  ] as const)(
    "shows only installation and website actions for missing $app with a saved connection (compact: $compact)",
    async ({ app, compact, recoveryPending }) => {
      vi.mocked(agentConnectionsApi.list).mockResolvedValue([
        {
          app,
          enabled: true,
          configured: !recoveryPending,
          model: null,
          recoveryPending,
          restartRequired: false,
        },
      ]);
      if (app !== "opencode") {
        vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
          [app]: {
            supported: true,
            installed: true,
            source: "desktop",
            version: "9.8.7",
            latest_version: null,
          },
        });
      }
      mount(compact);
      const panel = await openInstallations(compact);
      const missing = await screen.findByRole("group", {
        name: `apps.${app}`,
      });
      expect(panel).toContainElement(missing);
      expect(
        screen.queryByRole("article", { name: `apps.${app}` }),
      ).not.toBeInTheDocument();
      expect(
        within(missing).getByRole("button", { name: "agentInstall.install" }),
      ).toBeEnabled();
      expect(
        within(missing).getByRole("button", {
          name: "agentConnections.website",
        }),
      ).toBeEnabled();
      expect(within(missing).getAllByRole("button")).toHaveLength(2);
      expect(within(missing).queryByRole("switch")).not.toBeInTheDocument();
      expect(within(missing).queryByRole("combobox")).not.toBeInTheDocument();
      expect(
        within(missing).queryByText("9.8.7", { exact: false }),
      ).not.toBeInTheDocument();
      expect(agentConnectionsApi.set).not.toHaveBeenCalled();
      expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
    },
  );
  it("offers installation for missing agents, hides meaningless Connect actions, and never installs on mount", async () => {
    mount();
    const open = await row("opencode");
    expect(
      within(open).getByRole("button", { name: "agentInstall.install" }),
    ).toBeEnabled();
    expect(
      within(open).queryByRole("button", { name: "agentConnections.connect" }),
    ).not.toBeInTheDocument();
    for (const app of MANAGED_APP_IDS) {
      const agent = within(
        screen.getByRole("group", {
          name: app === "claude" ? "Claude Code" : `apps.${app}`,
        }),
      );
      const install = agent.queryByRole("button", {
        name: "agentInstall.install",
      });
      expect(install).toBeEnabled();
    }
    expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
  });
  it.each([false, true])(
    "keeps every other install shortcut available during a desktop download (compact: %s)",
    async (compact) => {
      vi.mocked(settingsApi.getDesktopAgentInstallers).mockResolvedValueOnce({
        "claude-desktop": {
          app: "claude-desktop",
          version: "1.2.3",
          sizeBytes: 256,
          format: "dmg",
        },
      });
      let finish!: () => void;
      let progress!: Parameters<typeof settingsApi.installDesktopAgent>[1];
      vi.mocked(settingsApi.installDesktopAgent).mockImplementationOnce(
        async (_app, onProgress) => {
          vi.useFakeTimers({
            toFake: ["performance", "setInterval", "clearInterval"],
          });
          progress = onProgress;
          onProgress({
            stage: "downloading",
            downloadedBytes: 0,
            totalBytes: 256,
          });
          await new Promise<void>((resolve) => {
            finish = resolve;
          });
        },
      );
      mount(compact);
      await openInstallations(compact);
      const desktop = await screen.findByRole("group", {
        name: "apps.claude-desktop",
      });
      fireEvent.click(
        await within(desktop).findByRole("button", {
          name: "agentInstall.install",
        }),
      );
      fireEvent.click(
        await screen.findByRole("button", {
          name: "agentInstall.installDesktop",
        }),
      );
      await waitFor(() =>
        expect(settingsApi.installDesktopAgent).toHaveBeenCalledOnce(),
      );
      try {
        expect(desktop).toHaveTextContent("0 B / 256 B · 0 B/s");
        act(() => {
          progress({
            stage: "downloading",
            downloadedBytes: 128,
            totalBytes: null,
          });
          vi.advanceTimersByTime(1000);
        });
        expect(desktop).toHaveTextContent("128 B / — · 128 B/s");
        act(() =>
          progress({
            stage: "interrupted",
            downloadedBytes: 128,
            totalBytes: 256,
          }),
        );
        expect(desktop).toHaveTextContent("128 B / 256 B");
        expect(
          within(desktop).getByRole("button", {
            name: "agentInstall.resumeDownload",
          }),
        ).toBeEnabled();
        expect(
          within(desktop).getByRole("button", {
            name: "agentInstall.stopDownload",
          }),
        ).toBeEnabled();
        for (const app of MANAGED_APP_IDS.filter(
          (id) => id !== "claude-desktop",
        )) {
          const other = screen.getByRole("group", {
            name: app === "claude" ? "Claude Code" : `apps.${app}`,
          });
          expect(
            within(other).getByRole("button", { name: "agentInstall.install" }),
          ).toBeEnabled();
        }
      } finally {
        await act(async () => finish());
        vi.useRealTimers();
      }
      await waitFor(() =>
        expect(toast.warning).toHaveBeenCalledExactlyOnceWith(
          "agentInstall.unverified",
        ),
      );
    },
  );
  it("requires install consent, guards duplicate clicks, refreshes detection and version, and never connects automatically", async () => {
    detected.claude = true;
    let finish!: () => void;
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      async () => {
        await new Promise<void>((resolve) => {
          finish = resolve;
        });
        detected.opencode = true;
        vi.mocked(settingsApi.getToolVersions).mockImplementation(
          async (tools) => version(tools![0], "1.2.3"),
        );
      },
    );
    mount();
    const open = await row("opencode");
    fireEvent.click(
      within(open).getByRole("button", { name: "agentInstall.install" }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText("agentInstall.consent"),
    ).toBeInTheDocument();
    expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
    const confirm = within(dialog).getByRole("button", {
      name: "agentInstall.confirm",
    });
    fireEvent.click(confirm);
    fireEvent.click(confirm);
    await waitFor(() =>
      expect(
        settingsApi.runToolLifecycleAction,
      ).toHaveBeenCalledExactlyOnceWith(["opencode"], "install"),
    );
    expect(screen.getByText("agentInstall.installing")).toBeInTheDocument();
    // The install button is replaced by the stop affordance while the external
    // installer runs, so a duplicate click cannot start a second run.
    expect(
      within(open).queryByRole("button", { name: "agentInstall.install" }),
    ).toBeNull();
    expect(
      within(open).getByRole("button", { name: "agentInstall.stopInstall" }),
    ).toBeEnabled();
    fireEvent.mouseDown(
      screen.getByRole("tab", {
        name: /^agentConnections.directory.installed/,
      }),
      { button: 0 },
    );
    expect(screen.getByRole("switch", { name: "apps.claude" })).toBeEnabled();
    finish();
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledExactlyOnceWith(
        "agentInstall.installed",
      ),
    );
    expect(
      await screen.findByRole("article", { name: "apps.opencode" }),
    ).toBeInTheDocument();
    expect(screen.getByText("1.2.3")).toBeInTheDocument();
    expect(agentConnectionsApi.set).not.toHaveBeenCalled();
  });
  it.each([
    ["codex", "https://openai.com/chatgpt/download"],
    ["workbuddy", "https://www.workbuddy.cn/"],
    ["workbuddy-ai", "https://www.workbuddy.ai/"],
    ["qoder", "https://qoder.cn/"],
  ])(
    "cancels without side effects and opens %s’s own installation page",
    async (app, website) => {
      mount();
      const desktop = await row(app);
      fireEvent.click(
        within(desktop).getByRole("button", { name: "agentInstall.install" }),
      );
      const dialog = await screen.findByRole("dialog");
      expect(
        within(dialog).getByText("agentInstall.websiteHint"),
      ).toBeInTheDocument();
      fireEvent.click(
        within(dialog).getByRole("button", { name: "common.cancel" }),
      );
      expect(settingsApi.openExternal).not.toHaveBeenCalled();
      fireEvent.click(
        within(desktop).getByRole("button", { name: "agentInstall.install" }),
      );
      fireEvent.click(
        await screen.findByRole("button", { name: "agentInstall.openWebsite" }),
      );
      await waitFor(() =>
        expect(settingsApi.openExternal).toHaveBeenCalledWith(website),
      );
      expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
      expect(
        screen.queryByText(/agentInstall.installed/),
      ).not.toBeInTheDocument();
    },
  );
  it("does not overwrite an installation that appeared before confirmation", async () => {
    mount();
    const open = await row("opencode");
    fireEvent.click(
      within(open).getByRole("button", { name: "agentInstall.install" }),
    );
    detected.opencode = true;
    fireEvent.click(
      await screen.findByRole("button", { name: "agentInstall.confirm" }),
    );
    await waitFor(() =>
      expect(toast.info).toHaveBeenCalledExactlyOnceWith(
        "agentInstall.alreadyInstalled",
      ),
    );
    expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
  });
  it.each(["command", "verification", "presence"])(
    "sanitizes %s failures and does not claim installation success",
    async (mode) => {
      if (mode === "command")
        vi.mocked(settingsApi.runToolLifecycleAction).mockRejectedValue(
          "synthetic-private-installer-output",
        );
      if (mode === "presence")
        vi.mocked(proxyApi.getAgentInstallations)
          .mockResolvedValueOnce({ ...detected })
          .mockRejectedValue("synthetic-private-detection-output");
      mount();
      const open = await row("opencode");
      fireEvent.click(
        within(open).getByRole("button", { name: "agentInstall.install" }),
      );
      fireEvent.click(
        await screen.findByRole("button", { name: "agentInstall.confirm" }),
      );
      const kind = mode === "verification" ? "warning" : "error";
      const outcome =
        mode === "presence"
          ? "checkFailed"
          : mode === "command"
            ? "failed"
            : "unverified";
      await waitFor(() =>
        expect(toast[kind]).toHaveBeenCalledExactlyOnceWith(
          `agentInstall.${outcome}`,
        ),
      );
      expect(toast.success).not.toHaveBeenCalled();
      expect(
        screen.queryByText(/agentInstall.installed/),
      ).not.toBeInTheDocument();
      expect(screen.queryByText(/synthetic-private/)).not.toBeInTheDocument();
      if (mode === "presence")
        expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
    },
  );
  it.each(MANAGED_APP_IDS)(
    "reports an installation or website handoff once for %s",
    async (app) => {
      const cli = [
        "claude",
        "gemini",
        "grokbuild",
        "opencode",
        "openclaw",
        "hermes",
        "pi",
        "qwen",
      ].includes(app);
      vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
        async () => {
          detected[app] = true;
          vi.mocked(settingsApi.getToolVersions).mockImplementation(
            async (tools) => version(tools![0], "1.0.0"),
          );
        },
      );
      mount();
      await openInstallations();
      const agent = await screen.findByRole("group", {
        name: app === "claude" ? "Claude Code" : `apps.${app}`,
      });
      fireEvent.click(
        within(agent).getByRole("button", { name: "agentInstall.install" }),
      );
      fireEvent.click(
        await screen.findByRole("button", {
          name: cli ? "agentInstall.confirm" : "agentInstall.openWebsite",
        }),
      );
      const message = cli
        ? "agentInstall.installed"
        : "agentInstall.websiteOpened";
      await waitFor(() =>
        expect(
          cli ? toast.success : toast.info,
        ).toHaveBeenCalledExactlyOnceWith(message),
      );
      expect(screen.queryByText(message)).toBeNull();
    },
  );
  it("never offers installation while detection is unavailable", async () => {
    vi.mocked(proxyApi.getAgentInstallations).mockRejectedValue(
      "synthetic-private-detection",
    );
    mount();
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    const panel = await openInstallations();
    expect(panel).not.toContainElement(screen.queryByRole("group"));
    expect(
      screen.queryByRole("button", { name: "agentInstall.install" }),
    ).not.toBeInTheDocument();
  });
  it("keeps already installed tools out of the installation flow", async () => {
    detected.hermes = true;
    mount();
    const existing = await screen.findByRole("article", {
      name: "apps.hermes",
    });
    expect(
      within(existing).queryByRole("button", { name: "agentInstall.install" }),
    ).not.toBeInTheDocument();
    expect(
      within(existing).getByRole("switch", { name: "apps.hermes" }),
    ).toBeEnabled();
  });
  it("shares the lifecycle lock with updates throughout consent and installation", async () => {
    detected.gemini = true;
    detected.qwen = true;
    vi.mocked(settingsApi.getToolVersions).mockImplementation(async (tools) =>
      version(tools![0], "1.0.0").map((v) => ({
        ...v,
        latest_version: "1.1.0",
      })),
    );
    let finish!: () => void;
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      async () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    );
    mount();
    const all = await screen.findByRole("button", { name: "agentUpdates.all" });
    const open = await row("opencode");
    fireEvent.click(
      within(open).getByRole("button", { name: "agentInstall.install" }),
    );
    expect(all).toBeDisabled();
    fireEvent.click(
      await screen.findByRole("button", { name: "agentInstall.confirm" }),
    );
    await waitFor(() =>
      expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledOnce(),
    );
    expect(all).toBeDisabled();
    expect(settingsApi.probeToolInstallations).not.toHaveBeenCalled();
    finish();
    await waitFor(() =>
      expect(toast.warning).toHaveBeenCalledExactlyOnceWith(
        "agentInstall.unverified",
      ),
    );
    expect(all).toBeEnabled();
  });
});
