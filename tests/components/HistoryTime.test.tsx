import { act, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import {
  HistoryTime,
  relativeHistoryTime,
  useHistoryClock,
} from "@/components/sessions/HistoryTime";

afterEach(() => vi.useRealTimers());

it("uses elapsed whole units and never labels recent past messages as future", () => {
  const now = Date.parse("2026-12-15T04:00:00Z");
  expect(relativeHistoryTime(now / 1000 - 90, "en", now)).toBe("1 minute ago");
  expect(relativeHistoryTime(now / 1000 - 3599, "en", now)).toBe(
    "59 minutes ago",
  );
  expect(relativeHistoryTime(now / 1000 - 86399, "en", now)).toBe(
    "23 hours ago",
  );
  expect(relativeHistoryTime(now / 1000 - 1, "en", now)).toBe("this minute");
});

it("advances an idle list clock and refreshes immediately on focus", () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date("2026-12-15T04:00:00Z"));
  const updated = Date.now() / 1000 - 60;
  function Clock() {
    const now = useHistoryClock();
    return <HistoryTime updated={updated} locale="en" now={now} />;
  }
  const { unmount } = render(<Clock />);
  expect(screen.getByText("1 minute ago")).toBeVisible();
  act(() => vi.advanceTimersByTime(60_000));
  expect(screen.getByText("2 minutes ago")).toBeVisible();
  vi.setSystemTime(new Date("2026-12-15T04:10:00Z"));
  act(() => window.dispatchEvent(new Event("focus")));
  expect(screen.getByText("11 minutes ago")).toBeVisible();
  unmount();
  expect(vi.getTimerCount()).toBe(0);
});

it("preserves an absolute instant and exposes the local timezone in its tooltip", () => {
  const updated = Date.parse("2026-12-15T12:00:00+08:00") / 1000;
  const { container } = render(<HistoryTime updated={updated} locale="en" />);
  const time = container.querySelector("time");
  expect(time).toHaveAttribute("datetime", "2026-12-15T04:00:00.000Z");
  expect(time).toHaveAttribute(
    "title",
    new Intl.DateTimeFormat("en", {
      dateStyle: "medium",
      timeStyle: "long",
    }).format(updated * 1000),
  );
});

it.each([0, -1, NaN, Infinity, 1e30])(
  "omits unknown or invalid time %s",
  (updated) => {
    const { container } = render(<HistoryTime updated={updated} locale="en" />);
    expect(container.querySelector("time")).toBeNull();
  },
);
