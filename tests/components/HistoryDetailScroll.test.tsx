import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { readFileSync } from "node:fs";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import { MANAGED_APP_IDS } from "@/config/appConfig";
import { HistoryScrollPane } from "@/components/sessions/HistoryScrollPane";
import { HistoryTranscript } from "@/components/sessions/HistoryTranscript";
import {
  nativeHistoryApi,
  type HistoryAgent,
  type HistoryDetail,
  type HistoryRow,
} from "@/lib/api/sessions";

const historyStyles = readFileSync(
  "src/components/sessions/native-history.css",
  "utf8",
)
  .match(
    /\.history-(?:scroll-content|detail-content)(?:\[data-scrolling="true"\])?\s*\{[^}]*\}/g,
  )!
  .join("\n");

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function renderDetail(children = "Synthetic conversation") {
  return render(
    <div>
      <style>{historyStyles}</style>
      <HistoryScrollPane sessionKey="fixture">{children}</HistoryScrollPane>
    </div>,
  );
}

it("keeps detail scrollbar geometry stable when wheel scrolling becomes idle", () => {
  vi.useFakeTimers();
  renderDetail();
  const pane = screen.getByRole("region", { name: "sessionHistory.details" });
  const width = () =>
    getComputedStyle(pane).getPropertyValue("scrollbar-width");

  expect(width()).toBe("thin");
  fireEvent.scroll(pane, { target: { scrollTop: 240 } });
  expect(width()).toBe("thin");
  act(() => vi.advanceTimersByTime(1000));

  expect(pane).not.toHaveAttribute("data-scrolling");
  expect(width()).toBe("thin");
  expect(getComputedStyle(pane).getPropertyValue("scrollbar-color")).toBe(
    "transparent transparent",
  );
  expect(pane.scrollTop).toBe(240);
});

it("does not disable native anchoring needed by earlier pages and lazy content", () => {
  renderDetail();
  const pane = screen.getByRole("region", { name: "sessionHistory.details" });
  expect(getComputedStyle(pane).getPropertyValue("overflow-anchor")).not.toBe(
    "none",
  );
  expect(getComputedStyle(pane).getPropertyValue("scroll-behavior")).not.toBe(
    "smooth",
  );
});

it("leaves the separate history list scrollbar policy unchanged", () => {
  render(
    <div>
      <style>{historyStyles}</style>
      <HistoryScrollPane kind="list">Synthetic list</HistoryScrollPane>
    </div>,
  );
  const pane = screen.getByRole("region", { name: "workspaceNav.sessions" });
  expect(getComputedStyle(pane).getPropertyValue("scrollbar-width")).toBe(
    "none",
  );
  fireEvent.scroll(pane, { target: { scrollTop: 120 } });
  expect(getComputedStyle(pane).getPropertyValue("scrollbar-width")).toBe(
    "thin",
  );
});

const inventory: HistoryAgent[] = [
  ...MANAGED_APP_IDS.filter((agent) => agent !== "glm").map((agent) =>
    agent === "grokbuild" ? ("grok" as const) : agent,
  ),
  "omp",
];

const fixture: HistoryDetail = {
  targets: [],
  desktopAvailable: false,
  terminals: [],
  commandPreview: null,
  messages: [{ role: "user", text: "Synthetic question", images: 0 }],
  complete: true,
  next: null,
  revision: "fixture",
  project: "/fixture",
};

it("refreshes an open BosAgent detail after its assistant is written without another prompt", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  let completed = false;
  const read = vi
    .spyOn(nativeHistoryApi, "read")
    .mockImplementation(async () => ({
      ...fixture,
      revision: completed ? "completed-revision" : "pending-revision",
      messages: [
        ...fixture.messages,
        ...(completed
          ? [
              {
                role: "assistant" as const,
                text: "Synthetic completed reply",
                images: 0,
              },
            ]
          : []),
      ],
    }));
  mountTranscript("bosagent");
  await screen.findByText("Synthetic question");
  completed = true;
  await act(async () => {
    await vi.advanceTimersByTimeAsync(5000);
  });
  expect(await screen.findByText("Synthetic completed reply")).toBeVisible();
  expect(read).toHaveBeenCalledTimes(2);
});

function mountTranscript(
  agent: HistoryAgent,
  term?: string,
  granted = true,
  nativeId = "fixture-session",
) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const row: HistoryRow = {
    reference: { agent, key: "scroll-fixture" },
    nativeId,
    title: "Synthetic conversation",
    project: "/fixture",
    updated: 1,
    archived: false,
  };
  return {
    client,
    ...render(
      <QueryClientProvider client={client}>
        <style>{historyStyles}</style>
        <HistoryTranscript
          stores={[
            {
              agent,
              home: "/fixture",
              scope: "fixture-scope",
              granted,
              hasSavedGrant: granted,
            },
          ]}
          row={row}
          term={term}
          trashBusy={false}
          onTrash={vi.fn()}
          onRefresh={vi.fn()}
        />
      </QueryClientProvider>,
    ),
  };
}

