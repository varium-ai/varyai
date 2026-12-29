import { readFileSync } from "node:fs";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { emitTauriEvent } from "../msw/tauriMocks";
import postcss from "postcss";
import { expect, it, vi } from "vitest";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import zh from "@/i18n/locales/zh.json";
import { APP_IDS } from "@/config/appConfig";
import { RoutingStage } from "@/components/routing/RoutingStage";
import type { RoutingTrace } from "@/lib/api/routingTrace";

const now = Date.now();
const row: RoutingTrace = {
  id: "stage-fixture",
  startedAt: now - 1000,
  agent: "codex",
  model: "auto/research",
  groupName: "Research",
  strategy: "pace",
  state: "streaming",
  durationMs: 1000,
  candidates: [
    {
      providerId: "fixture",
      providerName: "Synthetic vendor",
      model: "model-a",
      account: {
        id: "key-a",
        kind: "key",
        providerId: "fixture",
        providerName: "Synthetic vendor",
        model: "model-a",
        restUntil: 0,
        windows: [],
      },
    },
    {
      providerId: "fixture",
      providerName: "Synthetic vendor",
      model: "model-a",
      account: {
        id: "key-b",
        kind: "key",
        providerId: "fixture",
        providerName: "Synthetic vendor",
        model: "model-a",
        restUntil: 0,
        windows: [],
      },
    },
    {
      providerId: "account-vendor",
      providerName: "Synthetic account",
      model: "unused-model",
      account: {
        id: "account-a",
        kind: "account",
        providerId: "account-vendor",
        providerName: "Synthetic account",
        model: "unused-model",
        restUntil: 0,
        windows: [
          {
            usedPercent: 98,
            windowSeconds: 18000,
            resetsAt: now / 1000 + 3600,
          },
        ],
      },
    },
  ],
  steps: [
    { kind: "attempt", candidate: 1, atMs: 1 },
    { kind: "connected", candidate: 1, atMs: 20, status: 200 },
  ],
};
const attempt = (candidate: number) => ({
  kind: "attempt" as const,
  candidate,
  atMs: 0,
});
const allSeatsRow = {
  ...row,
  steps: [attempt(0), attempt(2), ...row.steps],
};
function show(overrides: Partial<Parameters<typeof RoutingStage>[0]> = {}) {
  return render(
    <RoutingStage
      row={row}
      accountName={(c) => c.providerName}
      animate={false}
      replay={false}
      speed={1}
      now={now}
      address="127.0.0.1:15722"
      requestedModel="auto/research"
      {...overrides}
    />,
  );
}

it("pulses between two border colors on the fixed card outline only when motion is enabled", () => {
  const stylesheet = postcss.parse(
    readFileSync("src/components/routing/routing.css", "utf8"),
  );
  const outline = ".vary-routing .rt-stage .rt-accts li.on.replying::after";
  let motionRule = false;
  let inset: string | undefined;
  let border: string | undefined;
  stylesheet.walkAtRules("media", (media) => {
    if (media.params !== "(prefers-reduced-motion: no-preference)") return;
    media.walkRules(outline, (rule) => {
      rule.walkDecls("animation", ({ value }) => {
        motionRule = value.startsWith("vary-rt-seat-pulse ");
      });
      rule.walkDecls("inset", ({ value }) => {
        inset = value;
      });
      rule.walkDecls("border", ({ value }) => {
        border = value;
      });
    });
  });
  const animatedProperties = new Set<string>();
  const colors = new Set<string>();
  stylesheet.walkAtRules("keyframes", (animation) => {
    if (animation.params !== "vary-rt-seat-pulse") return;
    animation.walkDecls(({ prop, value }) => {
      animatedProperties.add(prop);
      if (prop === "border-color") colors.add(value);
    });
  });
  expect(motionRule).toBe(true);
  expect(inset).toBe("-1px");
  expect(border).toMatch(/^2px solid\b/);
  expect([...animatedProperties]).toEqual(["border-color"]);
  expect(colors.size).toBe(2);
});

it.each(
  APP_IDS.flatMap((agent) =>
    (["responsive", "compact"] as const).map((layout) => ({ agent, layout })),
  ),
)(
  "shows all ranked candidates and highlights the attempted destination for $agent in $layout",
  ({ agent, layout }) => {
    const request = { ...row, agent, sessionTitle: "Synthetic conversation" };
    const view = show({
      row: { ...request, steps: [] },
      layout,
      animate: true,
    });
    const update = (changes: Partial<RoutingTrace>, replay = false) =>
      view.rerender(
        <RoutingStage
          row={{ ...request, ...changes }}
          layout={layout}
          accountName={(candidate) => candidate.providerName}
          animate
          speed={1}
          replay={replay}
        />,
      );
    const seats = () =>
      view.container.querySelectorAll(".rt-accts li:not(.idle):not(.rt-sub)");
    const highlighted = () =>
      view.container.querySelectorAll(".rt-accts .replying");
    expect(highlighted()).toHaveLength(0);
    expect(seats()).toHaveLength(3);
    update({ firstTokenMs: null });
    expect(highlighted()).toHaveLength(1);
    expect(seats()).toHaveLength(3);
    expect(seats()[1]).toHaveClass("replying");
    expect(seats()[1]).toHaveTextContent("model-a");
    expect(seats()[1]).toHaveTextContent("Synthetic conversation");
    expect(seats()[1].querySelector(".rt-seat-status")).toHaveClass(
      "has-response",
    );
    expect(seats()[1]).not.toHaveTextContent("routingPage.outputRate");
    update({ outputTokensPerSecond: 42.5 });
    expect(seats()[1]).toHaveTextContent("routingPage.outputRate");
    expect(view.container.querySelector(".rt-accts .dot")).toBeNull();
    update({}, true);
    expect(highlighted()).toHaveLength(0);
    update({
      firstTokenMs: 0,
      state: "completed",
      outputTokensPerSecond: 42.5,
    });
    expect(highlighted()).toHaveLength(0);
    expect(seats()[1]).toHaveTextContent("routingPage.seatAnswered");
    expect(seats()[1]).toHaveTextContent("Synthetic conversation");
    expect(seats()[1]).toHaveTextContent("routingPage.outputRate");
  },
);

