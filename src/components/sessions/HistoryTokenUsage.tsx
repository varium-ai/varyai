import { useTranslation } from "react-i18next";
import type { HistoryMetrics } from "@/lib/api/sessions";

export function recordedTokenMetrics(
  primary?: HistoryMetrics,
  fallback?: HistoryMetrics,
) {
  const hasTokens = (metrics?: HistoryMetrics) =>
    [
      metrics?.inputTokens,
      metrics?.outputTokens,
      metrics?.cacheReadTokens,
      metrics?.cacheCreationTokens,
    ].some((value) => value != null);
  return hasTokens(primary) ? primary : fallback;
}

export function HistoryTokenUsage({ metrics }: { metrics?: HistoryMetrics }) {
  const { t, i18n } = useTranslation();
  const counters = [
    metrics?.inputTokens,
    metrics?.outputTokens,
    metrics?.cacheReadTokens,
    metrics?.cacheCreationTokens,
  ];
  if (
    !counters.some((value) => value != null) ||
    counters.some(
      (value) => value != null && (!Number.isSafeInteger(value) || value < 0),
    )
  )
    return null;
  const total = counters.reduce<number>((sum, value) => sum + (value ?? 0), 0);
  if (!Number.isSafeInteger(total) || total <= 0) return null;
  const format = (value: number) => value.toLocaleString(i18n.language || "en");
  return (
    <div
      className="history-token-usage"
      role="group"
      aria-label={t("sessionHistory.tokenUsage")}
    >
      <strong>
        {t("sessionHistory.tokenCount", { amount: format(total) })}
      </strong>
      <ul>
        {counters.map((value, index) =>
          value == null ? null : (
            <li key={index}>
              {t(
                [
                  "sessionHistory.inputTokens",
                  "sessionHistory.outputTokens",
                  "sessionHistory.cacheReadTokens",
                  "sessionHistory.cacheWriteTokens",
                ][index],
                { amount: format(value) },
              )}
            </li>
          ),
        )}
      </ul>
    </div>
  );
}