it.each(inventory)(
  "preserves %s detail position across pagination and background content changes",
  async (agent) => {
    vi.spyOn(nativeHistoryApi, "read").mockImplementation(
      async (_, offset) => ({
        ...fixture,
        messages: [
          {
            role: "user",
            text: offset ? "Synthetic later page" : "Synthetic question",
            images: 0,
          },
        ],
        next: offset ? null : 1,
      }),
    );
    const { client } = mountTranscript(agent);
    await screen.findByText("Synthetic question");
    const pane = screen.getByRole("region", { name: "sessionHistory.details" });
    fireEvent.scroll(pane, { target: { scrollTop: 240 } });
    const scrollWrite = vi.spyOn(pane, "scrollTop", "set");
    fireEvent.click(
      screen.getByRole("button", { name: "sessionHistory.more" }),
    );
    await screen.findByText("Synthetic later page");
    expect(scrollWrite).not.toHaveBeenCalled();
    expect(pane.scrollTop).toBe(240);

    await act(async () => {
      client.setQueryData(
        ["native-history-detail", agent, "fixture-scope", "scroll-fixture"],
        {
          pages: [
            {
              ...fixture,
              messages: [
                ...fixture.messages,
                {
                  role: "assistant",
                  text: "Synthetic image-size or markdown update",
                  images: 0,
                },
              ],
            },
          ],
          pageParams: [0],
        },
      );
    });
    await screen.findByText("Synthetic image-size or markdown update");
    expect(scrollWrite).not.toHaveBeenCalled();
    expect(pane.scrollTop).toBe(240);
    expect(getComputedStyle(pane).getPropertyValue("scrollbar-width")).toBe(
      "thin",
    );
  },
);

it.each(inventory)(
  "locates a requested %s search hit once without restoring it on later updates",
  async (agent) => {
    const scroll = vi.fn();
    const original = Object.getOwnPropertyDescriptor(
      HTMLElement.prototype,
      "scrollIntoView",
    );
    Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
      configurable: true,
      value: scroll,
    });
    try {
      vi.spyOn(nativeHistoryApi, "read").mockResolvedValue(fixture);
      const { client } = mountTranscript(agent, "question");
      await waitFor(() => expect(scroll).toHaveBeenCalledTimes(1));
      const pane = screen.getByRole("region", {
        name: "sessionHistory.details",
      });
      fireEvent.scroll(pane, { target: { scrollTop: 360 } });
      await act(async () => {
        await client.invalidateQueries({ queryKey: ["native-history-detail"] });
      });
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(pane.scrollTop).toBe(360);
    } finally {
      if (original)
        Object.defineProperty(
          HTMLElement.prototype,
          "scrollIntoView",
          original,
        );
      else Reflect.deleteProperty(HTMLElement.prototype, "scrollIntoView");
    }
  },
);

it.each(inventory)("does not read denied %s detail history", (agent) => {
  const read = vi.spyOn(nativeHistoryApi, "read");
  mountTranscript(agent, undefined, false);
  expect(
    screen.queryByRole("region", { name: "sessionHistory.details" }),
  ).toBeNull();
  expect(read).not.toHaveBeenCalled();
});

it("resets only for a session switch or explicit back-to-top action", () => {
  const view = renderDetail();
  const pane = screen.getByRole("region", { name: "sessionHistory.details" });
  fireEvent.scroll(pane, { target: { scrollTop: 240 } });
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.backToTop" }),
  );
  expect(pane.scrollTop).toBe(0);
  expect(pane).toHaveFocus();
  fireEvent.scroll(pane, { target: { scrollTop: 180 } });
  view.rerender(
    <div>
      <style>{historyStyles}</style>
      <HistoryScrollPane sessionKey="different-fixture">
        Different synthetic conversation
      </HistoryScrollPane>
    </div>,
  );
  expect(pane.scrollTop).toBe(0);
});

it("keeps Doubao earlier-page prepends under native anchoring without restoring a stale offset", async () => {
  vi.spyOn(nativeHistoryApi, "read").mockResolvedValue(fixture);
  const account = vi
    .spyOn(nativeHistoryApi, "readDoubaoAccount")
    .mockImplementation(async (_, cursor) => ({
      messages: cursor
        ? [{ role: "user", text: "Synthetic older turn", images: 0 }]
        : Array.from({ length: 100 }, (_, index) => ({
            role: "user",
            text: `Synthetic recent turn ${index}`,
            images: 0,
          })),
      next: cursor ? null : "earlier-fixture",
      complete: !!cursor,
    }));
  mountTranscript("doubaowork", undefined, true, "12345");
  await screen.findByText("Synthetic recent turn 99");
  const pane = screen.getByRole("region", { name: "sessionHistory.details" });
  fireEvent.scroll(pane, { target: { scrollTop: 360 } });
  const scrollWrite = vi.spyOn(pane, "scrollTop", "set");
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.loadEarlier" }),
  );
  await screen.findByText("Synthetic older turn");
  expect(account).toHaveBeenLastCalledWith(
    { agent: "doubaowork", key: "scroll-fixture" },
    "earlier-fixture",
  );
  const messages = [...pane.querySelectorAll(".history-user")];
  expect(messages[0]).toHaveTextContent("Synthetic older turn");
  expect(messages.at(-1)).toHaveTextContent("Synthetic recent turn 99");
  expect(scrollWrite).not.toHaveBeenCalled();
  expect(pane.scrollTop).toBe(360);
  expect(getComputedStyle(pane).getPropertyValue("overflow-anchor")).not.toBe(
    "none",
  );
});
