import { historyModel } from "./historyDisplay";
import { HistoryTokenUsage, recordedTokenMetrics } from "./HistoryTokenUsage";
import { Terminal, Zap } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { HistoryRoute, HistoryRow } from "@/lib/api/sessions";

export function HistorySource({
  route,
  row,
  project,
}: {
  route?: HistoryRoute;
  row?: HistoryRow;
  project?: string | null;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.language || "en";
  const rate = row?.metrics?.cacheHitRate ?? route?.metrics?.cacheHitRate;
  const saved = row?.metrics?.cacheSavedUsd ?? route?.metrics?.cacheSavedUsd;
  const redactions = row?.metrics?.redactions || route?.metrics?.redactions;
  const { label, provider } = historyModel(row, route);
  const fields = [
    t(route ? "sessionHistory.observed" : "sessionHistory.local"),
    label,
    !provider &&
      row?.modelGateway &&
      t("sessionHistory.unrecordedProviderVia", { gateway: row.modelGateway }),
    rate != null &&
      Number.isFinite(rate) &&
      rate >= 0 &&
      rate <= 1 &&
      t("sessionHistory.cacheHit", {
        rate: rate.toLocaleString(locale, {
          style: "percent",
          maximumFractionDigits: 2,
        }),
      }),
    saved &&
      t("sessionHistory.cacheSavings", {
        amount: Number(saved).toLocaleString(locale, {
          style: "currency",
          currency: "USD",
          currencyDisplay: "narrowSymbol",
          maximumFractionDigits: 8,
        }),
      }),
    redactions && t("sessionHistory.redactionCount", { count: redactions }),
    project,
  ];
  return (
    <div className="history-source">
      {route ? <Zap size={14} /> : <Terminal size={14} />}
      <div className="history-source-details">
        <span>{fields.filter(Boolean).join(" · ")}</span>
        <HistoryTokenUsage
          metrics={recordedTokenMetrics(row?.metrics, route?.metrics)}
        />
      </div>
    </div>
  );
}
