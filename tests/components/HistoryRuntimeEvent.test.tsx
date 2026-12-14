import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { HistoryRuntimeEvent } from "@/components/sessions/HistoryRuntimeEvent";
import { getRoleLabel, getRoleTone } from "@/components/sessions/utils";

it.each([
  ["error", "common.error", "Synthetic retry exhausted"],
  ["system", "sessionManager.roleSystem", "[Request interrupted by user]"],
] as const)(
  "labels %s records independently of the answering model",
  (role, label, text) => {
    render(<HistoryRuntimeEvent role={role} text={text} />);
    expect(screen.getByRole("note")).toHaveTextContent(label);
    expect(screen.getByRole("note")).toHaveTextContent(text);
    expect(getRoleLabel(role, (key) => key)).toBe(label);
    expect(getRoleTone(role)).not.toBe("text-blue-500");
  },
);

it("keeps Claude runtime events separate from the normal answer in the transcript", async () => {
  const { QueryClient, QueryClientProvider } = await import(
    "@tanstack/react-query"
  );
  const { vi } = await import("vitest");
  const { NativeHistoryBrowser } = await import(
    "@/components/sessions/NativeHistoryBrowser"
  );
  const { nativeHistoryApi, historyTrashApi } = await import(
    "@/lib/api/sessions"
  );
  const row = {
    reference: { agent: "claude" as const, key: "fixture" },
    nativeId: "fixture",
    title: "Synthetic Claude conversation",
    project: "/fixture",
    model: "Fixture model",
    updated: 1,
    archived: false,
  };
  vi.spyOn(nativeHistoryApi, "list").mockResolvedValue({
    rows: [row],
    next: null,
    partial: false,
  });
  vi.spyOn(nativeHistoryApi, "observations").mockResolvedValue([]);
  vi.spyOn(historyTrashApi, "list").mockResolvedValue({
    entries: [],
    hiddenMatchKeys: [],
  });
  vi.spyOn(nativeHistoryApi, "read").mockResolvedValue({
    messages: [
      { role: "user", text: "Question", images: 0 },
      { role: "error", text: "Synthetic retry exhausted", images: 0 },
      { role: "system", text: "[Request interrupted by user]", images: 0 },
      { role: "assistant", text: "Normal model answer", images: 0 },
    ],
    next: null,
    complete: true,
    revision: "fixture",
    project: "/fixture",
    terminals: [],
    desktopAvailable: false,
    targets: [],
    commandPreview: null,
  });
  try {
    render(
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <NativeHistoryBrowser
          stores={[
            {
              agent: "claude",
              scope: "home",
              home: "/fixture",
              granted: true,
              hasSavedGrant: true,
            },
          ]}
        />
      </QueryClientProvider>,
    );
    expect(await screen.findByText("Normal model answer")).toBeVisible();
    expect(
      screen.getByText("Synthetic retry exhausted").closest('[role="note"]'),
    ).toHaveTextContent("common.error");
    expect(
      screen
        .getByText("[Request interrupted by user]")
        .closest('[role="note"]'),
    ).toHaveTextContent("sessionManager.roleSystem");
    expect(
      screen.getByText("Normal model answer").closest('[role="note"]'),
    ).toBeNull();
  } finally {
    vi.restoreAllMocks();
  }
});
