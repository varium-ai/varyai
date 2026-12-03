import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { nativeHistoryApi } from "@/lib/api/sessions";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

it("refuses continuation IPC for a browse-only source or a non-Codex desktop launch", async () => {
  const action = {
    reference: { agent: "gemini" as const, key: "source" },
    revision: "r",
    target: "pi" as const,
    targetScope: "home",
    open: true,
  };
  await expect(nativeHistoryApi.act(action)).rejects.toBe(
    "sessionHistory.readOnly",
  );
  await expect(
    nativeHistoryApi.resumeCommand(action.reference, "r", "home"),
  ).rejects.toBe("sessionHistory.readOnly");
  await expect(
    nativeHistoryApi.act({
      ...action,
      reference: { agent: "pi", key: "source" },
      desktop: true,
    }),
  ).rejects.toBe("sessionHistory.originalUnavailable");
  expect(invoke).not.toHaveBeenCalled();
});
it("requests Grok Build using its history wire ID and the supplied original scope", async () => {
  const reference = { agent: "grok" as const, key: "source" };
  vi.mocked(invoke).mockResolvedValue({
    command: "fixture command",
    id: "source",
    opened: false,
  });
  expect(await nativeHistoryApi.resumeCommand(reference, "r", "original")).toBe(
    "fixture command",
  );
  expect(invoke).toHaveBeenCalledWith("continue_native_history", {
    action: {
      reference,
      revision: "r",
      target: "grok",
      targetScope: "original",
      open: false,
    },
  });
});
