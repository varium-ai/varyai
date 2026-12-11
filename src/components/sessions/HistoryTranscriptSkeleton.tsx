import { useTranslation } from "react-i18next";
import { ChevronDown, Ellipsis, Play } from "lucide-react";
import { canContinueHistory, type HistoryRow } from "@/lib/api/sessions";
import { HistoryHighlight } from "./HistoryHighlight";
import { HistoryExport } from "./HistoryExport";
import { agentName, basename, historyTitle } from "./historyDisplay";

export function HistoryTranscriptSkeleton({
  row,
  term,
}: {
  row: HistoryRow;
  term?: string;
}) {
  const { t } = useTranslation();
  return (
    <article className="history-article">
      <div className="history-detail-title">
        <div>
          <h2>
            <HistoryHighlight text={historyTitle(t, row)} term={term} />
          </h2>
          <p>
            {agentName(t, row.reference.agent)}
            {row.project && ` · ${basename(row.project)}`}
          </p>
        </div>
        <div className="history-detail-actions" aria-hidden="true">
          {canContinueHistory(row.reference.agent) && (
            <>
              <button className="history-primary" disabled>
                <Play size={14} aria-hidden />
                {t("sessionHistory.continue")}
                <ChevronDown size={14} aria-hidden />
              </button>
              <HistoryExport row={row} revision="" disabled />
            </>
          )}
          <button
            className="history-control"
            aria-label={t("sessionHistory.cleanup.more")}
            disabled
          >
            <Ellipsis size={15} aria-hidden />
          </button>
        </div>
      </div>
      <div
        className="history-transcript-skeleton"
        role="status"
        aria-busy="true"
      >
        <span className="sr-only">{t("common.loading")}</span>
        <div className="history-skeleton-layout" aria-hidden="true">
          <span className="history-skeleton-bar history-skeleton-source" />
          <div className="history-skeleton-message history-skeleton-question">
            <span className="history-skeleton-bar history-skeleton-label" />
            <span className="history-skeleton-bar" />
            <span className="history-skeleton-bar history-skeleton-short" />
          </div>
          <div className="history-skeleton-message">
            <span className="history-skeleton-bar history-skeleton-label" />
            <span className="history-skeleton-bar" />
            <span className="history-skeleton-bar" />
            <span className="history-skeleton-bar history-skeleton-medium" />
            <span className="history-skeleton-bar history-skeleton-paragraph" />
            <span className="history-skeleton-bar" />
            <span className="history-skeleton-bar history-skeleton-short" />
          </div>
        </div>
      </div>
    </article>
  );
}