it.each([...APP_IDS, "omp"])(
  "prioritizes the active %s reply over cooldown and retains its title and rate",
  (agent) => {
    const request = {
      ...row,
      agent,
      sessionTitle: "Synthetic image conversation",
      outputTokensPerSecond: 42,
    };
    const accounts = row.candidates.slice(0, 2).map((candidate) => ({
      ...candidate.account!,
      restUntil: now / 1000 + 60,
    }));
    const view = show({
      row: request,
      now,
      liveObservations: true,
      currentAccounts: accounts,
      animate: true,
    });
    const statuses = view.container.querySelectorAll(".rt-seat-status");
    expect(statuses[0]).toHaveTextContent("routingPage.seatResting");
    expect(statuses[1]).toHaveTextContent("routingPage.seatAnswering");
    expect(statuses[1]).not.toHaveTextContent("routingPage.seatResting");
    expect(statuses[1]).toHaveTextContent("Synthetic image conversation");
    expect(statuses[1]).toHaveTextContent("routingPage.outputRate");
    expect(statuses[1].closest("li")).toHaveClass("replying");
    expect(statuses[1].closest("li")).not.toHaveClass("rest");
    view.rerender(
      <RoutingStage
        row={{ ...request, state: "completed" }}
        accountName={(candidate) => candidate.providerName}
        now={now}
        liveObservations
        currentAccounts={accounts}
        animate={false}
        replay={false}
        speed={1}
      />,
    );
    const completed = view.container.querySelectorAll(".rt-seat-status")[1];
    expect(completed).toHaveTextContent("routingPage.seatResting");
    expect(completed).toHaveTextContent("Synthetic image conversation");
    expect(completed).toHaveTextContent("routingPage.outputRate");
  },
);

it("shows only the winning request's title and output rate, never fallback or account metrics", () => {
  const observed = {
    ...row,
    sessionTitle: "Synthetic selected conversation",
    outputTokensPerSecond: 48,
    steps: [
      attempt(0),
      { kind: "rejected" as const, candidate: 0, atMs: 1 },
      ...row.steps,
    ],
  };
  show({
    row: observed,
    sources: [
      observed,
      {
        ...observed,
        id: "completed-peer",
        sessionTitle: "Unrelated conversation",
        state: "completed",
        outputTokensPerSecond: 15,
      },
    ],
    currentAccounts: [
      { ...row.candidates[0].account!, outputTokensPerSecond: 100 },
    ],
    liveObservations: true,
    animate: true,
  });
  const [fallback, winner] = document.querySelectorAll(".rt-seat-status");
  expect(fallback).not.toHaveClass("has-response");
  expect(fallback).not.toHaveTextContent("Synthetic selected conversation");
  expect(fallback).not.toHaveTextContent("routingPage.outputRate");
  expect(winner).toHaveTextContent("Synthetic selected conversation");
  expect(winner).toHaveTextContent("routingPage.outputRate");
  expect(winner).not.toHaveTextContent("Unrelated conversation");
});

it("renders each concurrent response's localized title and measured rate on its card", async () => {
  const locale = createInstance();
  await locale.init({ lng: "zh", resources: { zh: { translation: zh } } });
  const request = {
    ...row,
    sessionTitle: "合成测试会话",
    outputTokensPerSecond: 42.49,
    steps: [attempt(2)],
  };
  const otherRequest = {
    ...row,
    id: "stage-peer",
    agent: "claude",
    sessionTitle: "另一条测试会话",
    outputTokensPerSecond: 17.1,
  };
  const view = render(
    <I18nextProvider i18n={locale}>
      <RoutingStage
        row={request}
        sources={[request, otherRequest]}
        accountName={(candidate) => candidate.providerName}
        layout="compact"
        now={now}
        animate={false}
        replay={false}
        speed={1}
      />
    </I18nextProvider>,
  );
  const statuses = [
    ...view.container.querySelectorAll(".rt-seat-status.has-response"),
  ];
  expect(statuses).toHaveLength(2);
  const first = statuses.find((status) =>
    status.textContent?.includes(request.sessionTitle),
  );
  const second = statuses.find((status) =>
    status.textContent?.includes(otherRequest.sessionTitle),
  );
  expect(first).toHaveTextContent(
    /正在回答.*会话名称：合成测试会话 · 42\.5 tok\/s/,
  );
  expect(first?.closest("li")).toHaveAttribute(
    "title",
    expect.stringContaining("会话名称：合成测试会话 · 42.5 tok/s"),
  );
  expect(second).toHaveTextContent(
    /正在回答.*会话名称：另一条测试会话 · 17\.1 tok\/s/,
  );
});

it.each([0, -3, Infinity, NaN, undefined])(
  "omits unavailable output rate %s and uses an opaque session reference",
  (rate) => {
    const digest = "ab123456".repeat(8);
    show({ row: { ...row, session: digest, outputTokensPerSecond: rate } });
    const status = document.querySelectorAll(".rt-seat-status")[1];
    expect(status).toHaveTextContent("routingPage.sessionReference");
    expect(status).not.toHaveTextContent(digest);
    expect(status).not.toHaveTextContent("routingPage.outputRate");
  },
);

it("keeps a shared seat highlighted when its other request is complete", () => {
  show({
    row,
    sources: [row, { ...row, id: "completed-peer", state: "completed" }],
    animate: true,
  });
  expect(document.querySelectorAll(".rt-accts .replying")).toHaveLength(1);
});

it("does not highlight an abandoned target after it recorded content", () => {
  show({
    row: {
      ...row,
      firstTokenMs: 24,
      steps: [...row.steps, { kind: "failed", candidate: 1, atMs: 30 }],
    },
    animate: true,
  });
  expect(document.querySelector(".rt-accts .replying")).toBeNull();
});
it.each([
  ["routing", true, false, true],
  ["streaming", true, false, true],
  ["completed", true, false, false],
  ["cancelled", true, false, false],
  ["streaming", false, false, false],
  ["streaming", true, true, false],
] as const)(
  "animates the gateway only for live activity: %s, %s, %s",
  (state, animate, replay, active) => {
    show({ row: { ...row, state }, animate, replay });
    expect(
      document.querySelector(".rt-hub")?.classList.contains("working"),
    ).toBe(active);
  },
);

it("shows a frameless pixel cat with a still prompt while waiting", () => {
  const { container } = show({ row: undefined, animate: true });
  expect(container.querySelector(".rt-hub img")).toBeNull();
  expect(container.querySelector(".rt-hub .rt-cat")).toHaveAttribute(
    "aria-hidden",
    "true",
  );
  expect(container.querySelector(".rt-cat-eyes")).toBeInTheDocument();
  expect(container.querySelector(".rt-hub")).not.toHaveClass("working");
});

