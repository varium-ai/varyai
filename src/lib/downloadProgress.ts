const units = ["B", "KB", "MB", "GB"];

export function formatDownloadBytes(bytes: number | null): string {
  if (bytes === null || !Number.isFinite(bytes) || bytes < 0) return "—";
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${Number(value.toFixed(unit === 0 ? 0 : 1))} ${units[unit]}`;
}

export function trackDownloadSpeed(report: (bytesPerSecond: number) => void) {
  let lastTime = performance.now();
  let sampled: number | undefined;
  let latest = 0;
  const timer = setInterval(() => {
    const now = performance.now();
    const elapsed = now - lastTime;
    if (elapsed <= 0 || sampled === undefined) return;
    report(((latest - sampled) * 1000) / elapsed);
    sampled = latest;
    lastTime = now;
  }, 1000);
  return {
    record(bytes: number) {
      if (!Number.isFinite(bytes) || bytes < 0) return;
      if (sampled === undefined || bytes < latest) {
        sampled = bytes;
        lastTime = performance.now();
      }
      latest = bytes;
    },
    stop: () => clearInterval(timer),
  };
}
