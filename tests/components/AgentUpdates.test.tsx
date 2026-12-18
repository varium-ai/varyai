import {
  act,
  configure,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "i18next";
import { AgentConnectionsPage } from "@/components/agents/AgentConnectionsPage";
import { updatePromptState } from "@/components/agents/updatePrompts";
import { settingsApi } from "@/lib/api/settings";
import { proxyApi } from "@/lib/api/proxy";
import type { AppId } from "@/lib/api";
import type { AgentVersion } from "@/lib/api/settings";
import { agentConnectionsApi } from "@/lib/api/agentConnections";
import App from "@/App";
import { toast } from "sonner";

vi.mock("@/components/providers/RoutingUpstreamsPanel", () => ({
  RoutingUpstreamsPanel: () => <div>Provider fixture</div>,
}));
vi.mock("@/components/routing/RoutingPage", () => ({
  RoutingPage: () => null,
}));
vi.mock("@/components/settings/SettingsPage", () => ({
  SettingsPage: () => null,
}));
vi.mock("@/components/security/SecurityCenterPage", () => ({
  SecurityCenterPage: () => null,
}));
vi.mock("@/components/security/GlobalSecurityToggle", () => ({
  GlobalSecurityToggle: () => null,
}));
vi.mock("@/components/statistics/StatisticsPage", () => ({
  StatisticsPage: () => null,
}));
vi.mock("@/components/FirstRunNoticeDialog", () => ({
  FirstRunNoticeDialog: () => null,
}));
vi.mock("@/components/UpdateBadge", () => ({ UpdateBadge: () => null }));
vi.mock("@/hooks/useUsageCacheBridge", () => ({
  useUsageCacheBridge: () => {},
}));
vi.mock("@/lib/query", () => ({ useSettingsQuery: () => ({ data: null }) }));
vi.mock("@/lib/trayPanel", () => ({
  trayPanelApi: { navigation: async () => null },
}));
vi.mock("@/lib/api/routingUpstreams", () => ({
  routingUpstreamsApi: {
    list: vi.fn(async () => []),
  },
}));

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
    set: vi.fn(async () => {}),
    reapply: vi.fn(async () => {}),
    restart: vi.fn(async () => {}),
    modelVisibility: vi.fn(async () => ({ only: false, ids: [] })),
    setModelVisibility: vi.fn(async () => {}),
  },
}));
vi.mock("@/lib/api/proxy", () => ({
  proxyApi: {
    getAgentInstallations: vi.fn(async () => ({ claude: true, codex: true })),
    getProxyStatus: vi.fn(async () => ({ running: true })),
  },
}));
vi.mock("@/lib/api/settings", () => ({
  settingsApi: {
    getToolVersions: vi.fn(),
    getAgentVersions: vi.fn(),
    probeToolInstallations: vi.fn(),
    runToolLifecycleAction: vi.fn(),
    updateDesktopAgent: vi.fn(),
    getDesktopAgentInstallers: vi.fn(),
    installDesktopAgent: vi.fn(),
    cancelDesktopAgentInstall: vi.fn(),
    cancelToolLifecycleAction: vi.fn(),
    resumeDesktopAgentInstall: vi.fn(),
    openExternal: vi.fn(),
  },
}));
configure({ asyncUtilTimeout: 4000 });

