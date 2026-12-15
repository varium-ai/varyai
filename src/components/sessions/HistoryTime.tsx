import { useEffect, useState } from "react";

export function useHistoryClock() {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const update = () => setNow(Date.now());
    const timer = window.setInterval(update, 60_000);
    window.addEventListener("focus", update);
    document.addEventListener("visibilitychange", update);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", update);
      document.removeEventListener("visibilitychange", update);
    };
  }, []);
  return now;
}

export function relativeHistoryTime(
  seconds: number,
  locale: string,
  now = Date.now(),
) {
  const elapsed = seconds - now / 1000;
  const unit =
    Math.abs(elapsed) < 3600
      ? "minute"
      : Math.abs(elapsed) < 86400
        ? "hour"
        : "day";
  const divisor = unit === "minute" ? 60 : unit === "hour" ? 3600 : 86400;
  return new Intl.RelativeTimeFormat(locale, { numeric: "auto" }).format(
    Math.trunc(elapsed / divisor),
    unit,
  );
}

export function HistoryTime({
  updated,
  locale,
  now = Date.now(),
}: {
  updated: number;
  locale: string;
  now?: number;
}) {
  const date = new Date(updated * 1000);
  if (updated <= 0 || !Number.isFinite(date.getTime())) return null;
  return (
    <time
      dateTime={date.toISOString()}
      title={new Intl.DateTimeFormat(locale, {
        dateStyle: "medium",
        timeStyle: "long",
      }).format(date)}
    >
      {relativeHistoryTime(updated, locale, now)}
    </time>
  );
}