it("changes only the eyes for live gateway expressions and ignores unknown events", () => {
  const { container } = show({ row: undefined, animate: true });
  const cat = container.querySelector(".rt-cat")!;
  const outline = cat.firstElementChild;
  const faces = new Set<string>();
  for (const state of ["normal", "happy", "idle", "blocked", "exhausted"]) {
    act(() => emitTauriEvent("pixel-cat-state", state));
    expect(cat).toHaveAttribute("data-expression", state);
    expect(cat.firstElementChild).toBe(outline);
    faces.add(cat.querySelector(".rt-cat-eyes")!.innerHTML);
  }
  expect(faces.size).toBe(5);
  act(() => emitTauriEvent("pixel-cat-state", "constructor"));
  expect(cat).toHaveAttribute("data-expression", "exhausted");
});

it("keeps the gateway active while an older concurrent request is streaming", () => {
  show({
    row: { ...row, id: "finished", state: "completed" },
    concurrent: [row],
    animate: true,
  });
  expect(document.querySelector(".rt-hub")).toHaveClass("working");
});

it("renders individual safe key seats, the requested alias and the listener without a strategy label", () => {
  show({ row: allSeatsRow });
  const src = document.querySelector(".rt-src")!;
  expect(src).toHaveTextContent("apps.codex");
  expect(src.querySelector("small")).toBeNull();
  expect(document.querySelector(".rt-hub")).toHaveTextContent(
    "127.0.0.1:15722",
  );
  expect(document.querySelector(".rt-hub i")).toBeNull();
  expect(document.querySelector(".rt-hub b")).not.toHaveClass("sr-only");
  expect(document.querySelector(".rt-hub small")).not.toHaveClass("sr-only");
  const seats = document.querySelectorAll(".rt-accts li:not(.rt-sub)");
  expect(seats).toHaveLength(3);
  expect(seats[0]).toHaveTextContent("routingPage.apiKey");
  expect(seats[1]).toHaveClass("on", "now");
  expect(seats[1]).toHaveTextContent("routingPage.seatAnswering");
  expect(seats[0].textContent).not.toContain("key-a");
  expect(seats[0]).not.toHaveAttribute("title", "key-a");
  const quota = within(seats[2] as HTMLElement).getByRole("progressbar");
  expect(quota).toHaveAttribute("aria-valuenow", "2");
  expect(seats[2]).toHaveTextContent("routingPage.seatQuota");
  expect(within(seats[0] as HTMLElement).queryByRole("progressbar")).toBeNull();
});
it("names provider seats by their supplier even when legacy labels remain", () => {
  show({
    row: {
      ...row,
      steps: [attempt(0)],
      candidates: [
        {
          ...row.candidates[0],
          account: {
            ...row.candidates[0].account!,
            kind: "provider",
            label: "sk-4…766b",
          },
        },
      ],
    },
  });
  expect(document.querySelector(".rt-accts .who")).toHaveTextContent(
    "Synthetic vendor",
  );
  expect(document.querySelector(".rt-accts .who")).not.toHaveTextContent(
    "sk-4…766b",
  );
});

it("shows the supplier for a legacy key label when only one configured key is enabled", () => {
  show({
    row: {
      ...row,
      steps: [attempt(0)],
      candidates: [
        {
          ...row.candidates[0],
          account: { ...row.candidates[0].account!, label: "sk-4…766b" },
        },
      ],
    },
    upstreams: [
      {
        schemaVersion: 1,
        id: "fixture",
        name: "Synthetic vendor",
        revision: 1,
        hasApiKey: true,
        source: {
          kind: "api",
          baseUrl: "https://example.invalid",
          apiFormat: "openai_chat",
          models: [],
          catalog: [],
          mode: "vendor",
          groupsOnly: false,
        },
      },
    ],
  });
  expect(document.querySelector(".rt-accts .who")).toHaveTextContent(
    "Synthetic vendor",
  );
  expect(document.querySelector(".rt-accts .who")).not.toHaveTextContent(
    "sk-4…766b",
  );
});

it("uses each candidate's configured supplier icon instead of credential-type icons", () => {
  show({
    row: allSeatsRow,
    upstreams: [
      {
        schemaVersion: 1,
        id: "fixture",
        name: "Synthetic vendor",
        revision: 1,
        hasApiKey: true,
        icon: "deepseek",
        source: { kind: "codex" },
      },
    ],
  });
  const icons = document.querySelectorAll(".rt-seat-icon");
  expect(icons).toHaveLength(3);
  expect(icons[0].querySelector(".lucide-key-round")).toBeNull();
  expect(
    icons[0].querySelector("[title='Synthetic vendor'] svg"),
  ).not.toBeNull();
  expect(icons[0].innerHTML).toBe(icons[1].innerHTML);
  expect(icons[2].querySelector(".lucide-box")).not.toBeNull();
});

