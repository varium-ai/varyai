import { proxyApi } from "@/lib/api/proxy";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { HistoryAccessPage } from "@/components/sessions/HistoryAccessPage";
import { historyAccessApi, nativeHistoryApi } from "@/lib/api/sessions";

vi.mock("@/lib/api/sessions", async (load) => ({
  ...(await load<typeof import("@/lib/api/sessions")>()),
  historyAccessApi: { list: vi.fn(), set: vi.fn(), setGlobal: vi.fn() },
}));
const codex = {
  agent: "codex",
  home: "/fixture/codex",
  scope: "fixture-scope",
  granted: false,
  hasSavedGrant: false,
} as const;
const claude = {
  agent: "claude",
  home: null,
  scope: null,
  granted: false,
  hasSavedGrant: false,
} as const;
function mount() {
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <HistoryAccessPage />
    </QueryClientProvider>,
  );
}
describe("Conversation history read access", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    vi.spyOn(proxyApi, "getHistoryAgentInstallations").mockResolvedValue({
      pi: true,
      codex: true,
      claude: true,
    });
    vi.mocked(historyAccessApi.list).mockResolvedValue([codex, claude]);
  });
  it.each([
    ["pi", "Pi"],
    ["doubaowork", "豆包工作"],
    ["hermes", "Hermes"],
    ["openclaw", "OpenClaw"],
  ] as const)(
    "grants %s and displays its local records in that filter",
    async (id, label) => {
      vi.mocked(proxyApi.getHistoryAgentInstallations).mockResolvedValue({
        [id]: true,
      });
      const source = { ...codex, agent: id, home: "/fixture/local" };
      let allowed = false;
      vi.mocked(historyAccessApi.list).mockImplementation(async () => [
        codex,
        { ...source, granted: allowed, hasSavedGrant: allowed },
      ]);
      vi.mocked(historyAccessApi.set).mockImplementation(async () => {
        allowed = true;
      });
      const list = vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
        rows: [
          {
            reference: { agent: id, key: "key" },
            nativeId: "id",
            project: "/fixture",
            title: "Local fixture chat",
            updated: 1,
            archived: false,
          },
        ],
        next: null,
        partial: false,
      });
      try {
        mount();
        await waitFor(() => expect(screen.getByRole("combobox")).toBeEnabled());
        fireEvent.click(
          await screen.findByRole("combobox", {
            name: "sessionHistory.filterAgents",
          }),
        );
        fireEvent.click(await screen.findByRole("option", { name: label }));
        expect(list).not.toHaveBeenCalled();
        fireEvent.click(
          await screen.findByRole("button", { name: "sessionHistory.allow" }),
        );
        const dialog = within(await screen.findByRole("dialog"));
        expect(dialog.getByText(source.home)).toBeVisible();
        expect(dialog.queryByRole("group", { name: "Codex" })).toBeNull();
        fireEvent.click(dialog.getByRole("switch", { name: label }));
        expect(
          await screen.findByRole("button", { name: /Local fixture chat/ }),
        ).toBeVisible();
        expect(
          screen.getByRole("combobox", { name: "sessionHistory.filterAgents" }),
        ).toHaveTextContent(label);
        expect(historyAccessApi.set).toHaveBeenCalledWith(id, source.scope);
        expect(list).not.toHaveBeenCalledWith("codex", 0);
      } finally {
        list.mockRestore();
      }
    },
  );
  it("only saves the chosen home on explicit grant and revokes after readback", async () => {
    mount();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(
      screen.getByRole("region", { name: "sessionHistory.projects" }),
    ).toBeVisible();
    fireEvent.click(
      screen.getByRole("button", { name: "sessionHistory.permissions" }),
    );
    expect(await screen.findByRole("dialog")).toBeVisible();
    const row = within(await screen.findByRole("group", { name: "Codex" }));
    expect(screen.getByTitle(codex.home)).toBeVisible();
    expect(
      within(screen.getByRole("group", { name: "Claude Code" })).getByRole(
        "switch",
      ),
    ).toBeDisabled();
    expect(historyAccessApi.set).not.toHaveBeenCalled();
    vi.mocked(historyAccessApi.list).mockResolvedValueOnce([
      { ...codex, granted: true, hasSavedGrant: true },
      claude,
    ]);
    fireEvent.click(row.getByRole("switch", { name: "Codex" }));
    const revoke = await row.findByRole("switch", {
      name: "Codex",
      checked: true,
    });
    expect(historyAccessApi.set).toHaveBeenCalledWith("codex", codex.scope);
    fireEvent.click(revoke);
    await row.findByRole("switch", { name: "Codex", checked: false });
    expect(historyAccessApi.set).toHaveBeenLastCalledWith("codex", null);
  });
  it("pauses all local readers, preserves gateway rows, and restores the defaults", async () => {
    let enabled = true;
    vi.mocked(historyAccessApi.list).mockImplementation(async () => [
      {
        ...codex,
        globalEnabled: enabled,
        granted: enabled,
        hasSavedGrant: true,
      },
    ]);
    vi.mocked(historyAccessApi.setGlobal).mockImplementation(async (mode) => {
      enabled = mode !== "off";
    });
    const list = vi
      .spyOn(nativeHistoryApi, "list")
      .mockResolvedValue({ rows: [], partial: false, next: null });
    const observations = vi
      .spyOn(nativeHistoryApi, "observations")
      .mockResolvedValue([
        { agent: "codex", key: "gateway", model: "Gateway model", updated: 1 },
      ]);
    try {
      mount();
      await screen.findByRole("heading", { name: "Gateway model" });
      fireEvent.click(
        screen.getByRole("button", { name: "sessionHistory.permissions" }),
      );
      const dialog = within(await screen.findByRole("dialog"));
      fireEvent.click(
        dialog.getByRole("switch", {
          name: "sessionHistory.localAccess.master",
          checked: true,
        }),
      );
      await dialog.findByRole("switch", {
        name: "sessionHistory.localAccess.master",
        checked: false,
      });
      const calls = list.mock.calls.length;
      expect(dialog.getByRole("switch", { name: "Codex" })).toBeDisabled();
      fireEvent.click(dialog.getByRole("button", { name: "common.done" }));
      expect(
        await screen.findByRole("heading", { name: "Gateway model" }),
      ).toBeVisible();
      expect(list).toHaveBeenCalledTimes(calls);
      fireEvent.click(
        screen.getByRole("button", { name: "sessionHistory.permissions" }),
      );
      fireEvent.click(
        await screen.findByRole("button", {
          name: "sessionHistory.localAccess.restore",
        }),
      );
      await screen.findByRole("switch", { name: "Codex", checked: true });
      expect(vi.mocked(historyAccessApi.setGlobal).mock.calls).toEqual([
        ["off"],
        ["restore"],
      ]);
    } finally {
      list.mockRestore();
      observations.mockRestore();
    }
  });
  it("can forget an old home even when the Agent has moved", async () => {
    vi.mocked(historyAccessApi.list).mockResolvedValue([
      codex,
      { ...claude, hasSavedGrant: true },
    ]);
    mount();
    fireEvent.click(
      screen.getByRole("button", { name: "sessionHistory.permissions" }),
    );
    const row = within(
      await screen.findByRole("group", { name: "Claude Code" }),
    );
    fireEvent.click(row.getByRole("button", { name: "sessionHistory.revoke" }));
    expect(await row.findByText("sessionHistory.unavailable")).toBeVisible();
    await vi.waitFor(() =>
      expect(historyAccessApi.set).toHaveBeenCalledWith("claude", null),
    );
  });
  it("reports a failed write without showing raw errors or claiming access", async () => {
    vi.mocked(historyAccessApi.set).mockRejectedValue(
      new Error("SENSITIVE_FIXTURE"),
    );
    mount();
    fireEvent.click(
      screen.getByRole("button", { name: "sessionHistory.permissions" }),
    );
    const row = within(await screen.findByRole("group", { name: "Codex" }));
    fireEvent.click(row.getByRole("switch", { name: "Codex" }));
    expect(await screen.findByRole("alert")).not.toHaveTextContent(
      "SENSITIVE_FIXTURE",
    );
    expect(
      row.queryByRole("button", { name: "sessionHistory.revoke" }),
    ).toBeNull();
  });
});
