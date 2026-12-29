import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { RoutingTrace } from "@/lib/api/routingTrace";
import { RoutingPackets } from "@/components/routing/RoutingPackets";
import { APP_IDS } from "@/config/appConfig";

const request: RoutingTrace = {
  id: "synthetic-flight",
  startedAt: Date.now(),
  agent: "claude-desktop",
  model: "synthetic/model",
  groupName: "Synthetic",
  strategy: "ordered",
  state: "routing",
  durationMs: 10,
  candidates: [
    { providerId: "a", providerName: "Synthetic A", model: "a" },
    { providerId: "b", providerName: "Synthetic B", model: "b" },
  ],
  steps: [{ kind: "attempt", atMs: 5, candidate: 0 }],
};
const paths = ["M0,0 L100,0", "M100,0 L200,0", "M100,0 L200,100"];
let callbacks: Map<number, FrameRequestCallback>;
let frameId: number;
let now: number;
let hidden = false;
let reduced = false;
let motionChange: ((event: MediaQueryListEvent) => void) | undefined;

function frame(elapsed: number) {
  now += elapsed;
  act(() => {
    const pending = [...callbacks.values()];
    callbacks.clear();
    pending.forEach((callback) => callback(now));
  });
}
function finishFlights() {
  for (let count = 0; count < 12; count++) frame(400);
}
function point(container: HTMLElement) {
  return container.querySelector(".rt-packet");
}
beforeEach(() => {
  callbacks = new Map();
  frameId = 0;
  now = 0;
  hidden = false;
  reduced = false;
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
    callbacks.set(++frameId, callback);
    return frameId;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => callbacks.delete(id));
  vi.spyOn(document, "hidden", "get").mockImplementation(() => hidden);
  vi.stubGlobal("matchMedia", () => ({
    matches: reduced,
    addEventListener: (_name: string, listener: typeof motionChange) => {
      motionChange = listener;
    },
    removeEventListener: vi.fn(),
  }));
  Object.defineProperty(SVGElement.prototype, "getTotalLength", {
    configurable: true,
    value: () => 100,
  });
  Object.defineProperty(SVGElement.prototype, "getPointAtLength", {
    configurable: true,
    value(this: SVGElement, distance: number) {
      const path = this.getAttribute("d");
      return {
        x: path?.startsWith("M100") ? 100 + distance : distance,
        y: path?.endsWith("100") ? distance : 0,
      };
    },
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  delete (SVGElement.prototype as Partial<SVGPathElement>).getTotalLength;
  delete (SVGElement.prototype as Partial<SVGPathElement>).getPointAtLength;
});

it.each([...APP_IDS, "omp"])(
  "signals one gateway crossing for %s despite polling, failover and return traffic",
  (agent) => {
    const arrival = vi.fn();
    const row = { ...request, agent };
    const props = { paths, active: true, onHubArrival: arrival };
    const view = render(<RoutingPackets {...props} row={row} />);
    frame(0);
    frame(600);
    expect(arrival).not.toHaveBeenCalled();
    frame(120);
    expect(arrival).toHaveBeenCalledOnce();
    view.rerender(
      <RoutingPackets
        {...props}
        row={{
          ...row,
          state: "completed",
          steps: [
            ...row.steps,
            { kind: "rejected", atMs: 10, candidate: 0 },
            { kind: "attempt", atMs: 12, candidate: 1 },
            { kind: "completed", atMs: 50, candidate: 1 },
          ],
        }}
      />,
    );
    finishFlights();
    expect(arrival).toHaveBeenCalledOnce();
  },
);

it("signals compact and fast requests but stays still on replay and reduced motion", () => {
  const arrival = vi.fn();
  const props = { paths, active: true, onHubArrival: arrival };
  const view = render(<RoutingPackets {...props} row={request} compact />);
  frame(0);
  frame(420);
  expect(arrival).toHaveBeenCalledOnce();
  const fast = { ...request, id: "fast", state: "completed" as const };
  view.rerender(<RoutingPackets {...props} row={fast} />);
  finishFlights();
  expect(arrival).toHaveBeenCalledTimes(2);
  view.rerender(<RoutingPackets {...props} row={fast} replay />);
  finishFlights();
  reduced = true;
  view.rerender(<RoutingPackets {...props} row={request} />);
  finishFlights();
  expect(arrival).toHaveBeenCalledTimes(2);
});

it("flies a glowing dot through both wires, holds for the real response, and returns after completion", () => {
  const view = render(<RoutingPackets row={request} paths={paths} active />);
  frame(0);
  frame(300);
  expect(point(view.container)?.getAttribute("transform")).toMatch(
    /translate\((?!0 )/,
  );
  expect(view.container.querySelector(".rt-flier,.wing,.body")).toBeNull();
  expect(
    view.container.querySelector(".rt-packet-count,.rt-packet-halo"),
  ).toBeNull();
  finishFlights();
  expect(point(view.container)).toHaveClass("held", "docked");
  expect(point(view.container)).toHaveAttribute(
    "transform",
    "translate(200 0)",
  );
  const held = point(view.container);
  view.rerender(
    <RoutingPackets
      row={{ ...request, durationMs: 2000 }}
      paths={paths}
      active
    />,
  );
  expect(point(view.container)).toBe(held);
  expect(callbacks.size).toBe(0);
  view.rerender(
    <RoutingPackets
      row={{
        ...request,
        state: "completed",
        status: 200,
        steps: [
          ...request.steps,
          { kind: "completed", atMs: 2100, candidate: 0 },
        ],
      }}
      paths={paths}
      active
    />,
  );
  frame(0);
  expect(point(view.container)).toHaveClass("back", "docked");
  expect(point(view.container)).toHaveAttribute(
    "transform",
    "translate(200 0)",
  );
  frame(300);
  expect(point(view.container)).toHaveClass("back");
  expect(point(view.container)).not.toHaveClass("docked");
  expect(point(view.container)).not.toHaveAttribute(
    "transform",
    "translate(200 0)",
  );
  finishFlights();
  expect(point(view.container)).toHaveAttribute("visibility", "hidden");
  expect(callbacks.size).toBe(0);
});

it("shows fast failed requests first observed after completion, without replaying them on every poll", () => {
  const failed: RoutingTrace = {
    ...request,
    state: "failed",
    status: 502,
    steps: [...request.steps, { kind: "failed", atMs: 40, status: 502 }],
  };
  const view = render(<RoutingPackets row={failed} paths={paths} active />);
  frame(0);
  frame(700);
  expect(point(view.container)).toHaveAttribute("visibility", "visible");
  frame(800);
  expect(point(view.container)).toHaveClass("back", "err");
  finishFlights();
  view.rerender(<RoutingPackets row={{ ...failed }} paths={paths} active />);
  expect(point(view.container)).toHaveAttribute("visibility", "hidden");
  expect(callbacks.size).toBe(0);
});

it("returns a rejected attempt to the hub before moving to the next recorded candidate", () => {
  const view = render(<RoutingPackets row={request} paths={paths} active />);
  finishFlights();
  view.rerender(
    <RoutingPackets
      row={{
        ...request,
        steps: [
          ...request.steps,
          { kind: "rejected", atMs: 100, candidate: 0, status: 429 },
          { kind: "attempt", atMs: 101, candidate: 1 },
        ],
      }}
      paths={paths}
      active
    />,
  );
  frame(0);
  frame(300);
  expect(point(view.container)).toHaveClass("back", "err");
  expect(point(view.container)?.getAttribute("transform")).not.toBe(
    "translate(200 100)",
  );
  finishFlights();
  expect(point(view.container)).toHaveClass("held");
  expect(point(view.container)).not.toHaveClass("err");
  expect(point(view.container)).toHaveAttribute(
    "transform",
    "translate(200 100)",
  );
});

it("docks and returns from a non-first attempt without following invalid or skipped destinations", () => {
  const trace: RoutingTrace = {
    ...request,
    steps: [
      { kind: "context", candidate: 0, atMs: 1 },
      { kind: "attempt", candidate: 99, atMs: 2 },
      { kind: "attempt", candidate: 1, atMs: 3 },
    ],
  };
  const view = render(<RoutingPackets row={trace} paths={paths} active />);
  finishFlights();
  expect(point(view.container)).toHaveClass("held", "docked");
  expect(point(view.container)).toHaveAttribute(
    "transform",
    "translate(200 100)",
  );
  view.rerender(
    <RoutingPackets
      row={{
        ...trace,
        state: "completed",
        steps: [...trace.steps, { kind: "completed", candidate: 1, atMs: 20 }],
      }}
      paths={paths}
      active
    />,
  );
  frame(0);
  expect(point(view.container)).toHaveClass("back");
  expect(point(view.container)).toHaveAttribute(
    "transform",
    "translate(200 100)",
  );
  finishFlights();
  expect(point(view.container)).toHaveAttribute("visibility", "hidden");
});

it("keeps historical selections still, while explicit replay follows only the supplied steps", () => {
  const old = {
    ...request,
    startedAt: Date.now() - 60000,
    state: "completed" as const,
  };
  const view = render(
    <RoutingPackets row={old} paths={paths} active={false} />,
  );
  expect(callbacks.size).toBe(0);
  expect(point(view.container)).toHaveAttribute("visibility", "hidden");
  view.rerender(
    <RoutingPackets
      row={{ ...old, state: "routing" }}
      paths={paths}
      active
      replay
    />,
  );
  finishFlights();
  expect(point(view.container)).toHaveClass("held");
  view.rerender(
    <RoutingPackets
      row={{ ...old, state: "routing", steps: [] }}
      paths={paths}
      active
      replay
    />,
  );
  finishFlights();
  expect(point(view.container)).toHaveAttribute("transform", "translate(94 0)");
});

it("tracks new wire geometry while held and cancels all work when hidden, reduced, or unmounted", () => {
  const view = render(<RoutingPackets row={request} paths={paths} active />);
  finishFlights();
  view.rerender(
    <RoutingPackets
      row={request}
      paths={["M0,0 L100,0", "M100,0 L200,100"]}
      active
    />,
  );
  expect(point(view.container)).toHaveAttribute(
    "transform",
    "translate(200 100)",
  );
  view.rerender(
    <RoutingPackets row={{ ...request, id: "next" }} paths={paths} active />,
  );
  act(() => {
    hidden = true;
    document.dispatchEvent(new Event("visibilitychange"));
  });
  expect(callbacks.size).toBe(0);
  act(() => {
    hidden = false;
    document.dispatchEvent(new Event("visibilitychange"));
  });
  expect(callbacks.size).toBe(1);
  act(() => {
    reduced = true;
    motionChange?.({ matches: true } as MediaQueryListEvent);
  });
  expect(callbacks.size).toBe(0);
  expect(point(view.container)).toHaveAttribute("visibility", "hidden");
  view.unmount();
  expect(callbacks.size).toBe(0);
});

it("does not schedule motion before layout or when reduced motion was already requested", () => {
  reduced = true;
  const view = render(<RoutingPackets row={request} paths={paths} active />);
  expect(callbacks.size).toBe(0);
  view.rerender(<RoutingPackets row={request} paths={[]} active />);
  expect(point(view.container)).toHaveAttribute("visibility", "hidden");
});

it("finishes an older response while a newer request starts its own flight", () => {
  const view = render(<RoutingPackets row={request} paths={paths} active />);
  finishFlights();
  const first = point(view.container);
  const completed: RoutingTrace = {
    ...request,
    state: "completed",
    durationMs: 2000,
    steps: [...request.steps, { kind: "completed", atMs: 2000, candidate: 0 }],
  };
  const next = { ...request, id: "next-flight" };
  const finished = vi.fn();
  view.rerender(
    <RoutingPackets
      row={next}
      paths={paths}
      flights={[
        { row: completed, paths },
        { row: next, paths },
      ]}
      onFinished={finished}
      active
    />,
  );
  frame(0);
  frame(300);
  const packets = [...view.container.querySelectorAll(".rt-packet")];
  expect(packets).toHaveLength(2);
  expect(packets.includes(first!)).toBe(true);
  expect(first).toHaveClass("back");
  expect(first).toHaveAttribute("visibility", "visible");
  expect(packets.find((packet) => packet !== first)).toHaveAttribute(
    "visibility",
    "visible",
  );
  finishFlights();
  expect(finished).toHaveBeenCalledExactlyOnceWith(request.id);
  expect(packets.find((packet) => packet !== first)).toHaveClass("held");
  const nextPacket = packets.find((packet) => packet !== first);
  const completedNext: RoutingTrace = {
    ...next,
    state: "completed",
    steps: [...next.steps, { kind: "completed", atMs: 2000, candidate: 0 }],
  };
  view.rerender(
    <RoutingPackets
      row={completedNext}
      paths={paths}
      flights={[{ row: completedNext, paths }]}
      onFinished={finished}
      active
    />,
  );
  frame(0);
  frame(300);
  expect(nextPacket).toHaveClass("back");
  expect(nextPacket).toHaveAttribute("visibility", "visible");
});

it.each([
  [24, 124],
  [12, 112],
])(
  "docks concurrent dots at the provider edge for length %i without badges or offsets",
  (length, x) => {
    vi.spyOn(
      SVGElement.prototype as SVGPathElement,
      "getTotalLength",
    ).mockReturnValue(length);
    const flights = Array.from({ length: 12 }, (_, index) => ({
      row: { ...request, id: `synthetic-${index}` },
      paths,
    }));
    const view = render(
      <RoutingPackets paths={paths} flights={flights} active />,
    );
    finishFlights();
    const packets = [...view.container.querySelectorAll(".rt-packet")];
    expect(packets).toHaveLength(12);
    for (const packet of packets) {
      expect(packet).toHaveClass("held", "docked");
      expect(packet).toHaveAttribute("visibility", "visible");
      expect(packet).toHaveAttribute("transform", `translate(${x} 0)`);
    }
    expect(
      view.container.querySelector(
        "text,rect,.rt-packet-count,.rt-packet-halo",
      ),
    ).toBeNull();
    expect(callbacks.size).toBe(0);
  },
);

it("lets a concurrent request return without resetting or hiding another waiting dot", () => {
  const second = { ...request, id: "second-request" };
  const finished = vi.fn();
  const view = render(
    <RoutingPackets
      paths={paths}
      flights={[
        { row: request, paths },
        { row: second, paths },
      ]}
      onFinished={finished}
      active
    />,
  );
  finishFlights();
  const packets = [...view.container.querySelectorAll(".rt-packet")];
  const completed: RoutingTrace = {
    ...second,
    state: "completed",
    steps: [...second.steps, { kind: "completed", atMs: 2000, candidate: 0 }],
  };
  view.rerender(
    <RoutingPackets
      paths={paths}
      flights={[
        { row: request, paths },
        { row: completed, paths },
      ]}
      onFinished={finished}
      active
    />,
  );
  frame(0);
  frame(300);
  expect(packets[1]).toHaveClass("back");
  expect(packets[1]).toHaveAttribute("visibility", "visible");
  expect(packets[0]).toHaveClass("held");
  expect(packets[0]).toHaveAttribute("visibility", "visible");
  expect(packets[0]).toHaveAttribute("transform", "translate(200 0)");
  finishFlights();
  expect(finished).toHaveBeenCalledExactlyOnceWith(second.id);
  view.rerender(
    <RoutingPackets paths={paths} flights={[{ row: request, paths }]} active />,
  );
  expect(point(view.container)).toBe(packets[0]);
  expect(point(view.container)).toHaveAttribute("visibility", "visible");
});

it("uses Magpie's plain 3.5px tray dots and 420/460ms trips without birds or badges", () => {
  const view = render(
    <RoutingPackets row={request} paths={paths} active compact />,
  );
  frame(0);
  frame(420);
  frame(460);
  expect(point(view.container)).toHaveClass("held", "docked");
  expect(point(view.container)).toHaveAttribute(
    "transform",
    "translate(200 0)",
  );
  expect(view.container.querySelector(".pkt")).toHaveAttribute("r", "3.5");
  expect(
    view.container.querySelector(".rt-flier,text,rect,.rt-packet-halo"),
  ).toBeNull();
  view.rerender(
    <RoutingPackets
      row={{ ...request, state: "completed" }}
      paths={paths}
      active
      compact
    />,
  );
  frame(0);
  frame(840);
  expect(point(view.container)).toHaveAttribute("visibility", "hidden");
});

it("repositions every waiting dot on resize and keeps stages independent", () => {
  const second = { ...request, id: "second-request" };
  const view = render(
    <>
      <RoutingPackets
        paths={paths}
        flights={[
          { row: request, paths },
          { row: second, paths },
        ]}
        active
      />
      <RoutingPackets row={request} paths={paths} active compact />
    </>,
  );
  finishFlights();
  const packets = [...view.container.querySelectorAll(".rt-packet")];
  const moved = [paths[0], paths[2]];
  view.rerender(
    <>
      <RoutingPackets
        paths={moved}
        flights={[
          { row: request, paths: moved },
          { row: second, paths: moved },
        ]}
        active
      />
      <RoutingPackets row={request} paths={paths} active compact />
    </>,
  );
  expect(packets[0]).toHaveAttribute("transform", "translate(200 100)");
  expect(packets[1]).toHaveAttribute("transform", "translate(200 100)");
  expect(packets[2]).toHaveAttribute("transform", "translate(200 0)");
  expect(
    packets.every((packet) => packet.getAttribute("visibility") === "visible"),
  ).toBe(true);
});

it("animates a recently completed long request based on its finish time", () => {
  const finished: RoutingTrace = {
    ...request,
    startedAt: Date.now() - 61000,
    durationMs: 60000,
    state: "completed",
    steps: [...request.steps, { kind: "completed", atMs: 60000, candidate: 0 }],
  };
  const view = render(<RoutingPackets row={finished} paths={paths} active />);
  frame(0);
  frame(700);
  expect(point(view.container)).toHaveAttribute("visibility", "visible");
  frame(800);
  expect(point(view.container)).toHaveClass("back");
});

it("returns a cancelled request as a neutral ring rather than an upstream error", () => {
  const view = render(<RoutingPackets row={request} paths={paths} active />);
  finishFlights();
  view.rerender(
    <RoutingPackets
      row={{
        ...request,
        state: "cancelled",
        status: 499,
        steps: [
          ...request.steps,
          { kind: "cancelled", candidate: 0, atMs: 1000, status: 499 },
        ],
      }}
      paths={paths}
      active
    />,
  );
  frame(0);
  frame(300);
  expect(point(view.container)).toHaveClass("back", "cancelled");
  expect(point(view.container)).not.toHaveClass("err");
});