const versions = (name: string, version = "1.0.0") => [
  {
    name,
    version,
    latest_version: "1.1.0",
    error: null,
    installed_but_broken: false,
    env_type: "macos" as const,
    wsl_distro: null,
  },
];
function mount(
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } }),
  onEditingChange = vi.fn(),
  compact = false,
) {
  return render(
    <QueryClientProvider client={client}>
      <AgentConnectionsPage
        onEditingChange={onEditingChange}
        compact={compact}
      />
    </QueryClientProvider>,
  );
}
beforeEach(() => {
  updatePromptState.visible = true;
  vi.resetAllMocks();
  for (const kind of ["success", "info", "warning", "error"] as const) {
    vi.spyOn(toast, kind).mockReturnValue("notice");
  }
  vi.mocked(settingsApi.getToolVersions).mockImplementation(async (tools) =>
    versions(tools![0]),
  );
  vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
    codex: {
      supported: true,
      installed: true,
      version: "26.1000.100",
      latest_version: null,
      source: "desktop",
    },
  });
  vi.mocked(settingsApi.probeToolInstallations).mockImplementation(
    async (tools) =>
      tools.map((tool) => ({
        tool,
        installs: [],
        is_conflict: false,
        needs_confirmation: false,
        command: "synthetic updater",
        anchored: true,
      })),
  );
  vi.mocked(settingsApi.runToolLifecycleAction).mockResolvedValue();
  vi.mocked(settingsApi.updateDesktopAgent).mockResolvedValue();
  vi.mocked(settingsApi.getDesktopAgentInstallers).mockResolvedValue({});
  vi.mocked(settingsApi.installDesktopAgent).mockResolvedValue();
});
describe("Agent versions and updates", () => {
  it("hides the footer update entry and popover while product prompts are disabled", () => {
    updatePromptState.visible = false;
    try {
      render(
        <QueryClientProvider client={new QueryClient()}>
          <App />
        </QueryClientProvider>,
      );
      expect(
        screen.queryByRole("button", { name: "agentUpdates.panel.trigger" }),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByRole("dialog", { name: "agentUpdates.panel.title" }),
      ).not.toBeInTheDocument();
      expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
      expect(settingsApi.updateDesktopAgent).not.toHaveBeenCalled();
    } finally {
      updatePromptState.visible = true;
    }
  });
  it("keeps the existing Hermes display when Desktop is discovered", async () => {
    vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
      hermes: true,
    });
    vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
      hermes: {
        supported: true,
        installed: true,
        version: "0.27.1",
        latest_version: null,
        source: "desktop",
      },
    });
    mount();
    const row = await screen.findByRole("article", { name: "apps.hermes" });
    await waitFor(() =>
      expect(settingsApi.getAgentVersions).toHaveBeenCalled(),
    );
    expect(within(row).queryByText("App 0.27.1")).not.toBeInTheDocument();
    expect(within(row).queryByText("0.27.1")).not.toBeInTheDocument();
    expect(
      within(row).queryByRole("button", { name: "agentUpdates.update" }),
    ).not.toBeInTheDocument();
    expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
  });
  it.each<AppId>(["claude-desktop", "trae"])(
    "offers and verifies desktop updates for %s",
    async (app) => {
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        [app]: true,
      });
      const info: AgentVersion = {
        supported: true,
        installed: true,
        version: "1.0.0",
        latest_version: "1.1.0",
        source: "desktop",
      };
      vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
        [app]: info,
      });
      vi.mocked(settingsApi.updateDesktopAgent).mockImplementation(async () => {
        vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
          [app]: { ...info, version: "1.1.0" },
        });
      });
      mount();
      const row = await screen.findByRole("article", { name: `apps.${app}` });
      const update = await within(row).findByRole("button", {
        name: "agentUpdates.update",
      });
      expect(within(row).getByText("App 1.0.0")).toBeInTheDocument();
      expect(settingsApi.updateDesktopAgent).not.toHaveBeenCalled();
      fireEvent.click(update);
      fireEvent.click(update);
      expect(await within(row).findByText("App 1.1.0")).toBeInTheDocument();
      expect(
        await screen.findByText(/agentUpdates.changed/),
      ).toBeInTheDocument();
      expect(settingsApi.updateDesktopAgent).toHaveBeenCalledExactlyOnceWith(
        app,
        expect.any(Function),
      );
      expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
      expect(settingsApi.probeToolInstallations).not.toHaveBeenCalled();
    },
  );
  it("includes desktop agents and Qwen CLI in mixed batch updates", async () => {
    vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
      qwen: true,
      kimi: true,
      trae: true,
    });
    const info: AgentVersion = {
      supported: true,
      installed: true,
      version: "1.0.0",
      latest_version: "1.1.0",
      source: "desktop",
    };
    vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
      kimi: info,
      trae: info,
    });
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      async () => {
        vi.mocked(settingsApi.getToolVersions).mockResolvedValue(
          versions("qwen", "1.1.0"),
        );
      },
    );
    vi.mocked(settingsApi.updateDesktopAgent).mockImplementation(
      async (app) => {
        if (app === "kimi") throw new Error("synthetic-private-update-error");
        vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
          kimi: info,
          trae: { ...info, version: "1.1.0" },
        });
      },
    );
    mount();
    expect(await screen.findAllByText("App 1.0.0")).toHaveLength(2);
    fireEvent.click(
      await screen.findByRole("button", { name: "agentUpdates.all" }),
    );
    expect(await screen.findByText(/agentUpdates.summary/)).toBeInTheDocument();
    expect(settingsApi.probeToolInstallations).toHaveBeenCalledExactlyOnceWith([
      "qwen",
    ]);
    expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledExactlyOnceWith(
      ["qwen"],
      "update",
    );
    expect(settingsApi.updateDesktopAgent).toHaveBeenCalledTimes(2);
    expect(settingsApi.updateDesktopAgent).toHaveBeenCalledWith(
      "kimi",
      expect.any(Function),
    );
    expect(settingsApi.updateDesktopAgent).toHaveBeenCalledWith(
      "trae",
      expect.any(Function),
    );
    expect(screen.getByText(/agentUpdates.failed/)).toBeInTheDocument();
    expect(
      screen.queryByText(/synthetic-private-update-error/),
    ).not.toBeInTheDocument();
    expect(screen.getByText("App 1.1.0")).toBeInTheDocument();
  });
  it.each([
    ["download", "download"],
    ["checksum", "verification"],
    ["unsupported", "unsupported"],
  ])(
    "explains a desktop update error %s without raw output",
    async (code, reason) => {
      const translate = vi.spyOn(i18n, "t");
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        kimi: true,
      });
      vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
        kimi: {
          supported: true,
          installed: true,
          version: "1.0.0",
          latest_version: "1.1.0",
          source: "desktop",
        },
      });
      vi.mocked(settingsApi.updateDesktopAgent).mockRejectedValue(code);
      mount();
      fireEvent.click(
        await screen.findByRole("button", { name: "agentUpdates.update" }),
      );
      expect(
        await screen.findByText("agentUpdates.failedReason"),
      ).toBeInTheDocument();
      expect(translate).toHaveBeenCalledWith(
        `agentUpdates.failureReasons.${reason}`,
        expect.any(Object),
      );
      translate.mockRestore();
    },
  );
  it.each<AppId>(["claude-desktop", "trae-intl"])(
    "keeps a deferred desktop update local and neutral for %s",
    async (app) => {
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        [app]: true,
      });
      vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
        [app]: {
          supported: true,
          installed: true,
          version: "1.0.0",
          latest_version: "1.1.0",
          source: "desktop",
        },
      });
      vi.mocked(settingsApi.updateDesktopAgent).mockRejectedValue("running");
      mount();
      const row = await screen.findByRole("article", { name: `apps.${app}` });
      fireEvent.click(
        await within(row).findByRole("button", { name: "agentUpdates.update" }),
      );
      expect(
        await within(row).findByText("agentUpdates.waitingForExit"),
      ).toBeInTheDocument();
      expect(document.querySelector(".mp-agent-updates")).toBeNull();
      expect(screen.queryByText(/agentUpdates.failed/)).not.toBeInTheDocument();
      const retry = within(row).getByRole("button", {
        name: "agentUpdates.update",
      });
      expect(retry).toBeEnabled();
      vi.mocked(settingsApi.updateDesktopAgent).mockImplementation(async () => {
        vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
          [app]: {
            supported: true,
            installed: true,
            version: "1.1.0",
            latest_version: "1.1.0",
            source: "desktop",
          },
        });
      });
      fireEvent.click(retry);
      expect(await within(row).findByText("App 1.1.0")).toBeInTheDocument();
      expect(
        within(row).queryByText("agentUpdates.waitingForExit"),
      ).not.toBeInTheDocument();
      expect(
        await screen.findByText(/agentUpdates.changed/),
      ).toBeInTheDocument();
      expect(settingsApi.updateDesktopAgent).toHaveBeenCalledTimes(2);
    },
  );
  it("explains a Homebrew trust block from its classified reason", async () => {
    const translate = vi.spyOn(i18n, "t");
    vi.mocked(settingsApi.runToolLifecycleAction).mockRejectedValue(
      "install_failed:homebrewTrust",
    );
    mount();
    const row = await screen.findByRole("article", { name: "apps.claude" });
    fireEvent.click(
      await within(row).findByRole("button", { name: "agentUpdates.update" }),
    );
    expect(
      await screen.findByText("agentUpdates.failedReason"),
    ).toBeInTheDocument();
    expect(translate).toHaveBeenCalledWith(
      "agentUpdates.failureReasons.homebrewTrust",
      expect.any(Object),
    );
    translate.mockRestore();
  });
  it("retains another app's deferred hint while a CLI update succeeds", async () => {
    vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
      kimi: true,
      qwen: true,
    });
    vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
      kimi: {
        supported: true,
        installed: true,
        version: "1.0.0",
        latest_version: "1.1.0",
        source: "desktop",
      },
    });
    vi.mocked(settingsApi.updateDesktopAgent).mockRejectedValue("running");
    mount();
    const desktop = await screen.findByRole("article", { name: "apps.kimi" });
    fireEvent.click(
      await within(desktop).findByRole("button", {
        name: "agentUpdates.update",
      }),
    );
    expect(
      await within(desktop).findByText("agentUpdates.waitingForExit"),
    ).toBeInTheDocument();
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      async () => {
        vi.mocked(settingsApi.getToolVersions).mockResolvedValue(
          versions("qwen", "1.1.0"),
        );
      },
    );
    const cli = await screen.findByRole("article", { name: "apps.qwen" });
    fireEvent.click(
      await within(cli).findByRole("button", { name: "agentUpdates.update" }),
    );
    await within(cli).findByText("1.1.0");
    expect(
      within(desktop).getByText("agentUpdates.waitingForExit"),
    ).toBeInTheDocument();
    expect(document.querySelector(".mp-agent-updates.failed")).toBeNull();
    expect(screen.queryByText(/agentUpdates.failed/)).not.toBeInTheDocument();
  });
  it("does not reinterpret CLI errors as a deferred desktop update", async () => {
    vi.mocked(settingsApi.runToolLifecycleAction).mockRejectedValue("running");
    mount();
    const row = await screen.findByRole("article", { name: "apps.claude" });
    fireEvent.click(
      await within(row).findByRole("button", { name: "agentUpdates.update" }),
    );
    expect(await screen.findByText("agentUpdates.failed")).toBeInTheDocument();
    expect(
      within(row).queryByText("agentUpdates.waitingForExit"),
    ).not.toBeInTheDocument();
  });
  it.each(["unchanged", "unreadable", "cli"])(
    "does not claim a desktop upgrade succeeded when its version is %s",
    async (state) => {
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        kimi: true,
      });
      const info: AgentVersion = {
        supported: true,
        installed: true,
        version: "1.0.0",
        latest_version: "1.1.0",
        source: "desktop",
      };
      vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({ kimi: info });
      vi.mocked(settingsApi.updateDesktopAgent).mockImplementation(async () => {
        if (state === "unreadable") {
          vi.mocked(settingsApi.getAgentVersions).mockRejectedValue(
            "synthetic-private-probe",
          );
        } else if (state === "cli") {
          vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
            kimi: { ...info, version: "2.0.0", source: "cli" },
          });
        }
      });
      mount();
      fireEvent.click(
        await screen.findByRole("button", { name: "agentUpdates.update" }),
      );
      expect(
        await screen.findByText(/agentUpdates.unverified/),
      ).toBeInTheDocument();
      expect(
        screen.queryByText(/agentUpdates.changed/),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByText(/synthetic-private-probe/),
      ).not.toBeInTheDocument();
    },
  );
  it.each(["ahead", "unknown", "missing", "unsupported", "cli"])(
    "does not offer desktop updates for %s metadata",
    async (state) => {
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        kimi: true,
      });
      vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
        kimi: {
          supported: state !== "unsupported",
          installed: state !== "missing",
          version: state === "ahead" ? "1.2.0" : "1.0.0",
          latest_version: state === "unknown" ? null : "1.1.0",
          source: state === "cli" ? "cli" : "desktop",
        },
      });
      mount();
      const row = await screen.findByRole("article", { name: "apps.kimi" });
      expect(
        await within(row).findByText(
          state === "cli"
            ? "CLI 1.0.0"
            : `App ${state === "ahead" ? "1.2.0" : "1.0.0"}`,
        ),
      ).toBeInTheDocument();
      expect(
        within(row).queryByRole("button", { name: "agentUpdates.update" }),
      ).not.toBeInTheDocument();
    },
  );
  it("shows a CLI-only Kimi version without offering its desktop updater", async () => {
    vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({ kimi: true });
    vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
      kimi: {
        supported: true,
        installed: true,
        version: "2.2.0",
        latest_version: null,
        source: "cli",
      },
    });
    mount();
    const row = await screen.findByRole("article", { name: "apps.kimi" });
    expect(await within(row).findByText("CLI 2.2.0")).toBeInTheDocument();
    expect(within(row).queryByText(/App /)).not.toBeInTheDocument();
    expect(
      within(row).queryByRole("button", { name: "agentUpdates.update" }),
    ).not.toBeInTheDocument();
    expect(settingsApi.updateDesktopAgent).not.toHaveBeenCalled();
  });
  it.each([false, true])(
    "keeps unrelated connections and model changes usable while Pi updates (compact: %s)",
    async (compact) => {
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        pi: true,
        claude: true,
        codex: true,
      });
      vi.mocked(agentConnectionsApi.models).mockResolvedValue([
        { id: "synthetic/shared", name: "Shared model", contextWindow: null },
      ]);
      let finish!: () => void;
      vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
        () =>
          new Promise<void>((resolve) => {
            finish = resolve;
          }),
      );
      mount(undefined, undefined, compact);
      const pi = await screen.findByRole("article", { name: "apps.pi" });
      if (compact) fireEvent.click(pi);
      fireEvent.click(
        await within(pi).findByRole("button", { name: "agentUpdates.update" }),
      );
      await waitFor(() =>
        expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledWith(
          ["pi"],
          "update",
        ),
      );
      expect(within(pi).getByRole("switch")).toBeDisabled();
      expect(
        within(pi).getByRole("button", {
          name: "agentConnections.model apps.pi",
        }),
      ).toBeDisabled();
      const claude = screen.getByRole("article", { name: "apps.claude" });
      if (compact) fireEvent.click(claude);
      const toggle = within(claude).getByRole("switch");
      expect(toggle).toBeEnabled();
      fireEvent.click(toggle);
      await waitFor(() =>
        expect(agentConnectionsApi.set).toHaveBeenCalledWith(
          "claude",
          true,
          "synthetic/shared",
        ),
      );
      await waitFor(() => expect(toggle).toBeEnabled());
      const codex = screen.getByRole("article", { name: "apps.codex" });
      if (compact) fireEvent.click(codex);
      const picker = within(codex).getByRole("button", {
        name: "agentConnections.model apps.codex",
      });
      expect(picker).toBeEnabled();
      fireEvent.click(picker);
      fireEvent.click(
        await screen.findByRole("radio", { name: /Shared model/ }),
      );
      await waitFor(() =>
        expect(agentConnectionsApi.set).toHaveBeenCalledWith(
          "codex",
          true,
          "synthetic/shared",
        ),
      );
      if (!compact) {
        const rescan = screen.getByRole("button", {
          name: "agentConnections.rescan",
        });
        await waitFor(() => expect(rescan).toBeEnabled());
        const probes = vi.mocked(proxyApi.getAgentInstallations).mock.calls
          .length;
        fireEvent.click(rescan);
        await waitFor(() =>
          expect(proxyApi.getAgentInstallations).toHaveBeenCalledTimes(
            probes + 1,
          ),
        );
        expect(within(pi).getByRole("switch")).toBeDisabled();
      }
      expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledOnce();
      await act(async () => finish());
      await screen.findByText(/agentUpdates.unverified/);
    },
  );
  it.each([
    [false, false],
    [true, false],
    [false, true],
    [true, true],
  ])(
    "allows separate update clicks (compact: %s, first executing: %s)",
    async (compact, executing) => {
      const translate = vi.spyOn(i18n, "t");
      let finishProbe!: () => void;
      const finishes = new Map<string, () => void>();
      vi.mocked(settingsApi.probeToolInstallations).mockImplementation(
        async (tools) => {
          if (tools[0] === "claude")
            await new Promise<void>((resolve) => {
              finishProbe = resolve;
            });
          return tools.map((tool) => ({
            tool,
            installs: [],
            is_conflict: false,
            needs_confirmation: false,
            command: "synthetic updater",
            anchored: true,
          }));
        },
      );
      vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
        (tools) =>
          new Promise<void>((resolve) => {
            finishes.set(tools[0], resolve);
          }),
      );
      mount(undefined, undefined, compact);
      const claude = await screen.findByRole("article", {
        name: "apps.claude",
      });
      const codex = await screen.findByRole("article", { name: "apps.codex" });
      if (compact) fireEvent.click(claude);
      fireEvent.click(
        await within(claude).findByRole("button", {
          name: "agentUpdates.update",
        }),
      );
      if (executing) {
        await act(async () => finishProbe());
        await waitFor(() => expect(finishes.has("claude")).toBe(true));
      }
      if (compact) fireEvent.click(codex);
      const second = await within(codex).findByRole("button", {
        name: "agentUpdates.update",
      });
      expect(second).toBeEnabled();
      fireEvent.click(second);
      fireEvent.click(second);
      await waitFor(() => expect(finishes.has("codex")).toBe(true));
      if (!executing) await act(async () => finishProbe());
      await waitFor(() => expect(finishes.has("claude")).toBe(true));
      expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledTimes(2);
      await act(async () => finishes.get("codex")!());
      await waitFor(() =>
        expect(within(codex).getByRole("switch")).toBeEnabled(),
      );
      expect(
        within(claude).getByRole("switch", { hidden: true }),
      ).toBeDisabled();
      expect(
        screen.getByText("agentUpdates.parallelProgress"),
      ).toBeInTheDocument();
      expect(translate).toHaveBeenCalledWith(
        "agentUpdates.parallelProgress",
        expect.objectContaining({ completed: 1, count: 2 }),
      );
      await act(async () => finishes.get("claude")!());
      await screen.findByText(/agentUpdates.summary/);
      expect(
        within(claude).getByRole("switch", { hidden: true }),
      ).toBeEnabled();
      expect(translate).toHaveBeenCalledWith(
        "agentUpdates.summaryCounts.unverified",
        expect.objectContaining({ count: 2 }),
      );
      translate.mockRestore();
    },
  );
  it.each(["cancel", "confirm", "fail"])(
    "keeps another update running when a concurrent preflight ends with %s",
    async (action) => {
      let finish!: () => void;
      vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
        async (tools) => {
          if (tools[0] === "claude")
            await new Promise<void>((resolve) => {
              finish = resolve;
            });
        },
      );
      vi.mocked(settingsApi.probeToolInstallations).mockImplementation(
        async (tools) => {
          if (tools[0] === "codex" && action === "fail")
            throw new Error("synthetic-private-preflight");
          return tools.map((tool) => ({
            tool,
            installs: [],
            is_conflict: false,
            needs_confirmation: tool === "codex",
            command: "synthetic updater",
            anchored: tool !== "codex",
          }));
        },
      );
      mount();
      const claude = await screen.findByRole("article", {
        name: "apps.claude",
      });
      const codex = await screen.findByRole("article", { name: "apps.codex" });
      fireEvent.click(
        await within(claude).findByRole("button", {
          name: "agentUpdates.update",
        }),
      );
      await waitFor(() =>
        expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledOnce(),
      );
      fireEvent.click(
        await within(codex).findByRole("button", {
          name: "agentUpdates.update",
        }),
      );
      if (action === "fail") {
        await waitFor(() =>
          expect(within(codex).getByRole("switch")).toBeEnabled(),
        );
      } else {
        const dialog = await screen.findByRole("dialog");
        fireEvent.click(
          within(dialog).getByRole("button", {
            name:
              action === "cancel" ? "common.cancel" : "agentUpdates.confirm",
          }),
        );
        await waitFor(() =>
          expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
        );
      }
      expect(within(claude).getByRole("switch")).toBeDisabled();
      await waitFor(() =>
        expect(within(codex).getByRole("switch")).toBeEnabled(),
      );
      expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledTimes(
        action === "confirm" ? 2 : 1,
      );
      await act(async () => finish());
      await screen.findByText(
        action === "cancel"
          ? /agentUpdates.unverified/
          : /agentUpdates.summary/,
      );
      if (action === "fail")
        expect(
          screen.getByText(/agentUpdates.preflightFailed/),
        ).toBeInTheDocument();
      expect(within(claude).getByRole("switch")).toBeEnabled();
    },
  );
  it("reserves only the selected tool during preflight and releases it if the check fails", async () => {
    let reject!: (error: Error) => void;
    vi.mocked(settingsApi.probeToolInstallations).mockImplementation(
      () =>
        new Promise((_, fail) => {
          reject = fail;
        }),
    );
    mount();
    const codex = await screen.findByRole("article", { name: "apps.codex" });
    fireEvent.click(
      await within(codex).findByRole("button", { name: "agentUpdates.update" }),
    );
    expect(within(codex).getByRole("switch")).toBeDisabled();
    expect(screen.getByRole("switch", { name: "apps.claude" })).toBeEnabled();
    await act(async () => reject(new Error("synthetic-private-preflight")));
    await screen.findByText(/agentUpdates.preflightFailed/);
    expect(within(codex).getByRole("switch")).toBeEnabled();
    expect(
      screen.queryByText("synthetic-private-preflight"),
    ).not.toBeInTheDocument();
  });
  it("releases each completed tool while other updates in the batch keep running", async () => {
    let finish!: () => void;
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      async (tools) => {
        if (tools[0] === "claude")
          await new Promise<void>((resolve) => {
            finish = resolve;
          });
      },
    );
    mount();
    fireEvent.click(
      await screen.findByRole("button", { name: "agentUpdates.all" }),
    );
    await waitFor(() =>
      expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledTimes(2),
    );
    await waitFor(() =>
      expect(screen.getByRole("switch", { name: "apps.codex" })).toBeEnabled(),
    );
    expect(screen.getByRole("switch", { name: "apps.claude" })).toBeDisabled();
    await act(async () => finish());
    await screen.findByText(/agentUpdates.summary/);
    expect(screen.getByRole("switch", { name: "apps.claude" })).toBeEnabled();
  });
  it("keeps Desktop model visibility, recovery and restart actions available during a CLI update", async () => {
    vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
      pi: true,
      codex: true,
      "claude-desktop": true,
    });
    vi.mocked(agentConnectionsApi.models).mockResolvedValue([
      { id: "synthetic/shared", name: "Shared model", contextWindow: null },
    ]);
    vi.mocked(agentConnectionsApi.list).mockResolvedValue([
      {
        app: "codex",
        enabled: true,
        configured: false,
        recoveryPending: true,
        model: "synthetic/shared",
        restartRequired: false,
      },
      {
        app: "claude-desktop",
        enabled: true,
        configured: true,
        recoveryPending: false,
        model: "synthetic/shared",
        restartRequired: true,
        desktopState: "restart_required",
      },
    ]);
    let finish!: () => void;
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    );
    mount();
    const pi = await screen.findByRole("article", { name: "apps.pi" });
    const desktop = screen.getByRole("article", {
      name: "apps.claude-desktop",
    });
    const modelList = await within(desktop).findByRole("button", {
      name: "agentConnections.model apps.claude-desktop",
    });
    await waitFor(() => expect(modelList).toBeEnabled());
    fireEvent.click(
      await within(pi).findByRole("button", { name: "agentUpdates.update" }),
    );
    await waitFor(() =>
      expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledOnce(),
    );
    expect(modelList).toBeEnabled();
    fireEvent.click(modelList);
    fireEvent.click(
      await screen.findByRole("button", {
        name: "agentConnections.manageVisibleModels",
      }),
    );
    fireEvent.click(
      await screen.findByRole("menuitemcheckbox", { name: /Shared model/ }),
    );
    await waitFor(() =>
      expect(agentConnectionsApi.setModelVisibility).toHaveBeenCalledWith(
        "claude-desktop",
        { only: false, ids: ["synthetic/shared"] },
      ),
    );
    fireEvent.keyDown(
      within(screen.getByRole("dialog")).getByRole("searchbox"),
      { key: "Escape" },
    );
    const codex = screen.getByRole("article", { name: "apps.codex" });
    const reapply = within(codex).getByRole("button", {
      name: "agentConnections.reapply",
    });
    expect(reapply).toBeEnabled();
    fireEvent.click(reapply);
    await waitFor(() =>
      expect(agentConnectionsApi.reapply).toHaveBeenCalledWith("codex"),
    );
    const restart = within(desktop).getByRole("button", {
      name: "agentConnections.restart",
    });
    expect(restart).toBeEnabled();
    fireEvent.click(restart);
    fireEvent.click(
      within(await screen.findByRole("dialog")).getByRole("button", {
        name: "agentConnections.restart",
      }),
    );
    await waitFor(() =>
      expect(agentConnectionsApi.restart).toHaveBeenCalledWith(
        "claude-desktop",
        true,
      ),
    );
    await act(async () => finish());
    await screen.findByText(/agentUpdates.unverified/);
  });
  it("shows the Codex CLI version and updater without its desktop App version or updating on mount", async () => {
    mount();
    const row = await screen.findByRole("article", { name: "apps.codex" });
    expect(await within(row).findByText("CLI 1.0.0")).toBeInTheDocument();
    expect(within(row).queryByText(/App /)).not.toBeInTheDocument();
    expect(
      within(row).getByRole("button", { name: "agentUpdates.update" }),
    ).toBeEnabled();
    expect(
      await screen.findByRole("button", { name: "agentUpdates.all" }),
    ).toBeInTheDocument();
    expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
    expect(settingsApi.probeToolInstallations).not.toHaveBeenCalled();
  });
  it("hides the Codex desktop-only version while retaining other desktop versions", async () => {
    vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
      codex: true,
      "claude-desktop": true,
    });
    vi.mocked(settingsApi.getToolVersions).mockResolvedValue([]);
    vi.mocked(settingsApi.getAgentVersions).mockResolvedValue({
      codex: {
        supported: true,
        installed: true,
        version: "26.1000.100",
        latest_version: null,
        source: "desktop",
      },
      "claude-desktop": {
        supported: true,
        installed: true,
        version: "4.0.0",
        latest_version: null,
        source: "desktop",
      },
    });
    mount();
    const desktopRow = await screen.findByRole("article", {
      name: "apps.claude-desktop",
    });
    expect(
      await within(desktopRow).findByText("App 4.0.0"),
    ).toBeInTheDocument();
    const codexRow = screen.getByRole("article", { name: "apps.codex" });
    expect(within(codexRow).queryByText(/App /)).not.toBeInTheDocument();
    expect(
      within(codexRow).queryByRole("button", { name: "agentUpdates.update" }),
    ).not.toBeInTheDocument();
  });
  it("does not block connections when version probes fail or remain pending", async () => {
    vi.mocked(settingsApi.getToolVersions).mockRejectedValue(
      "synthetic-private-probe",
    );
    vi.mocked(settingsApi.getAgentVersions).mockImplementation(
      () => new Promise(() => {}),
    );
    mount();
    expect(
      await screen.findByRole("switch", { name: "apps.codex" }),
    ).toBeEnabled();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(
      screen.queryByText("synthetic-private-probe"),
    ).not.toBeInTheDocument();
  });
  it("starts updates together, blocks duplicate clicks and verifies each result independently", async () => {
    let finish!: () => void;
    const changed = new Set<string>();
    vi.mocked(settingsApi.getToolVersions).mockImplementation(async (tools) =>
      versions(tools![0], changed.has(tools![0]) ? "1.1.0" : "1.0.0"),
    );
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      async (tools) => {
        if (tools[0] === "claude") {
          await new Promise<void>((resolve) => {
            finish = resolve;
          });
          throw new Error("synthetic-private-upgrade-output");
        }
        changed.add(tools[0]);
      },
    );
    mount();
    const all = await screen.findByRole("button", { name: "agentUpdates.all" });
    fireEvent.click(all);
    fireEvent.click(all);
    await waitFor(() =>
      expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledTimes(2),
    );
    expect(all).toBeDisabled();
    expect(await screen.findByText("CLI 1.1.0")).toBeInTheDocument();
    expect(screen.queryByText(/agentUpdates.summary/)).not.toBeInTheDocument();
    finish();
    expect(settingsApi.runToolLifecycleAction).toHaveBeenNthCalledWith(
      1,
      ["claude"],
      "update",
    );
    expect(settingsApi.runToolLifecycleAction).toHaveBeenNthCalledWith(
      2,
      ["codex"],
      "update",
    );
    expect(await screen.findByText(/agentUpdates.summary/)).toBeInTheDocument();
    expect(screen.getByText("CLI 1.1.0")).toBeInTheDocument();
    expect(screen.getByText(/agentUpdates.changed/)).toBeInTheDocument();
    expect(
      screen.queryByText(/synthetic-private-upgrade-output/),
    ).not.toBeInTheDocument();
  });
  it("shows every active tool and completed counts without locking workspace navigation", async () => {
    const finishes: Array<() => void> = [];
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      () => new Promise<void>((resolve) => finishes.push(resolve)),
    );
    const onEditingChange = vi.fn();
    mount(undefined, onEditingChange);
    fireEvent.click(
      await screen.findByRole("button", { name: "agentUpdates.all" }),
    );
    await waitFor(() => expect(finishes).toHaveLength(2));
    expect(
      screen.getAllByRole("button", { name: "agentUpdates.updating" }),
    ).toHaveLength(2);
    expect(
      screen.getByText("agentUpdates.parallelProgress"),
    ).toBeInTheDocument();
    expect(onEditingChange).toHaveBeenLastCalledWith({
      dirty: false,
      busy: false,
    });
    finishes.forEach((finish) => finish());
    await screen.findByText(/agentUpdates.summary/);
  });
  it("retains running tasks, duplicate guards and results after leaving and returning to the page", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    let finish!: () => void;
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    );
    const first = mount(client);
    const row = await screen.findByRole("article", { name: "apps.codex" });
    fireEvent.click(
      await within(row).findByRole("button", { name: "agentUpdates.update" }),
    );
    await waitFor(() =>
      expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledOnce(),
    );
    first.unmount();
    const second = mount(client);
    const updating = await screen.findByRole("button", {
      name: "agentUpdates.updating",
    });
    expect(updating).toBeDisabled();
    expect(screen.getByRole("switch", { name: "apps.codex" })).toBeDisabled();
    expect(screen.getByRole("switch", { name: "apps.claude" })).toBeEnabled();
    fireEvent.click(updating);
    expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledOnce();
    second.unmount();
    finish();
    await waitFor(() =>
      expect(
        vi.mocked(settingsApi.getToolVersions).mock.calls.length,
      ).toBeGreaterThanOrEqual(3),
    );
    mount(client);
    expect(
      await screen.findByText(/agentUpdates.unverified/),
    ).toBeInTheDocument();
    expect(screen.queryByText(/agentUpdates.summary/)).not.toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "apps.codex" })).toBeEnabled();
  });
  it("keeps workspace update progress and results in the footer popover across navigation", async () => {
    const finishes: Array<() => void> = [];
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      () => new Promise<void>((resolve) => finishes.push(resolve)),
    );
    const workspace = render(
      <QueryClientProvider client={new QueryClient()}>
        <App />
      </QueryClientProvider>,
    );
    fireEvent.click(
      screen.getByRole("button", { name: "agentUpdates.panel.trigger" }),
    );
    const popover = within(
      await screen.findByRole("dialog", { name: "agentUpdates.panel.title" }),
    );
    const updateAll = await popover.findByRole("button", {
      name: "agentUpdates.panel.all",
    });
    await waitFor(() => expect(updateAll).toBeEnabled());
    fireEvent.click(updateAll);
    await waitFor(() => expect(finishes).toHaveLength(2));
    expect(
      popover
        .getAllByRole("status")
        .filter(
          (status) => status.textContent === "agentUpdates.stages.running",
        ),
    ).toHaveLength(2);
    expect(workspace.container.querySelector(".mp-agent-updates")).toBeNull();
    expect(
      workspace.container.querySelector(".mp-agent-version-update"),
    ).toBeNull();
    fireEvent.keyDown(
      screen.getByRole("dialog", { name: "agentUpdates.panel.title" }),
      { key: "Escape" },
    );
    fireEvent.click(
      screen.getByRole("button", { name: "workspaceNav.providers" }),
    );
    expect(await screen.findByText("Provider fixture")).toBeInTheDocument();
    expect(
      screen.queryByTestId("agent-connections-page"),
    ).not.toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "workspaceNav.agents" }),
    );
    await screen.findByTestId("agent-connections-page");
    expect(workspace.container.querySelector(".mp-agent-updates")).toBeNull();
    expect(
      workspace.container.querySelector(".mp-agent-version-update"),
    ).toBeNull();
    fireEvent.click(
      screen.getByRole("button", { name: "agentUpdates.panel.trigger" }),
    );
    const returned = within(
      await screen.findByRole("dialog", { name: "agentUpdates.panel.title" }),
    );
    expect(
      returned
        .getAllByRole("status")
        .filter(
          (status) => status.textContent === "agentUpdates.stages.running",
        ),
    ).toHaveLength(2);
    expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledTimes(2);
    finishes.forEach((finish) => finish());
    await waitFor(() =>
      expect(returned.getAllByText("agentUpdates.unverified")).toHaveLength(2),
    );
    expect(workspace.container.querySelector(".mp-agent-updates")).toBeNull();
  });
  it.each(["missing", "rejected"])(
    "rechecks a temporarily %s CLI version after updating without rerunning the installer",
    async (state) => {
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        hermes: true,
      });
      let updating = false;
      let checks = 0;
      vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
        async () => {
          updating = true;
        },
      );
      vi.mocked(settingsApi.getToolVersions).mockImplementation(async () => {
        if (!updating) return versions("hermes", "0.22.7");
        if (++checks === 1) {
          if (state === "rejected") throw new Error("synthetic-private-probe");
          return [{ ...versions("hermes")[0], version: null }];
        }
        return versions("hermes", "0.23.1");
      });
      mount();
      const row = await screen.findByRole("article", { name: "apps.hermes" });
      fireEvent.click(
        await within(row).findByRole("button", { name: "agentUpdates.update" }),
      );
      expect(
        await screen.findByText(/agentUpdates.changed/, {}, { timeout: 4000 }),
      ).toBeInTheDocument();
      expect(within(row).getByText("0.23.1")).toBeInTheDocument();
      expect(checks).toBe(2);
      expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledOnce();
      expect(
        screen.queryByText(/agentUpdates.unverified/),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByText(/synthetic-private-probe/),
      ).not.toBeInTheDocument();
    },
  );
  it("retries an old Codex version until the new version is observed", async () => {
    let checks = 0;
    let updating = false;
    vi.mocked(settingsApi.getToolVersions).mockImplementation(async (tools) => {
      if (tools?.[0] !== "codex") return versions(tools![0]);
      return versions("codex", updating && ++checks >= 2 ? "1.1.0" : "1.0.0");
    });
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      async () => {
        updating = true;
      },
    );
    mount();
    const row = await screen.findByRole("article", { name: "apps.codex" });
    fireEvent.click(
      await within(row).findByRole("button", { name: "agentUpdates.update" }),
    );
    expect(
      await screen.findByText(/agentUpdates.changed/, {}, { timeout: 4000 }),
    ).toBeInTheDocument();
    expect(checks).toBe(2);
    expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledOnce();
  });

  it("keeps unverified updates neutral and rechecks without installing again", async () => {
    let updated = false;
    vi.mocked(settingsApi.getToolVersions).mockImplementation(async (tools) =>
      versions(tools![0], updated ? "1.1.0" : "1.0.0"),
    );
    mount();
    const row = await screen.findByRole("article", { name: "apps.codex" });
    fireEvent.click(
      await within(row).findByRole("button", { name: "agentUpdates.update" }),
    );
    expect(
      await screen.findByText(/agentUpdates.unverified/, {}, { timeout: 4000 }),
    ).toBeInTheDocument();
    expect(document.querySelector(".mp-agent-updates.failed")).toBeNull();
    updated = true;
    fireEvent.click(
      screen.getByRole("button", { name: "agentUpdates.recheck" }),
    );
    expect(await screen.findByText(/agentUpdates.changed/)).toBeInTheDocument();
    expect(
      screen.queryByText(/agentUpdates.unverified/),
    ).not.toBeInTheDocument();
    expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledOnce();
  });

  it("reconciles an unverified Codex result after a later version refresh", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    mount(client);
    const row = await screen.findByRole("article", { name: "apps.codex" });
    fireEvent.click(
      await within(row).findByRole("button", { name: "agentUpdates.update" }),
    );
    await screen.findByText(/agentUpdates.unverified/);
    act(() => {
      client.setQueryData(
        ["agent-cli-version", "codex"],
        versions("codex", "1.1.0")[0],
      );
    });
    expect(await screen.findByText(/agentUpdates.changed/)).toBeInTheDocument();
    expect(
      screen.queryByText(/agentUpdates.unverified/),
    ).not.toBeInTheDocument();
    expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledOnce();
  });

  it.each(["unchanged", "unreadable"])(
    "does not report an %s version as a successful upgrade",
    async (state) => {
      let checks = 0;
      if (state === "unreadable")
        vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
          async () => {
            vi.mocked(settingsApi.getToolVersions).mockImplementation(
              async () => {
                checks++;
                throw new Error("synthetic-private-version-output");
              },
            );
          },
        );
      mount();
      const row = await screen.findByRole("article", { name: "apps.codex" });
      fireEvent.click(
        await within(row).findByRole("button", { name: "agentUpdates.update" }),
      );
      expect(
        await screen.findByText(
          /agentUpdates.unverified/,
          {},
          { timeout: 4000 },
        ),
      ).toBeInTheDocument();
      expect(
        screen.queryByText(/agentUpdates.changed/),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByText(/synthetic-private-version-output/),
      ).not.toBeInTheDocument();
      expect(within(row).getByRole("switch")).toBeEnabled();
      if (state === "unreadable") expect(checks).toBe(3);
    },
  );
  it("does not offer updates when the installed version is already ahead", async () => {
    vi.mocked(settingsApi.getToolVersions).mockImplementation(async (tools) =>
      versions(tools![0], "1.2.0"),
    );
    mount();
    expect(await screen.findByText("CLI 1.2.0")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "agentUpdates.update" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "agentUpdates.all" }),
    ).not.toBeInTheDocument();
  });
  it("requires confirmation for multiple or unanchored installations and allows cancel without updating", async () => {
    vi.mocked(settingsApi.probeToolInstallations).mockResolvedValue([
      {
        tool: "codex",
        installs: [],
        is_conflict: true,
        needs_confirmation: true,
        command: "synthetic-private-command-not-for-display",
        anchored: false,
      },
    ]);
    mount();
    const row = await screen.findByRole("article", { name: "apps.codex" });
    fireEvent.click(
      await within(row).findByRole("button", { name: "agentUpdates.update" }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
    expect(
      screen.queryByText(/synthetic-private-command-not-for-display/),
    ).not.toBeInTheDocument();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.cancel" }),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(within(row).getByRole("switch")).toBeEnabled();
    expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
    fireEvent.click(
      within(row).getByRole("button", { name: "agentUpdates.update" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "agentUpdates.confirm" }),
    );
    await waitFor(() =>
      expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledOnce(),
    );
  });
  it("does not upgrade if preflight fails", async () => {
    vi.mocked(settingsApi.probeToolInstallations).mockRejectedValue(
      "synthetic-private-preflight",
    );
    mount();
    const row = await screen.findByRole("article", { name: "apps.codex" });
    fireEvent.click(
      await within(row).findByRole("button", { name: "agentUpdates.update" }),
    );
    expect(
      await screen.findByText(/agentUpdates.preflightFailed/),
    ).toBeInTheDocument();
    expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
  });

  it.each(["windows", "macos", "linux", "wsl"] as const)(
    "repairs a broken Codex npm entry on %s only after confirmation",
    async (env_type) => {
      let repaired = false;
      vi.mocked(settingsApi.getToolVersions).mockImplementation(
        async (tools) => {
          const tool = tools![0];
          return tool === "codex" && !repaired
            ? [
                {
                  ...versions(tool)[0],
                  version: null,
                  env_type,
                  installed_but_broken: true,
                  codex_missing_platform_package: true,
                },
              ]
            : versions(tool);
        },
      );
      vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
        async () => {
          repaired = true;
        },
      );
      mount();
      const row = await screen.findByRole("article", { name: "apps.codex" });
      const repair = await within(row).findByRole("button", {
        name: "agentInstall.repair",
      });
      fireEvent.click(repair);
      expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
      fireEvent.click(
        await screen.findByRole("button", { name: "agentInstall.repairNow" }),
      );
      await waitFor(() =>
        expect(toast.success).toHaveBeenCalledExactlyOnceWith(
          "agentInstall.repaired",
        ),
      );
      expect(settingsApi.runToolLifecycleAction).toHaveBeenCalledWith(
        ["codex"],
        "repair",
      );
      expect(
        within(row).queryByRole("button", { name: "agentInstall.repair" }),
      ).not.toBeInTheDocument();
    },
  );

  it("does not show an install button for installed Codex when only the CLI is missing", async () => {
    let settled = false;
    vi.mocked(settingsApi.getToolVersions).mockImplementation(async (tools) => {
      const tool = tools![0];
      const result =
        tool === "codex"
          ? [{ ...versions(tool)[0], version: null, codex_cli_not_found: true }]
          : versions(tool);
      if (tool === "codex") settled = true;
      return result;
    });
    mount();
    const row = await screen.findByRole("article", { name: "apps.codex" });
    await waitFor(() => {
      expect(settingsApi.getToolVersions).toHaveBeenCalledWith(["codex"]);
      expect(settled).toBe(true);
    });
    await act(async () => {});
    expect(
      within(row).queryByRole("button", { name: "agentInstall.install" }),
    ).not.toBeInTheDocument();
    expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
  });

  it("opens Codex's official website when installing from the Not Installed tab", async () => {
    vi.mocked(settingsApi.openExternal).mockResolvedValue(undefined);
    vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
      claude: true,
      codex: false,
    });
    mount();
    const notInstalledTab = await screen.findByRole("tab", {
      name: /agentConnections\.directory\.notInstalled/,
    });
    fireEvent.mouseDown(notInstalledTab);
    fireEvent.click(notInstalledTab);
    const row = await screen.findByRole("group", { name: "apps.codex" });
    fireEvent.click(
      await within(row).findByRole("button", { name: "agentInstall.install" }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText("agentInstall.websiteHint"),
    ).toBeInTheDocument();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "agentInstall.openWebsite" }),
    );
    await waitFor(() =>
      expect(settingsApi.openExternal).toHaveBeenCalledWith(
        "https://openai.com/chatgpt/download",
      ),
    );
    await waitFor(() =>
      expect(toast.info).toHaveBeenCalledExactlyOnceWith(
        "agentInstall.websiteOpened",
      ),
    );
    expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
  });

  it("does not report a failed Codex repair as successful when another copy is runnable", async () => {
    vi.mocked(settingsApi.getToolVersions).mockImplementation(async (tools) => {
      const tool = tools![0];
      return tool === "codex"
        ? [
            {
              ...versions(tool)[0],
              version: null,
              installed_but_broken: true,
              codex_missing_platform_package: true,
            },
          ]
        : versions(tool);
    });
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      async () => {
        vi.mocked(settingsApi.getToolVersions).mockResolvedValue(
          versions("codex"),
        );
        throw "codex_cli_unverified";
      },
    );
    mount();
    const row = await screen.findByRole("article", { name: "apps.codex" });
    fireEvent.click(
      await within(row).findByRole("button", { name: "agentInstall.repair" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "agentInstall.repairNow" }),
    );
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledExactlyOnceWith(
        "agentInstall.repairFailed",
      ),
    );
    expect(screen.queryByText("agentInstall.repaired")).not.toBeInTheDocument();
  });

  it("shows a dedicated message when CLI installation fails due to missing Node/npm", async () => {
    vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
      claude: false,
      codex: true,
    });
    vi.mocked(settingsApi.runToolLifecycleAction).mockRejectedValue(
      "missing_node_npm",
    );
    mount();
    const notInstalledTab = await screen.findByRole("tab", {
      name: /agentConnections\.directory\.notInstalled/,
    });
    fireEvent.mouseDown(notInstalledTab);
    fireEvent.click(notInstalledTab);
    const row = await screen.findByRole("group", { name: "Claude Code" });
    fireEvent.click(
      await within(row).findByRole("button", { name: "agentInstall.install" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "agentInstall.confirm" }),
    );
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledExactlyOnceWith(
        "agentInstall.missingNode",
      ),
    );
    expect(screen.queryByText("agentInstall.missingNode")).toBeNull();
  });

  it.each(
    (["macos", "windows", "wsl"] as const).flatMap((envType) =>
      [false, true].map((compact) => ({ envType, compact })),
    ),
  )(
    "opens the Hermes website instead of installing on $envType, compact=$compact",
    async ({ envType, compact }) => {
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        hermes: false,
        claude: true,
      });
      vi.mocked(settingsApi.getToolVersions).mockImplementation(async (tools) =>
        versions(tools![0]).map((entry) => ({ ...entry, env_type: envType })),
      );
      vi.mocked(settingsApi.openExternal).mockResolvedValue(undefined);
      mount(undefined, undefined, compact);
      if (compact) {
        fireEvent.click(await screen.findByText("agentConnections.moreTools"));
      } else {
        const tab = await screen.findByRole("tab", {
          name: /agentConnections\.directory\.notInstalled/,
        });
        fireEvent.mouseDown(tab);
        fireEvent.click(tab);
      }
      const row = await screen.findByRole("group", { name: "apps.hermes" });
      fireEvent.click(
        within(row).getByRole("button", { name: "agentInstall.install" }),
      );
      const dialog = await screen.findByRole("dialog");
      expect(
        within(dialog).getByText("agentInstall.websiteHint"),
      ).toBeInTheDocument();
      expect(
        within(dialog).queryByText("agentInstall.consent"),
      ).not.toBeInTheDocument();
      fireEvent.click(
        within(dialog).getByRole("button", {
          name: "agentInstall.openWebsite",
        }),
      );
      await waitFor(() =>
        expect(settingsApi.openExternal).toHaveBeenCalledWith(
          "https://hermesagent.com/",
        ),
      );
      await waitFor(() =>
        expect(toast.info).toHaveBeenCalledWith("agentInstall.websiteOpened"),
      );
      expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
      expect(settingsApi.installDesktopAgent).not.toHaveBeenCalled();
    },
  );

  it.each(["cancel", "failure"] as const)(
    "handles Hermes website %s without installing",
    async (outcome) => {
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        hermes: false,
        claude: true,
      });
      vi.mocked(settingsApi.openExternal).mockRejectedValue(
        "synthetic-open-failure",
      );
      mount();
      const tab = await screen.findByRole("tab", {
        name: /agentConnections\.directory\.notInstalled/,
      });
      fireEvent.mouseDown(tab);
      fireEvent.click(tab);
      const row = await screen.findByRole("group", { name: "apps.hermes" });
      fireEvent.click(
        within(row).getByRole("button", { name: "agentInstall.install" }),
      );
      const dialog = await screen.findByRole("dialog");
      fireEvent.click(
        within(dialog).getByRole("button", {
          name:
            outcome === "cancel" ? "common.cancel" : "agentInstall.openWebsite",
        }),
      );
      if (outcome === "cancel")
        expect(settingsApi.openExternal).not.toHaveBeenCalled();
      else
        await waitFor(() =>
          expect(toast.error).toHaveBeenCalledWith("agentInstall.failed"),
        );
      await waitFor(() =>
        expect(
          within(row).getByRole("button", { name: "agentInstall.install" }),
        ).toBeEnabled(),
      );
      expect(settingsApi.runToolLifecycleAction).not.toHaveBeenCalled();
    },
  );

  it("stops a running CLI installation and reports the stop", async () => {
    vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
      claude: false,
      codex: true,
    });
    let rejectInstall!: (reason?: unknown) => void;
    vi.mocked(settingsApi.runToolLifecycleAction).mockImplementation(
      () =>
        new Promise<void>((_resolve, reject) => {
          rejectInstall = reject;
        }),
    );
    vi.mocked(settingsApi.cancelToolLifecycleAction)
      .mockRejectedValueOnce("synthetic-private-stop-error")
      .mockResolvedValue(true);
    mount();
    const tab = await screen.findByRole("tab", {
      name: /agentConnections\.directory\.notInstalled/,
    });
    fireEvent.mouseDown(tab);
    fireEvent.click(tab);
    const row = within(
      await screen.findByRole("group", { name: "Claude Code" }),
    );
    fireEvent.click(
      await row.findByRole("button", { name: "agentInstall.install" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "agentInstall.confirm" }),
    );
    expect(row.getByText("agentInstall.installing")).toBeInTheDocument();

    fireEvent.click(
      await row.findByRole("button", { name: "agentInstall.stopInstall" }),
    );
    await waitFor(() =>
      expect(
        row.getByRole("button", { name: "agentInstall.stopInstall" }),
      ).toBeEnabled(),
    );
    expect(screen.queryByText(/synthetic-private-stop-error/)).toBeNull();

    fireEvent.click(
      row.getByRole("button", { name: "agentInstall.stopInstall" }),
    );
    expect(vi.mocked(settingsApi.cancelToolLifecycleAction).mock.calls).toEqual(
      [[["claude"]], [["claude"]]],
    );
    expect(row.getByText("agentInstall.stopping")).toBeInTheDocument();

    await act(async () => rejectInstall("cancelled"));
    expect(
      await row.findByRole("button", { name: "agentInstall.install" }),
    ).toBeInTheDocument();
    expect(toast.info).toHaveBeenCalledExactlyOnceWith(
      "agentInstall.cancelled",
    );
  });

  it("reports a classified CLI installation failure without echoing installer output", async () => {
    vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
      claude: false,
      codex: true,
    });
    vi.mocked(settingsApi.runToolLifecycleAction).mockRejectedValue(
      "install_failed:permissions",
    );
    const translate = vi.spyOn(i18n, "t");
    mount();
    const tab = await screen.findByRole("tab", {
      name: /agentConnections\.directory\.notInstalled/,
    });
    fireEvent.mouseDown(tab);
    fireEvent.click(tab);
    const row = within(
      await screen.findByRole("group", { name: "Claude Code" }),
    );
    fireEvent.click(
      await row.findByRole("button", { name: "agentInstall.install" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "agentInstall.confirm" }),
    );
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledExactlyOnceWith(
        "agentInstall.failedReason",
      ),
    );
    expect(translate).toHaveBeenCalledWith(
      "agentInstall.failureReasons.permissions",
      expect.any(Object),
    );
    translate.mockRestore();
  });
  it.each<AppId>(["claude-desktop", "codex"])(
    "installs %s desktop package directly with progress and refreshes status",
    async (app) => {
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        claude: true,
        [app]: false,
      });
      vi.mocked(settingsApi.getDesktopAgentInstallers).mockResolvedValue({
        [app]: {
          app,
          version: app === "codex" ? "26.1123.101703" : "18.19841.1",
          sizeBytes: 410 * 1024 * 1024,
          format: "dmg",
        },
      });
      vi.mocked(settingsApi.installDesktopAgent).mockImplementation(
        async (_app, onProgress) => {
          onProgress({
            stage: "downloading",
            downloadedBytes: 205 * 1024 * 1024,
            totalBytes: 410 * 1024 * 1024,
          });
          onProgress({
            stage: "verifying",
            downloadedBytes: 410 * 1024 * 1024,
            totalBytes: 410 * 1024 * 1024,
          });
          vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
            claude: true,
            [app]: true,
          });
        },
      );

      mount();
      const notInstalledTab = await screen.findByRole("tab", {
        name: /agentConnections\.directory\.notInstalled/,
      });
      fireEvent.mouseDown(notInstalledTab);
      fireEvent.click(notInstalledTab);

      const row = await screen.findByRole("group", { name: `apps.${app}` });
      await waitFor(() =>
        expect(
          within(row).getByRole("button", { name: "agentInstall.install" }),
        ).toHaveAttribute("title", "agentInstall.desktopHint"),
      );
      fireEvent.click(
        within(row).getByRole("button", { name: "agentInstall.install" }),
      );
      const dialog = await screen.findByRole("dialog");
      expect(
        within(dialog).getByText("agentInstall.desktopConsent"),
      ).toBeInTheDocument();
      expect(
        within(dialog).getByRole("button", {
          name: "agentInstall.openWebsite",
        }),
      ).toBeInTheDocument();
      fireEvent.click(
        within(dialog).getByRole("button", {
          name: "agentInstall.installDesktop",
        }),
      );
      await waitFor(() =>
        expect(toast.success).toHaveBeenCalledExactlyOnceWith(
          "agentInstall.desktopInstalled",
        ),
      );
      expect(screen.queryByText("agentInstall.desktopInstalled")).toBeNull();
      expect(settingsApi.installDesktopAgent).toHaveBeenCalledWith(
        app,
        expect.any(Function),
      );
      expect(settingsApi.openExternal).not.toHaveBeenCalled();
    },
  );

  it.each<AppId>(["claude-desktop", "codex"])(
    "stops %s before the first byte without interrupting the other download",
    async (first) => {
      const second = first === "codex" ? "claude-desktop" : "codex";
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        [first]: false,
        [second]: false,
      });
      vi.mocked(settingsApi.getDesktopAgentInstallers).mockResolvedValue(
        Object.fromEntries(
          [first, second].map((app) => [
            app,
            { app, version: "1.0", sizeBytes: 100, format: "dmg" },
          ]),
        ),
      );
      type Progress = Parameters<typeof settingsApi.installDesktopAgent>[1];
      const tasks = new Map<
        AppId,
        { progress: Progress; stop: () => void; finish: () => void }
      >();
      vi.mocked(settingsApi.installDesktopAgent).mockImplementation(
        (app, progress) =>
          new Promise<void>((finish, reject) => {
            tasks.set(app, {
              progress,
              stop: () => reject("cancelled"),
              finish,
            });
            progress({
              stage: "downloading",
              downloadedBytes: app === first ? 0 : 50,
              totalBytes: 100,
            });
          }),
      );
      vi.mocked(settingsApi.cancelDesktopAgentInstall)
        .mockRejectedValueOnce("synthetic-private-stop-error")
        .mockResolvedValue(true);
      const client = new QueryClient({
        defaultOptions: { queries: { retry: false } },
      });
      const page = mount(client);
      const openDirectory = async () => {
        const tab = await screen.findByRole("tab", {
          name: /directory.notInstalled/,
        });
        fireEvent.mouseDown(tab);
        fireEvent.click(tab);
      };
      await openDirectory();
      const start = async (app: AppId) => {
        const row = await screen.findByRole("group", { name: `apps.${app}` });
        fireEvent.click(
          await within(row).findByRole("button", {
            name: "agentInstall.install",
          }),
        );
        fireEvent.click(
          await screen.findByRole("button", {
            name: "agentInstall.installDesktop",
          }),
        );
        return within(row);
      };
      await start(first);
      await start(second);
      page.unmount();
      const returned = mount(client);
      await openDirectory();
      const a = within(
        await screen.findByRole("group", { name: `apps.${first}` }),
      );
      const b = within(
        await screen.findByRole("group", { name: `apps.${second}` }),
      );
      expect(await a.findByText(/0 B \/ 100 B · 0 B\/s/)).toBeInTheDocument();
      expect(await b.findByText(/50 B \/ 100 B · 0 B\/s/)).toBeInTheDocument();
      act(() =>
        tasks.get(second)!.progress({
          stage: "interrupted",
          downloadedBytes: 50,
          totalBytes: 100,
        }),
      );
      expect(b.getByText(/50 B \/ 100 B/)).not.toHaveTextContent("/s");
      expect(a.queryByText("agentInstall.resumeDownload")).toBeNull();
      vi.mocked(settingsApi.resumeDesktopAgentInstall)
        .mockRejectedValueOnce("unavailable")
        .mockResolvedValue(true);
      fireEvent.click(
        await b.findByRole("button", { name: "agentInstall.resumeDownload" }),
      );
      await waitFor(() =>
        expect(
          b.getByRole("button", { name: "agentInstall.resumeDownload" }),
        ).toBeEnabled(),
      );
      fireEvent.click(
        b.getByRole("button", { name: "agentInstall.resumeDownload" }),
      );
      expect(settingsApi.resumeDesktopAgentInstall).toHaveBeenCalledTimes(2);
      expect(settingsApi.resumeDesktopAgentInstall).toHaveBeenLastCalledWith(
        second,
      );
      expect(settingsApi.installDesktopAgent).toHaveBeenCalledTimes(2);
      act(() =>
        tasks.get(second)!.progress({
          stage: "downloading",
          downloadedBytes: 50,
          totalBytes: 100,
        }),
      );
      expect(b.queryByText("agentInstall.resumeDownload")).toBeNull();
      fireEvent.click(
        a.getByRole("button", { name: "agentInstall.stopDownload" }),
      );
      const retryStop = await a.findByRole("button", {
        name: "agentInstall.stopDownload",
      });
      expect(screen.queryByText(/synthetic-private-stop-error/)).toBeNull();
      fireEvent.click(retryStop);
      expect(
        vi.mocked(settingsApi.cancelDesktopAgentInstall).mock.calls,
      ).toEqual([[first], [first]]);
      expect(a.getByText("agentInstall.stopping")).toBeInTheDocument();
      const notice = vi.spyOn(toast, "info").mockReturnValue("stopped");
      const stale = tasks.get(first)!;
      await act(async () => stale.stop());
      expect(notice).toHaveBeenCalledExactlyOnceWith("agentInstall.cancelled");
      expect(screen.queryByText("agentInstall.cancelled")).toBeNull();
      notice.mockRestore();
      expect(b.getByText(/50 B \/ 100 B/)).toBeInTheDocument();
      await start(first);
      await a.findByRole("button", { name: "agentInstall.stopDownload" });
      act(() =>
        stale.progress({
          stage: "installing",
          downloadedBytes: 100,
          totalBytes: 100,
        }),
      );
      expect(
        a.getByRole("button", { name: "agentInstall.stopDownload" }),
      ).toBeEnabled();
      act(() =>
        tasks.get(second)!.progress({
          stage: "verifying",
          downloadedBytes: 100,
          totalBytes: 100,
        }),
      );
      expect(
        b.queryByRole("button", { name: "agentInstall.stopDownload" }),
      ).toBeNull();
      returned.unmount();
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        [first]: true,
        [second]: true,
      });
      const translate = vi.spyOn(i18n, "t");
      await act(async () => {
        tasks.get(first)!.finish();
        tasks.get(second)!.finish();
      });
      expect(settingsApi.installDesktopAgent).toHaveBeenCalledTimes(3);
      for (const app of [first, second]) {
        expect(translate).toHaveBeenCalledWith(
          "agentInstall.desktopInstalled",
          expect.objectContaining({ app: `apps.${app}` }),
        );
      }
      translate.mockRestore();
      expect(toast.success).toHaveBeenCalledTimes(2);
      mount(client);
      await screen.findByRole("article", { name: `apps.${first}` });
      expect(toast.success).toHaveBeenCalledTimes(2);
      expect(screen.queryByText("agentInstall.desktopInstalled")).toBeNull();
    },
  );

  it("allows opening the official website from the desktop install dialog", async () => {
    vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
      claude: true,
      "claude-desktop": false,
    });
    vi.mocked(settingsApi.getDesktopAgentInstallers).mockResolvedValue({
      "claude-desktop": {
        app: "claude-desktop",
        version: "18.19841.1",
        sizeBytes: 410 * 1024 * 1024,
        format: "dmg",
      },
    });
    vi.mocked(settingsApi.openExternal).mockResolvedValue(undefined);
    mount();
    const notInstalledTab = await screen.findByRole("tab", {
      name: /agentConnections\.directory\.notInstalled/,
    });
    fireEvent.mouseDown(notInstalledTab);
    fireEvent.click(notInstalledTab);
    const row = await screen.findByRole("group", {
      name: "apps.claude-desktop",
    });
    await waitFor(() =>
      expect(
        within(row).getByRole("button", { name: "agentInstall.install" }),
      ).toHaveAttribute("title", "agentInstall.desktopHint"),
    );
    fireEvent.click(
      within(row).getByRole("button", { name: "agentInstall.install" }),
    );
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(
      within(dialog).getByRole("button", { name: "agentInstall.openWebsite" }),
    );
    await waitFor(() =>
      expect(settingsApi.openExternal).toHaveBeenCalledWith(
        "https://claude.ai/download",
      ),
    );
    expect(settingsApi.installDesktopAgent).not.toHaveBeenCalled();
    await waitFor(() =>
      expect(toast.info).toHaveBeenCalledExactlyOnceWith(
        "agentInstall.websiteOpened",
      ),
    );
  });

  it.each([
    ["download", "download"],
    ["checksum", "verification"],
    ["signature", "verification"],
    ["archive", "archive"],
    ["install", "install"],
  ])(
    "maps desktop install failure %s to sanitized reason %s",
    async (code, expectedReason) => {
      const translate = vi.spyOn(i18n, "t");
      vi.mocked(proxyApi.getAgentInstallations).mockResolvedValue({
        claude: true,
        "claude-desktop": false,
      });
      vi.mocked(settingsApi.getDesktopAgentInstallers).mockResolvedValue({
        "claude-desktop": {
          app: "claude-desktop",
          version: "18.19841.1",
          sizeBytes: 410 * 1024 * 1024,
          format: "dmg",
        },
      });
      vi.mocked(settingsApi.installDesktopAgent).mockRejectedValue(code);
      mount();
      const notInstalledTab = await screen.findByRole("tab", {
        name: /agentConnections\.directory\.notInstalled/,
      });
      fireEvent.mouseDown(notInstalledTab);
      fireEvent.click(notInstalledTab);
      const row = await screen.findByRole("group", {
        name: "apps.claude-desktop",
      });
      await waitFor(() =>
        expect(
          within(row).getByRole("button", { name: "agentInstall.install" }),
        ).toHaveAttribute("title", "agentInstall.desktopHint"),
      );
      fireEvent.click(
        within(row).getByRole("button", { name: "agentInstall.install" }),
      );
      fireEvent.click(
        await screen.findByRole("button", {
          name: "agentInstall.installDesktop",
        }),
      );
      await waitFor(() =>
        expect(toast.error).toHaveBeenCalledExactlyOnceWith(
          "agentInstall.failedReason",
        ),
      );
      expect(translate).toHaveBeenCalledWith(
        `agentInstall.failureReasons.${expectedReason}`,
        expect.any(Object),
      );
      translate.mockRestore();
    },
  );
});