it("reports early failure rather than pretending to wait for candidates", () => {
  show({
    row: {
      ...row,
      state: "failed",
      status: 409,
      candidates: [],
      steps: [{ kind: "failed", atMs: 2, status: 409 }],
    },
  });
  expect(
    screen.getByText("routingPage.noCandidatesFailed"),
  ).toBeInTheDocument();
  expect(
    screen.queryByText("routingPage.emptyCandidates"),
  ).not.toBeInTheDocument();
  expect(document.querySelector(".rt-accts")).toHaveTextContent("409");
  expect(document.querySelectorAll(".rt-wires path")).toHaveLength(1);
  expect(document.querySelectorAll(".rt-packet-path")).toHaveLength(1);
});
it("shows recorded masked key labels instead of provider names and key ordinals", () => {
  show({
    row: {
      ...row,
      steps: [attempt(0), ...row.steps],
      candidates: row.candidates.slice(0, 2).map((candidate, index) => ({
        ...candidate,
        account: {
          ...candidate.account!,
          label: index ? "sk-8…cd3e" : "sk-4…766b",
        },
      })),
    },
  });
  const seats = document.querySelectorAll(".rt-accts li:not(.rt-sub)");
  expect(seats[0].querySelector(".who")).toHaveTextContent("sk-4…766b");
  expect(seats[1].querySelector(".who")).toHaveTextContent("sk-8…cd3e");
  expect(seats[0].querySelector(".who")).not.toHaveTextContent(
    "Synthetic vendor",
  );
  expect(seats[0].querySelector(".who")).not.toHaveTextContent(
    "routingPage.keyLabel",
  );
  expect(seats[0]).toHaveAttribute(
    "title",
    expect.stringContaining("sk-4…766b"),
  );
});
it.each([true, false])(
  "hides HTTP 499 for cancellation with candidates: %s",
  (hasCandidates) => {
    show({
      row: {
        ...row,
        state: "cancelled",
        status: 499,
        candidates: hasCandidates ? row.candidates : [],
        steps: [
          ...(hasCandidates ? [attempt(1)] : []),
          {
            kind: "cancelled",
            candidate: hasCandidates ? 1 : undefined,
            atMs: 1000,
            status: 499,
          },
        ],
      },
    });
    expect(
      document.querySelectorAll(".rt-accts li:not(.idle):not(.rt-sub)"),
    ).toHaveLength(hasCandidates ? 3 : 0);
    expect(document.querySelector(".rt-accts")).not.toHaveTextContent("499");
    expect(document.querySelector(".rt-accts .rest")).toBeNull();
    if (!hasCandidates)
      expect(
        screen.getByText("routingPage.noCandidatesCancelled"),
      ).toBeInTheDocument();
  },
);
it("keeps the tray stage horizontal while the workspace stage folds at narrow widths", () => {
  const view = show({ layout: "compact" });
  expect(document.querySelector(".rt-stage")).not.toHaveClass("narrow");
  expect(document.querySelector(".rt-stage")).toHaveClass("compact");
  expect(document.querySelector(".rt-hub b")).toHaveClass("sr-only");
  expect(document.querySelector(".rt-src small")).toBeNull();
  view.unmount();
  show();
  expect(document.querySelector(".rt-stage")).toHaveClass("narrow");
});
it("distinguishes a retry from the final error and does not animate completed seats", () => {
  show({
    row: {
      ...row,
      state: "completed",
      steps: [
        { kind: "attempt", candidate: 0, atMs: 1 },
        { kind: "rejected", candidate: 0, atMs: 10, status: 502 },
        { kind: "attempt", candidate: 1, atMs: 11 },
        { kind: "completed", candidate: 1, atMs: 20, status: 200 },
      ],
    },
  });
  const seats = document.querySelectorAll(".rt-accts li:not(.rt-sub)");
  expect(seats).toHaveLength(3);
  expect(seats[0]).toHaveTextContent("routingPage.seatWentOn");
  expect(seats[0]).toHaveTextContent("502");
  expect(seats[1]).toHaveTextContent("routingPage.seatAnswered");
  expect(seats[2]).toHaveTextContent("routingPage.seatQuota");
  expect(document.querySelector(".rt-accts .now")).toBeNull();
  expect(document.querySelector(".rt-wires .live")).toBeNull();
});
it("only uses fresh observations for the exact account and model while live", () => {
  const fresh = {
    ...row.candidates[2].account!,
    windows: [
      { usedPercent: 25, windowSeconds: 18000, resetsAt: now / 1000 + 7200 },
    ],
  };
  const { rerender } = show({
    row: allSeatsRow,
    currentAccounts: [fresh],
    liveObservations: true,
  });
  expect(screen.getByRole("progressbar")).toHaveAttribute(
    "aria-valuenow",
    "75",
  );
  rerender(
    <RoutingStage
      row={allSeatsRow}
      accountName={(c) => c.providerName}
      animate={false}
      replay={true}
      speed={1}
      now={now}
      currentAccounts={[fresh]}
      liveObservations={false}
    />,
  );
  expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "2");
});
it("shows other activity on an attempted seat without highlighting it as selected", () => {
  const another: RoutingTrace = {
    ...row,
    id: "another",
    steps: [{ kind: "attempt", candidate: 0, atMs: 1 }],
  };
  show({
    row: { ...row, steps: [attempt(0), ...row.steps] },
    concurrent: [another],
    liveObservations: true,
  });
  const seats = document.querySelectorAll(".rt-accts li:not(.rt-sub)");
  expect(seats[0]).toHaveTextContent("routingPage.seatAnsweringOther");
  expect(seats[0]).not.toHaveClass("on");
  expect(seats[1]).toHaveClass("on");
});

it("shows an idle placeholder before any request has been recorded", () => {
  show({ row: undefined });
  expect(document.querySelectorAll(".rt-src")).toHaveLength(1);
  expect(document.querySelector(".rt-src")).toHaveTextContent(
    "routingPage.agent",
  );
  expect(document.querySelectorAll(".rt-accts li:not(.idle)")).toHaveLength(0);
  expect(screen.getByText("routingPage.emptyCandidates")).toBeInTheDocument();
  expect(document.querySelector(".rt-agent-icon svg")).toBeInTheDocument();
  expect(document.querySelector(".rt-src small")).not.toBeInTheDocument();
  expect(document.querySelector(".rt-hub b")).not.toHaveClass("sr-only");
  expect(document.querySelector(".rt-hub small")).toHaveTextContent(
    "127.0.0.1:15722",
  );
});

it("marks destinations skipped before dispatch as passed and ignores invalid attempt indices", () => {
  show({
    row: {
      ...row,
      state: "failed",
      status: 400,
      steps: [
        { kind: "context", candidate: 0, atMs: 1 },
        { kind: "images", candidate: 1, atMs: 2 },
        { kind: "attempt", candidate: null, atMs: 3 },
        { kind: "attempt", candidate: -1, atMs: 4 },
        { kind: "attempt", candidate: 0.5, atMs: 5 },
        { kind: "attempt", candidate: 99, atMs: 6 },
        { kind: "failed", atMs: 7, status: 400 },
      ],
    },
  });
  const seats = document.querySelectorAll(
    ".rt-accts li:not(.idle):not(.rt-sub)",
  );
  expect(seats).toHaveLength(3);
  expect(seats[0]).toHaveClass("left");
  expect(seats[0]).toHaveTextContent("routingPage.step.context");
  expect(seats[1]).toHaveClass("left");
  expect(seats[1]).toHaveTextContent("routingPage.step.images");
});

it.each(["responsive", "compact"] as const)(
  "keeps the packet wire at the original candidate index in the %s stage",
  (layout) => {
    const bounds = vi
      .spyOn(HTMLElement.prototype, "getBoundingClientRect")
      .mockImplementation(function (this: HTMLElement) {
        if (this.matches(".rt-src")) return new DOMRect(0, 10, 120, 40);
        if (this.matches(".rt-hub")) return new DOMRect(180, 10, 60, 40);
        if (this.matches(".rt-accts li")) return new DOMRect(320, 10, 140, 40);
        return new DOMRect(0, 0, 700, 120);
      });
    try {
      const view = show({ layout });
      const wires = view.container.querySelectorAll(".rt-wires path");
      const packetWires = view.container.querySelectorAll(".rt-packet-path");
      expect(wires).toHaveLength(layout === "compact" ? 4 : 5);
      expect(packetWires).toHaveLength(4);
      expect(wires[2].getAttribute("d")).toMatch(/320[ ,]30$/);
      expect(packetWires[1]).toHaveAttribute("d", wires[1].getAttribute("d"));
      expect(packetWires[2]).toHaveAttribute("d", wires[2].getAttribute("d"));
      expect(packetWires[3]).toHaveAttribute("d", wires[3].getAttribute("d"));
    } finally {
      bounds.mockRestore();
    }
  },
);

