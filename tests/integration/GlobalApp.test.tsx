import {
  act,
  render,
  screen,
  fireEvent,
  within,
  waitFor,
} from "@testing-library/react";
import { createInstance } from "i18next";
import { I18nextProvider, initReactI18next } from "react-i18next";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import App from "@/App";
import { historyAccessApi, sessionsApi } from "@/lib/api/sessions";
import { profilesApi } from "@/lib/api/profiles";
import { resetProviderState, setSettings } from "../msw/state";
import { emitTauriEvent } from "../msw/tauriMocks";
vi.mock("@/lib/api/profiles", () => ({
  profilesApi: { list: vi.fn(), captureBundle: vi.fn() },
}));
vi.mock("@/lib/api/agentConnections", () => ({
  agentConnectionsApi: {
    list: async () => [
      { app: "codex", enabled: true },
      { app: "kimi", enabled: true },
      { app: "claude", enabled: false },
    ],
  },
}));
vi.mock("@/components/agents/AgentConnectionsPage", () => ({
  AgentConnectionsPage: () => <div data-testid="agents" />,
}));
vi.mock("@/components/providers/RoutingUpstreamsPanel", () => ({
  RoutingUpstreamsPanel: ({
    onEditingChange,
    startAdding,
  }: {
    onEditingChange?: (state: { dirty: boolean; busy: boolean }) => void;
    startAdding?: boolean;
  }) => (
    <div data-testid="global-providers" data-start-adding={startAdding}>
      <button onClick={() => onEditingChange?.({ dirty: true, busy: false })}>
        Edit fixture draft
      </button>
    </div>
  ),
}));
vi.mock("@/components/routing/RoutingPage", () => ({
  RoutingPage: ({ onAddProvider }: { onAddProvider?: () => void }) => (
    <div data-testid="global-routes">
      <button onClick={onAddProvider}>Add provider from routing</button>
    </div>
  ),
}));
vi.mock("@/components/settings/SettingsPage", () => ({
  SettingsPage: () => <div data-testid="preferences" />,
}));
vi.mock("@/components/security/SecurityCenterPage", () => ({
  SecurityCenterPage: () => <div data-testid="security" />,
}));
vi.mock("@/components/statistics/StatisticsPage", () => ({
  StatisticsPage: () => <div data-testid="stats" />,
}));
vi.mock("@/components/FirstRunNoticeDialog", () => ({
  FirstRunNoticeDialog: () => null,
}));
vi.mock("@/components/UpdateBadge", () => ({ UpdateBadge: () => null }));
vi.mock("@/components/security/SecurityAuditToggle", () => ({
  SecurityAuditToggle: () => null,
}));
vi.mock("@/hooks/useUsageCacheBridge", () => ({
  useUsageCacheBridge: () => {},
}));
describe("Global application shell", () => {
  beforeEach(() => {
    HTMLElement.prototype.scrollIntoView = vi.fn();
    resetProviderState();
    setSettings({ showProfileSwitcher: true });
    vi.mocked(profilesApi.list).mockResolvedValue({
      profiles: [],
      currentIds: { claude: null, claudeDesktop: null, codex: null },
      agents: ["codex", "kimi"].map((app) => ({
        app,
        available: true,
        provider: true,
        mcp: false,
        skills: false,
        instructions: false,
        reason: null,
      })),
    } as never);
    vi.mocked(profilesApi.captureBundle)
      .mockReset()
      .mockResolvedValue({} as never);
  });
  it("adds only history before Statistics and opens read permissions without scanning", async () => {
    const probe = vi.spyOn(historyAccessApi, "list").mockResolvedValue([]);
    const scan = vi.spyOn(sessionsApi, "list");
    try {
      render(
        <QueryClientProvider client={new QueryClient()}>
          <App />
        </QueryClientProvider>,
      );
      const buttons = within(screen.getByRole("navigation")).getAllByRole(
        "button",
      );
      expect(
        buttons.map((button) => button.getAttribute("aria-label")),
      ).toEqual(
        [
          "agents",
          "routing",
          "providers",
          "sessions",
          "stats",
          "security",
          "settings",
        ].map((id) => `workspaceNav.${id}`),
      );
      expect(probe).not.toHaveBeenCalled();
      fireEvent.click(buttons[3]);
      expect(
        await screen.findByRole("heading", { name: "workspaceNav.sessions" }),
      ).toBeInTheDocument();
      expect(screen.getByRole("main")).toHaveClass("overflow-hidden");
      expect(buttons[3]).toHaveAttribute("aria-current", "page");
      expect(probe).toHaveBeenCalledTimes(1);
      expect(scan).not.toHaveBeenCalled();
    } finally {
      probe.mockRestore();
      scan.mockRestore();
    }
  });
  it("updates the layout language immediately while keeping the selected page", async () => {
    const i18n = createInstance();
    await i18n.use(initReactI18next).init({
      lng: "zh",
      resources: Object.fromEntries(
        ["zh", "en", "ja", "zh-TW"].map((language) => [
          language,
          { translation: {} },
        ]),
      ),
    });
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <I18nextProvider i18n={i18n}>
        <QueryClientProvider client={client}>
          <App />
        </QueryClientProvider>
      </I18nextProvider>,
    );
    await waitFor(() =>
      expect(client.getQueryState(["settings"])?.status).toBe("success"),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "workspaceNav.routing" }),
    );
    for (const language of ["en", "zh-TW", "ja", "zh"]) {
      await act(async () => {
        await i18n.changeLanguage(language);
      });
      expect(screen.getByTestId("global-workspace")).toHaveAttribute(
        "lang",
        language,
      );
      expect(screen.getByTestId("global-routes")).toBeInTheDocument();
      expect(
        screen.getByRole("button", { name: "workspaceNav.routing" }),
      ).toHaveAttribute("aria-current", "page");
    }
  });
  it("creates a multi-agent profile from the sidebar footer using connected agents", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <QueryClientProvider client={client}>
        <App />
      </QueryClientProvider>,
    );
    const switcher = await within(screen.getByRole("complementary")).findByRole(
      "combobox",
    );
    expect(screen.getByRole("contentinfo")).not.toContainElement(switcher);
    fireEvent.click(switcher);
    fireEvent.click(await screen.findByText("profiles.createFromCurrent"));
    fireEvent.change(screen.getByPlaceholderText("profiles.namePlaceholder"), {
      target: { value: "Work setup" },
    });
    fireEvent.click(
      screen.getByRole("checkbox", { name: "profiles.bundle.create" }),
    );
    expect(screen.getByRole("checkbox", { name: /apps.codex/ })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: /apps.kimi/ })).toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
    await waitFor(() =>
      expect(profilesApi.captureBundle).toHaveBeenCalledWith("Work setup", [
        "codex",
        "kimi",
      ]),
    );
  });
  it("honors the existing profile-switcher visibility preference", async () => {
    setSettings({ showProfileSwitcher: false });
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <QueryClientProvider client={client}>
        <App />
      </QueryClientProvider>,
    );
    await waitFor(() =>
      expect(client.getQueryState(["settings"])?.status).toBe("success"),
    );
    expect(
      within(screen.getByRole("complementary")).queryByRole("combobox"),
    ).not.toBeInTheDocument();
  });
  it("keeps the current page until discarding an unsaved draft is confirmed", async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <App />
      </QueryClientProvider>,
    );
    fireEvent.click(
      screen.getByRole("button", { name: "workspaceNav.providers" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "Edit fixture draft" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "workspaceNav.routing" }),
    );
    expect(screen.getByTestId("global-providers")).toBeInTheDocument();
    fireEvent.click(
      await screen.findByRole("button", { name: "common.cancel" }),
    );
    expect(screen.queryByTestId("global-routes")).not.toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "workspaceNav.routing" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "providerFlow.discard" }),
    );
    expect(await screen.findByTestId("global-routes")).toBeInTheDocument();
  });
  it("opens provider setup directly from the routing workspace", async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <App />
      </QueryClientProvider>,
    );
    fireEvent.click(
      screen.getByRole("button", { name: "workspaceNav.routing" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "Add provider from routing" }),
    );
    expect(await screen.findByTestId("global-providers")).toHaveAttribute(
      "data-start-adding",
      "true",
    );
  });
  it("opens the Agent page and navigates global resources without an Agent switcher", async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <App />
      </QueryClientProvider>,
    );
    expect(await screen.findByTestId("agents")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "workspaceNav.providers" }),
    );
    expect(await screen.findByTestId("global-providers")).toBeInTheDocument();
    expect(screen.queryByTestId("app-switcher")).not.toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "workspaceNav.routing" }),
    );
    expect(await screen.findByTestId("global-routes")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "workspaceNav.security" }),
    );
    expect(await screen.findByTestId("security")).toBeInTheDocument();
  });
  it("invalidates agent-connections and proxyStatus on agent-connections-updated event", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const invalidateSpy = vi.spyOn(client, "invalidateQueries");
    render(
      <QueryClientProvider client={client}>
        <App />
      </QueryClientProvider>,
    );
    await screen.findByTestId("agents");
    invalidateSpy.mockClear();

    await act(async () => {
      emitTauriEvent("agent-connections-updated", undefined);
    });

    await waitFor(() => {
      expect(invalidateSpy).toHaveBeenCalledWith({
        queryKey: ["agent-connections"],
      });
      expect(invalidateSpy).toHaveBeenCalledWith({
        queryKey: ["proxyStatus"],
      });
    });
  });
});
