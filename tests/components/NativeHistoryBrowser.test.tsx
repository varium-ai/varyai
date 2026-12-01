import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { it, expect, vi } from "vitest";
import { NativeHistoryBrowser } from "@/components/sessions/NativeHistoryBrowser";
import { nativeHistoryApi } from "@/lib/api/sessions";

it("shows recent gateway metadata with no native scan, transcript or continuation", async () => {
  const observations = vi
    .spyOn(nativeHistoryApi, "observations")
    .mockResolvedValue([
      {
        agent: "claude",
        key: "gateway-fixture",
        model: "fixture model",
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
    expect(await screen.findByText(/fixture model/)).toBeVisible();
    expect(screen.getByText(/sessionHistory.metadataOnly/)).toBeVisible();
    expect(list).not.toHaveBeenCalled();
    expect(read).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", { name: /sessionHistory.switchAgent/ }),
    ).not.toBeInTheDocument();
  } finally {
    observations.mockRestore();
    list.mockRestore();
    read.mockRestore();
  }
});

it("reads only the granted Agent and never publishes on selection or cancellation", async () => {
  const ref = { agent: "codex", key: "fixture-key" } as const;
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
    ],
    partial: false,
    next: null,
  });
  const read = vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
    messages: [{ role: "user", text: "early fixture", images: 0 }],
    next: null,
    complete: true,
    revision: "r1",
    project: "/fixture",
  });
  const act = vi.spyOn(nativeHistoryApi, "act").mockResolvedValue({
    command: "fixture command",
    id: "target",
    opened: false,
  });
  try {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <NativeHistoryBrowser
          stores={[
            {
              agent: "codex",
              scope: "a",
              home: "/c",
              granted: true,
              hasSavedGrant: true,
            },
            {
              agent: "claude",
              scope: "b",
              home: "/d",
              granted: false,
              hasSavedGrant: false,
            },
          ]}
        />
      </QueryClientProvider>,
    );
    fireEvent.click(
      await screen.findByRole("button", { name: /A fixture conversation/ }),
    );
    expect(await screen.findByText("early fixture")).toBeVisible();
    expect(list.mock.calls).toEqual([["codex", 0]]);
    fireEvent.click(
      screen.getByRole("button", { name: /sessionHistory.switchAgent/ }),
    );
    expect(act).not.toHaveBeenCalled();
    fireEvent.click(
      await screen.findByRole("button", { name: "common.cancel" }),
    );
    expect(act).not.toHaveBeenCalled();
    fireEvent.click(
      screen.getByRole("button", { name: /sessionHistory.switchAgent/ }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "sessionHistory.createCopy" }),
    );
    await waitFor(() =>
      expect(act).toHaveBeenCalledWith({
        reference: ref,
        revision: "r1",
        target: "claude",
        targetScope: "b",
        open: false,
      }),
    );
  } finally {
    observations.mockRestore();
    list.mockRestore();
    read.mockRestore();
    act.mockRestore();
  }
});