it("keeps simultaneous request paths on stage when the latest request changes", () => {
  const older: RoutingTrace = {
    ...row,
    candidates: [row.candidates[0], row.candidates[2]],
    steps: [{ kind: "attempt", candidate: 0, atMs: 1 }],
  };
  const view = show({ row: older, animate: true, concurrent: [older] });
  const packet = document.querySelector(".rt-packet");
  const next: RoutingTrace = {
    ...older,
    id: "newer-stage-request",
    agent: "gemini",
    candidates: [
      { ...row.candidates[2], model: "other-model" },
      { ...row.candidates[0], model: "another-unused-model" },
    ],
  };
  view.rerender(
    <RoutingStage
      row={next}
      accountName={(candidate) => candidate.providerName}
      concurrent={[next, older]}
      animate
      replay={false}
      speed={1}
    />,
  );
  expect(document.querySelectorAll(".rt-src")).toHaveLength(2);
  expect(document.querySelectorAll(".rt-accts li:not(.rt-sub)")).toHaveLength(
    4,
  );
  expect(
    [...document.querySelectorAll(".rt-accts li:not(.rt-sub) .mdl")]
      .map((model) => model.textContent)
      .sort(),
  ).toEqual(["another-unused-model", "model-a", "other-model", "unused-model"]);
  expect(document.querySelectorAll(".rt-packet")).toHaveLength(2);
  expect([...document.querySelectorAll(".rt-packet")].includes(packet!)).toBe(
    true,
  );
  view.rerender(
    <RoutingStage
      row={next}
      accountName={(candidate) => candidate.providerName}
      concurrent={[next, older]}
      animate={false}
      replay={false}
      speed={1}
    />,
  );
  expect(document.querySelectorAll(".rt-src")).toHaveLength(1);
  expect(document.querySelectorAll(".rt-accts li:not(.rt-sub)")).toHaveLength(
    2,
  );
});

it("clears a completed model from another group while the next request is being planned", () => {
  const previous = { ...row, state: "completed" as const };
  const next: RoutingTrace = {
    ...row,
    id: "next-group-request",
    model: "vary-auto/next-group",
    state: "routing",
    candidates: [],
    steps: [],
  };
  const view = show({
    row: previous,
    sources: [previous],
    concurrent: [previous],
    animate: true,
  });
  expect(view.container.querySelector(".rt-accts .mdl")).toBeInTheDocument();
  view.rerender(
    <RoutingStage
      row={next}
      accountName={(candidate) => candidate.providerName}
      sources={[next]}
      concurrent={[next, previous]}
      animate
      replay={false}
      speed={1}
    />,
  );
  expect(view.container.querySelector(".rt-accts .mdl")).toBeNull();
});

it("shows one node per shared destination without duplicating a concurrent branch", () => {
  const view = show({ row, animate: true, concurrent: [row] });
  const next = { ...row, id: "same-route-next" };
  view.rerender(
    <RoutingStage
      row={next}
      accountName={(candidate) => candidate.providerName}
      concurrent={[next, row]}
      animate
      replay={false}
      speed={1}
    />,
  );
  expect(document.querySelectorAll(".rt-src")).toHaveLength(1);
  expect(document.querySelectorAll(".rt-accts li:not(.rt-sub)")).toHaveLength(
    3,
  );
  expect(document.querySelectorAll(".rt-packet")).toHaveLength(2);
});

it.each(APP_IDS)(
  "shares group destinations with a concurrent %s request",
  (agent) => {
    const skipped = {
      ...row,
      agent: agent === "codex" ? "claude" : "codex",
      classificationOutcome: "no_user_text",
    };
    const easy = {
      ...row,
      id: "peer",
      agent,
      steps: [attempt(0)],
      classificationOutcome: "matched",
      classificationResult: "easy",
    };
    const view = show({ row: easy, sources: [easy, skipped], animate: true });
    expect(view.container.querySelectorAll(".rt-src")).toHaveLength(2);
    expect(view.container.querySelectorAll("li[data-parent-sub]")).toHaveLength(
      3,
    );
    expect(view.container.querySelectorAll("li.replying")).toHaveLength(2);
    expect(view.container.querySelector(".rt-sub .rt-cls-badge")).toBeNull();
    expect(
      view.container.querySelectorAll("li.replying .rt-cls-badge"),
    ).toHaveLength(2);
    expect(
      screen.getByTitle("routingPage.classificationOutcome.no_user_text"),
    ).toBeVisible();
  },
);

it("keeps both active outcomes when two agents select the same group destination", () => {
  const easy = {
    ...row,
    classificationOutcome: "matched",
    classificationResult: "easy",
  };
  const skipped = {
    ...row,
    id: "peer",
    agent: "claude",
    classificationOutcome: "privacy",
  };
  const view = show({ row: easy, sources: [easy, skipped], animate: true });
  const active = view.container.querySelectorAll("li.replying");
  expect(active).toHaveLength(1);
  expect(active[0]).toHaveTextContent("routingPage.classificationBadge.easy");
  expect(active[0]).toHaveTextContent(
    "routingPage.classificationOutcome.privacy",
  );
  expect(view.container.querySelector(".rt-sub .rt-cls-badge")).toBeNull();
});

it("uses unnumbered key status without repeating credential ordinals", () => {
  show({
    row: {
      ...row,
      state: "cancelled",
      candidates: row.candidates.slice(0, 2).map((candidate, index) => ({
        ...candidate,
        account: { ...candidate.account!, label: `Masked key ${index + 1}` },
      })),
      steps: [
        attempt(0),
        attempt(1),
        { kind: "cancelled", candidate: 1, atMs: 1 },
      ],
    },
  });
  expect(document.querySelectorAll(".rt-seat-status")).toHaveLength(2);
  for (const status of document.querySelectorAll(".rt-seat-status")) {
    expect(status).toHaveTextContent("routingPage.apiKey");
    expect(status).not.toHaveTextContent("routingPage.keyLabel");
  }
});

