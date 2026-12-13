import { useTranslation } from "react-i18next";

export function HistoryListSkeleton() {
  const { t } = useTranslation();
  return (
    <div className="history-list-skeleton" role="status" aria-busy="true">
      <span className="sr-only">{t("common.loading")}</span>
      <div aria-hidden="true">
        {Array.from({ length: 6 }, (_, index) => (
          <div className="history-list-skeleton-card" key={index}>
            <div className="history-card-top">
              <span className="history-skeleton-bar history-list-skeleton-icon" />
              <span
                className={`history-skeleton-bar ${index % 2 ? "history-skeleton-medium" : ""}`}
              />
              <span className="history-skeleton-bar history-list-skeleton-time" />
            </div>
            <span className="history-skeleton-bar history-list-skeleton-meta" />
          </div>
        ))}
      </div>
    </div>
  );
}
