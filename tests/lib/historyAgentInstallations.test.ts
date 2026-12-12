import { beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { APP_IDS } from "@/config/appConfig";
import { proxyApi } from "@/lib/api/proxy";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
beforeEach(() => vi.mocked(invoke).mockReset());

it.each(APP_IDS)(
  "retains Tools/Agent installation evidence for %s without a CLI executable",
  async (agent) => {
    vi.mocked(invoke).mockImplementation(async (_command, args) =>
      args ? { [agent]: false, omp: false } : { [agent]: true },
    );
    expect((await proxyApi.getHistoryAgentInstallations())[agent]).toBe(true);
    expect(invoke).toHaveBeenCalledWith("get_agent_installations");
    expect(invoke).toHaveBeenCalledWith("get_agent_installations", {
      executableOnly: true,
    });
  },
);

it("retains Codex CLI and oh-my-pi without creating entries from historical data", async () => {
  vi.mocked(invoke).mockImplementation(async (_command, args) =>
    args
      ? { codex: true, omp: true, hermes: false, openclaw: false }
      : { codex: false, hermes: false, openclaw: false },
  );
  expect(await proxyApi.getHistoryAgentInstallations()).toEqual({
    codex: true,
    omp: true,
    hermes: false,
    openclaw: false,
  });
});

it("does not turn an installation-probe failure into an empty successful list", async () => {
  vi.mocked(invoke).mockImplementation(async (_command, args) => {
    if (args) throw new Error("synthetic-probe-error");
    return { hermes: true };
  });
  const outcome = await proxyApi.getHistoryAgentInstallations().then(
    () => "unexpected-success",
    (cause: Error) => cause.message,
  );
  expect(outcome).toBe("synthetic-probe-error");
});