it("shows recorded subscription plans beside names without guessing a plan for keys", () => {
  show({
    row: {
      ...allSeatsRow,
      candidates: row.candidates.map((candidate) => ({
        ...candidate,
        account: { ...candidate.account!, plan: "ChatGPT Plus" },
      })),
    },
  });
  const seats = document.querySelectorAll(".rt-accts li:not(.rt-sub)");
  expect(seats[2].querySelector("b")).toHaveTextContent("ChatGPT Plus");
  expect(seats[0].querySelector("b")).not.toHaveTextContent("ChatGPT Plus");
});

it("keeps renewal information alongside an answering account's status", () => {
  show({
    row: { ...row, steps: [{ kind: "attempt", candidate: 2, atMs: 1 }] },
  });
  const status = document.querySelectorAll(".rt-seat-status")[2];
  expect(status).toHaveTextContent("routingPage.seatAnswering");
  expect(status).toHaveTextContent("routingPage.resetIn");
});

it("prioritizes passed-over context before active and quota states", () => {
  show({
    row: {
      ...row,
      steps: [attempt(2), { kind: "context", candidate: 2, atMs: 1 }],
    },
  });
  const status = document.querySelectorAll(".rt-seat-status")[2];
  expect(status).toHaveTextContent("routingPage.step.context");
  expect(status).not.toHaveTextContent("routingPage.seatQuota");
});

it.each(["responsive", "compact"] as const)(
  "shows a rounded multi-day reset in the %s stage and tooltip",
  async (layout) => {
    const locale = createInstance();
    await locale.init({ lng: "zh", resources: { zh: { translation: zh } } });
    const candidate = row.candidates[2];
    const trace: RoutingTrace = {
      ...row,
      startedAt: now,
      durationMs: 0,
      candidates: [
        {
          ...candidate,
          account: {
            ...candidate.account!,
            windows: [
              {
                usedPercent: 25,
                windowSeconds: 604800,
                resetsAt: now / 1000 + (88 * 60 + 46) * 60,
              },
            ],
          },
        },
      ],
      steps: [{ kind: "attempt", candidate: 0, atMs: 1 }],
    };
    render(
      <I18nextProvider i18n={locale}>
        <RoutingStage
          row={trace}
          layout={layout}
          now={now}
          liveObservations
          accountName={(c) => c.providerName}
          animate={false}
          replay={false}
          speed={1}
        />
      </I18nextProvider>,
    );
    const seat = document.querySelector(".rt-accts li:not(.rt-sub)")!;
    expect(seat.querySelector(".rt-seat-status")).toHaveTextContent(
      "4 天后重置",
    );
    expect(seat.getAttribute("title")).toContain("4 天后重置");
    expect(seat).not.toHaveTextContent("88 小时");
  },
);

it("resolves a renamed supplier's icon by its public identity while retaining execution identity", () => {
  show({
    row: {
      ...row,
      steps: [attempt(0)],
      candidates: [
        {
          ...row.candidates[0],
          providerId: "immutable-owner",
          sourceProviderId: "renamed-supplier",
        },
      ],
    },
    upstreams: [
      {
        schemaVersion: 1,
        id: "renamed-supplier",
        name: "Configured supplier",
        revision: 2,
        hasApiKey: true,
        icon: "deepseek",
        source: { kind: "codex" },
      },
    ],
  });
  expect(document.querySelector(".rt-seat-icon .lucide-box")).toBeNull();
  expect(
    document.querySelector('.rt-seat-icon [title="Configured supplier"] svg'),
  ).not.toBeNull();
});

it.each(["responsive", "compact"] as const)(
  "distinguishes same-named providers in the %s stage without a catalog",
  (layout) => {
    const candidates = ["supplier-a", "supplier-b"].map((providerId) => ({
      providerId,
      providerName: "Synthetic relay",
      model: "shared-model",
    }));
    show({
      layout,
      row: { ...row, candidates, steps: [attempt(0), attempt(1)] },
    });
    const seats = document.querySelectorAll(".rt-accts li:not(.rt-sub)");
    expect(seats).toHaveLength(2);
    candidates.forEach((candidate, index) => {
      const label = `Synthetic relay · ${candidate.providerId}`;
      expect(seats[index].querySelector(".who")).toHaveTextContent(label);
      expect(seats[index].getAttribute("title")).toContain(label);
    });
  },
);

it("uses the public supplier ID when a configured name is duplicated outside the request", () => {
  show({
    row: {
      ...row,
      steps: [attempt(0)],
      candidates: [
        {
          providerId: "internal-execution-owner",
          sourceProviderId: "supplier-a",
          providerName: "Synthetic relay",
          model: "model-a",
          account: {
            ...row.candidates[0].account!,
            label: "Synthetic key label",
          },
        },
      ],
    },
    upstreams: ["supplier-a", "supplier-b"].map((id, index) => ({
      schemaVersion: 1,
      id,
      name: index ? " SYNTHETIC RELAY " : "Synthetic relay",
      revision: 1,
      hasApiKey: true,
      source: {
        kind: "api",
        baseUrl: "https://fixture.invalid/v1",
        apiFormat: "openai_chat",
        mode: "picked",
        models: [],
        catalog: [],
        groupsOnly: false,
      },
    })),
  });
  const seat = document.querySelector(".rt-accts li:not(.rt-sub)")!;
  expect(seat.querySelector(".who")).toHaveTextContent(
    "Synthetic relay · supplier-a",
  );
  expect(seat.getAttribute("title")).toContain("Synthetic relay · supplier-a");
  expect(seat.outerHTML).not.toContain("internal-execution-owner");
  expect(seat).not.toHaveTextContent("Synthetic key label");
});

it("does not treat one supplier's models, effort variants or execution identities as duplicate providers", () => {
  show({
    row: {
      ...allSeatsRow,
      candidates: ["model-a", "model-b", "model-b"].map((model, index) => ({
        providerId: `execution-owner-${index}`,
        sourceProviderId: "supplier-a",
        providerName: "Synthetic relay",
        model,
        fixedEffort: index === 2 ? "high" : undefined,
      })),
    },
    upstreams: [
      {
        schemaVersion: 1,
        id: "supplier-a",
        name: "Synthetic relay",
        revision: 1,
        hasApiKey: false,
        source: { kind: "codex" },
      },
    ],
  });
  expect(document.querySelectorAll(".rt-accts li:not(.rt-sub)")).toHaveLength(
    3,
  );
  for (const label of document.querySelectorAll(".rt-accts .who")) {
    expect(label.textContent).toBe("Synthetic relay");
  }
});

