import { afterEach, expect, it, vi } from "vitest";
import {
  formatDownloadBytes,
  trackDownloadSpeed,
} from "@/lib/downloadProgress";

afterEach(() => vi.useRealTimers());

it.each([
  [0, "0 B"],
  [1536, "1.5 KB"],
  [205 * 1024 ** 2, "205 MB"],
  [1.5 * 1024 ** 3, "1.5 GB"],
  [null, "—"],
  [-1, "—"],
  [NaN, "—"],
] as const)("formats %s bytes as %s", (bytes, expected) => {
  expect(formatDownloadBytes(bytes)).toBe(expected);
});

it("samples byte deltas per second, including stalls and restarts", () => {
  vi.useFakeTimers({ toFake: ["performance", "setInterval", "clearInterval"] });
  const report = vi.fn();
  const meter = trackDownloadSpeed(report);
  meter.record(1024);
  vi.advanceTimersByTime(500);
  meter.record(2048);
  meter.record(3072);
  vi.advanceTimersByTime(500);
  expect(report).toHaveBeenLastCalledWith(2048);
  vi.advanceTimersByTime(1000);
  expect(report).toHaveBeenLastCalledWith(0);
  meter.record(8192);
  meter.record(512);
  meter.record(1024);
  vi.advanceTimersByTime(1000);
  expect(report).toHaveBeenLastCalledWith(512);
  meter.stop();
  report.mockClear();
  vi.advanceTimersByTime(2000);
  expect(report).not.toHaveBeenCalled();
});
