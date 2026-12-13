import type { ReactNode } from "react";

export function HistoryStatus({
  title,
  children,
  note,
  actions,
  role = "status",
  tone,
}: {
  title: string;
  children?: ReactNode;
  note?: ReactNode;
  actions?: ReactNode;
  role?: "status" | "alert";
  tone?: "error" | "warning";
}) {
  return (
    <div className="history-transcript-status" role={role}>
      <div className="history-transcript-status-heading">
        <span className="history-transcript-status-marker" aria-hidden="true" />
        <strong data-tone={tone}>{title}</strong>
      </div>
      {children && <div className="history-status-description">{children}</div>}
      {note && <small>{note}</small>}
      {actions && <div className="history-status-actions">{actions}</div>}
    </div>
  );
}
