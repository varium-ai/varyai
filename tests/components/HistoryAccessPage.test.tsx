import { fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { HistoryAccessPage } from "@/components/sessions/HistoryAccessPage";
import { historyAccessApi } from "@/lib/api/sessions";

vi.mock("@/lib/api/sessions", async (load) => ({
  ...(await load<typeof import("@/lib/api/sessions")>()),
  historyAccessApi: { list: vi.fn(), set: vi.fn() },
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
    vi.mocked(historyAccessApi.list).mockResolvedValue([codex, claude]);
  });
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
    expect(row.getByText(codex.home)).toBeVisible();
    expect(
      within(screen.getByRole("group", { name: "Claude Code" })).getByRole(
        "button",
      ),
    ).toBeDisabled();
    expect(historyAccessApi.set).not.toHaveBeenCalled();
    vi.mocked(historyAccessApi.list).mockResolvedValueOnce([
      { ...codex, granted: true, hasSavedGrant: true },
      claude,
    ]);
    fireEvent.click(row.getByRole("button", { name: "sessionHistory.allow" }));
    const revoke = await row.findByRole("button", {
      name: "sessionHistory.revoke",
    });
    expect(historyAccessApi.set).toHaveBeenCalledWith("codex", codex.scope);
    fireEvent.click(revoke);
    await row.findByRole("button", { name: "sessionHistory.allow" });
    expect(historyAccessApi.set).toHaveBeenLastCalledWith("codex", null);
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
    fireEvent.click(row.getByRole("button", { name: "sessionHistory.allow" }));
    expect(await screen.findByRole("alert")).not.toHaveTextContent(
      "SENSITIVE_FIXTURE",
    );
    expect(
      row.queryByRole("button", { name: "sessionHistory.revoke" }),
    ).toBeNull();
  });
});