it("distinguishes same-named providers across concurrent requests", () => {
  const older: RoutingTrace = {
    ...row,
    steps: [attempt(0)],
    candidates: [
      {
        providerId: "supplier-a",
        providerName: "Synthetic relay",
        model: "model-a",
      },
    ],
  };
  const latest: RoutingTrace = {
    ...older,
    id: "newer-request",
    candidates: [
      {
        providerId: "supplier-b",
        providerName: "Synthetic relay",
        model: "model-a",
      },
    ],
  };
  show({ row: latest, concurrent: [older, latest], animate: true });
  const labels = [...document.querySelectorAll(".rt-accts .who")].map(
    (label) => label.textContent,
  );
  expect(labels).toHaveLength(2);
  expect(labels).toEqual(
    expect.arrayContaining([
      "Synthetic relay · supplier-a",
      "Synthetic relay · supplier-b",
    ]),
  );
});

it("preserves configured account and key labels when their providers have duplicate names", () => {
  show({
    row: {
      ...allSeatsRow,
      candidates: row.candidates.map((candidate, index) => ({
        ...candidate,
        providerName: "Synthetic relay",
        account: { ...candidate.account!, label: `Synthetic seat ${index}` },
      })),
    },
  });
  expect(document.querySelectorAll(".rt-accts .who")).toHaveLength(3);
  for (const [index, label] of [
    ...document.querySelectorAll(".rt-accts .who"),
  ].entries()) {
    expect(label.textContent).toBe(`Synthetic seat ${index}`);
  }
});

it.each(APP_IDS)(
  "keeps a direct %s model beside a collapsible route group",
  (agent) => {
    const direct: RoutingTrace = {
      ...row,
      id: "direct-request",
      agent,
      groupName: "Direct model",
      strategy: "direct",
      model: "direct-model",
      candidates: [
        {
          providerId: "direct",
          providerName: "Synthetic direct",
          model: "direct-model",
        },
      ],
      steps: [attempt(0)],
    };
    const { container } = show({ sources: [row, direct] });
    const seats = container.querySelector<HTMLElement>(".rt-accts")!;
    const headers = seats.querySelectorAll(".rt-sub");
    expect(headers).toHaveLength(1);
    expect(headers[0]).toHaveTextContent("Research");
    const directSeat = within(seats).getByText("direct-model").closest("li");
    expect(directSeat).not.toHaveAttribute("data-parent-sub");
    expect(directSeat).toHaveStyle("--depth: 0");
    fireEvent.click(headers[0]);
    expect(seats.querySelectorAll("li:not(.rt-sub)")).toHaveLength(1);
    expect(directSeat).toBeVisible();
  },
);

it("groups candidates under route headers and assigns distinct agent hues when multiple routes are active", () => {
  const other: RoutingTrace = {
    ...row,
    id: "other-route",
    agent: "claude",
    groupName: "Long context",
    candidates: [
      {
        providerId: "other-prov",
        providerName: "OpenRouter",
        model: "google/gemini-3.1-pro",
      },
    ],
    steps: [{ kind: "attempt", candidate: 0, atMs: 1 }],
  };
  const { container } = show({
    row,
    sources: [row, other],
  });

  const wayHeaders = container.querySelectorAll(".rt-accts li.rt-sub");
  expect(wayHeaders).toHaveLength(2);
  expect(wayHeaders[0]).toHaveTextContent("Research");
  expect(wayHeaders[1]).toHaveTextContent("Long context");
  expect(
    container.querySelectorAll(".rt-accts li:not(.rt-sub) .rt-seat-dot"),
  ).toHaveLength(4);

  const sourceNodes = [
    ...container.querySelectorAll<HTMLElement>(".rt-src.has-agent"),
  ];
  expect(sourceNodes).toHaveLength(2);
  const hues = sourceNodes.map((node) =>
    node.style.getPropertyValue("--rt-agent"),
  );
  expect(hues[0]).not.toBe("");
  expect(hues[1]).not.toBe("");
  expect(hues[0]).not.toBe(hues[1]);
});

it("renders classification difficulty and failure badges in responsive, compact, and idle stages", () => {
  const easyView = show({
    row: {
      ...row,
      state: "completed",
      classificationOutcome: "matched",
      classificationResult: "easy",
      steps: [
        { kind: "attempt", candidate: 1, atMs: 1 },
        { kind: "completed", candidate: 1, atMs: 20, status: 200 },
      ],
    },
  });
  const easyBadge = easyView.container.querySelector(".rt-sub .rt-cls-badge");
  expect(easyBadge).toHaveAttribute("data-classification-tone", "easy");
  expect(easyBadge).toHaveTextContent("routingPage.classificationBadge.easy");
  expect(easyBadge).toHaveAttribute(
    "title",
    "routingPage.classificationResult.easy",
  );
  easyView.unmount();

  const hardCompact = show({
    layout: "compact",
    row: {
      ...row,
      state: "completed",
      classificationOutcome: "matched",
      classificationResult: "hard",
      steps: [
        { kind: "attempt", candidate: 1, atMs: 1 },
        { kind: "completed", candidate: 1, atMs: 20, status: 200 },
      ],
    },
  });
  const hardBadge = hardCompact.container.querySelector(
    ".rt-accts li:not(.rt-sub) .rt-cls-badge",
  );
  expect(hardBadge).toHaveAttribute("data-classification-tone", "hard");
  expect(hardBadge).toHaveTextContent("routingPage.classificationBadge.hard");
  hardCompact.unmount();

  const failedIdle = show({
    row: {
      ...row,
      candidates: [],
      steps: [],
      state: "failed",
      status: 502,
      classificationOutcome: "timeout",
    },
  });
  const failBadge = failedIdle.container.querySelector(
    ".rt-accts li.idle .rt-cls-badge",
  );
  expect(failBadge).toHaveAttribute("data-classification-tone", "timeout");
  expect(failBadge).toHaveTextContent(
    "routingPage.classificationBadge.timeout",
  );
  expect(failBadge).toHaveAttribute(
    "title",
    "routingPage.classificationOutcome.timeout",
  );
});

