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
  if (!Number.isSafeInteger(total)) return null;
  const inputCounters = [
    metrics?.inputTokens,
    metrics?.cacheReadTokens,
    metrics?.cacheCreationTokens,
  ];
  const totalInput = inputCounters.every((value) => value != null)
    ? inputCounters.reduce<number>((sum, value) => sum + (value ?? 0), 0)
    : null;
  const complete = counters.every((value) => value != null);
  const format = (value: number) => value.toLocaleString(i18n.language || "en");
  return (
    <div
      className="history-token-usage"
      role="group"
      aria-label={t("sessionHistory.tokenUsage")}
    >
      <strong>
        {t(
          complete
            ? "sessionHistory.tokenCount"
            : "sessionHistory.partialTokenCount",
          { amount: format(total) },
        )}
      </strong>
      <ul>
        {totalInput != null && (
          <li>
            {t("sessionHistory.totalInputTokens", {
              amount: format(totalInput),
            })}
          </li>
        )}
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
      <p className="history-token-formula">
        {t("sessionHistory.inputTokenFormula")}
      </p>
    </div>
  );
}