it.each(APP_IDS)(
  "groups provider variants for %s without losing the chosen attempt",
  (agent) => {
    const candidates = ["model-a", "model-a", "model-b", "model-b"].map(
      (model, i) => ({
        ...row.candidates[0],
        model,
        account: {
          ...row.candidates[0].account!,
          model,
          kind: "provider" as const,
          id: `synthetic-${i % 2}`,
        },
      }),
    );
    const trace = {
      ...row,
      agent,
      candidates,
      state: "completed" as const,
      steps: [
        attempt(1),
        { kind: "completed" as const, candidate: 1, atMs: 1 },
      ],
      classificationOutcome: "no_user_text",
    };
    for (const layout of ["responsive", "compact"] as const) {
      const view = show({ row: trace, layout });
      expect(view.container.querySelectorAll(".rt-seat-status")).toHaveLength(
        2,
      );
      expect(view.container.querySelector(".rt-seat-status")).toHaveTextContent(
        "routingPage.seatAnswered",
      );
      expect(view.container.querySelector(".rt-cls-badge")).toHaveAttribute(
        "data-classification-tone",
        "neutral",
      );
      view.unmount();
    }
  },
);

it("does not borrow a classifier failure for an unclassified continuation", () => {
  const older = {
    ...row,
    state: "completed" as const,
    classificationOutcome: "timeout",
  };
  const next = {
    ...row,
    id: "next",
    startedAt: now,
    candidates: row.candidates.slice(0, 1),
    steps: [{ kind: "pinned" as const, atMs: 0 }, attempt(0)],
  };
  const view = show({ row: older, sources: [older], animate: true });
  view.rerender(
    <RoutingStage
      row={next}
      sources={[next]}
      concurrent={[next, older]}
      accountName={(candidate) => candidate.providerName}
      animate
      replay={false}
      speed={1}
    />,
  );
  expect(view.container.querySelector(".rt-sub .rt-cls-badge")).toBeNull();
});

it("shows a concurrent single classification badge on the group header, per seat when tones differ, and on cancelled compact seats", () => {
  const pinnedForeground: RoutingTrace = {
    ...row,
    id: "pinned-fg",
    startedAt: now,
    state: "streaming",
    steps: [
      { kind: "pinned", candidate: 0, atMs: 0 },
      attempt(0),
      { kind: "connected", candidate: 0, atMs: 10, status: 200 },
    ],
  };
  const easyConcurrent: RoutingTrace = {
    ...row,
    id: "easy-bg",
    startedAt: now - 500,
    state: "streaming",
    steps: [
      attempt(1),
      { kind: "connected", candidate: 1, atMs: 10, status: 200 },
    ],
    classificationOutcome: "matched",
    classificationResult: "easy",
  };
  const view = show({
    row: pinnedForeground,
    sources: [pinnedForeground, easyConcurrent],
    concurrent: [pinnedForeground, easyConcurrent],
    animate: true,
  });
  const headerBadge = view.container.querySelector(".rt-sub .rt-cls-badge");
  expect(headerBadge).toHaveAttribute("data-classification-tone", "easy");
  expect(headerBadge).toHaveTextContent("routingPage.classificationBadge.easy");
  expect(
    view.container.querySelectorAll("li[data-parent-sub] .rt-cls-badge"),
  ).toHaveLength(0);

  const hardForeground: RoutingTrace = {
    ...pinnedForeground,
    id: "hard-fg",
    classificationOutcome: "matched",
    classificationResult: "hard",
  };
  view.rerender(
    <RoutingStage
      row={hardForeground}
      sources={[hardForeground, easyConcurrent]}
      concurrent={[hardForeground, easyConcurrent]}
      accountName={(candidate) => candidate.providerName}
      animate
      replay={false}
      speed={1}
    />,
  );
  const seatBadges = view.container.querySelectorAll(
    "li[data-parent-sub] .rt-cls-badge",
  );
  expect(seatBadges).toHaveLength(2);
  expect(seatBadges[0]).toHaveAttribute("data-classification-tone", "hard");
  expect(seatBadges[1]).toHaveAttribute("data-classification-tone", "easy");

  const easyCancelled: RoutingTrace = {
    ...easyConcurrent,
    id: "easy-cancelled",
    state: "cancelled",
    steps: [attempt(1), { kind: "cancelled", candidate: 1, atMs: 50 }],
  };
  view.rerender(
    <RoutingStage
      row={easyCancelled}
      accountName={(candidate) => candidate.providerName}
      layout="compact"
      animate
      replay={false}
      speed={1}
    />,
  );
  const cancelledBadges = view.container.querySelectorAll(".rt-cls-badge");
  expect(cancelledBadges).toHaveLength(1);
  expect(cancelledBadges[0]).toHaveAttribute(
    "data-classification-tone",
    "easy",
  );
  expect(cancelledBadges[0]).toHaveTextContent(
    "routingPage.classificationBadge.easy",
  );
  view.unmount();
});

it("shows cooldown instead of answering after a candidate returns 429 and waits on failover", () => {
  const coolingAccount = {
    ...row.candidates[0].account!,
    restUntil: now / 1000 + 30,
  };
  const rateLimited: RoutingTrace = {
    ...row,
    state: "routing",
    candidates: [
      { ...row.candidates[0], account: coolingAccount },
      row.candidates[1],
    ],
    steps: [
      { kind: "attempt", candidate: 0, atMs: 1 },
      { kind: "rejected", candidate: 0, atMs: 20, status: 429 },
    ],
  };
  const view = show({
    row: rateLimited,
    now,
    liveObservations: true,
    currentAccounts: [coolingAccount],
    animate: true,
  });
  const firstSeat = view.container.querySelectorAll(
    ".rt-accts li:not(.rt-sub)",
  )[0];
  expect(firstSeat).toHaveTextContent("routingPage.seatResting");
  expect(firstSeat).toHaveTextContent("429");
  expect(firstSeat).not.toHaveTextContent("routingPage.seatAnswering");
  expect(firstSeat).not.toHaveClass("replying");

  const failingOver: RoutingTrace = {
    ...rateLimited,
    steps: [...rateLimited.steps, { kind: "attempt", candidate: 1, atMs: 25 }],
  };
  view.rerender(
    <RoutingStage
      row={failingOver}
      accountName={(candidate) => candidate.providerName}
      now={now}
      liveObservations
      currentAccounts={[coolingAccount]}
      concurrent={[rateLimited]}
      animate
      replay={false}
      speed={1}
    />,
  );
  const seats = view.container.querySelectorAll(".rt-accts li:not(.rt-sub)");
  expect(seats[0]).toHaveTextContent("routingPage.seatResting");
  expect(seats[0]).not.toHaveTextContent("routingPage.seatAnsweringOther");
  expect(seats[1]).toHaveTextContent("routingPage.awaitingUpstream");
  expect(seats[1]).not.toHaveTextContent("routingPage.seatAnswering");
});
