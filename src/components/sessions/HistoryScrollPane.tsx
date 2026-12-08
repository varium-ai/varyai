import { useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowUp } from "lucide-react";
import { useTranslation } from "react-i18next";

export function HistoryScrollPane({
  children,
  sessionKey,
  kind = "detail",
}: {
  children: ReactNode;
  sessionKey?: string;
  kind?: "detail" | "list";
}) {
  const { t } = useTranslation();
  const paneRef = useRef<HTMLElement>(null);
  const [scrolled, setScrolled] = useState(false);

  useEffect(() => {
    const pane = paneRef.current;
    const columns = pane?.parentElement;
    if (!pane || !columns) return;

    const onScroll = () => {
      setScrolled(
        pane.scrollTop > 1 ||
          (columns.scrollTop > 0 &&
            pane.getBoundingClientRect().top <
              columns.getBoundingClientRect().top - 1),
      );
    };
    // The stacked layout scrolls the columns, while the desktop layout scrolls the detail pane.
    pane.addEventListener("scroll", onScroll);
    columns.addEventListener("scroll", onScroll);
    pane.scrollTop = 0;
    onScroll();
    return () => {
      pane.removeEventListener("scroll", onScroll);
      columns.removeEventListener("scroll", onScroll);
    };
  }, [sessionKey]);

  function backToTop() {
    const pane = paneRef.current;
    const columns = pane?.parentElement;
    if (!pane || !columns) return;
    pane.scrollTop = 0;
    if (columns.scrollTop > 0) {
      columns.scrollTop += Math.min(
        0,
        pane.getBoundingClientRect().top - columns.getBoundingClientRect().top,
      );
    }
    pane.focus({ preventScroll: true });
  }

  return (
    <section
      ref={paneRef}
      className={`history-${kind}`}
      aria-label={t(
        kind === "detail" ? "sessionHistory.details" : "workspaceNav.sessions",
      )}
      tabIndex={-1}
    >
      {children}
      {scrolled && (
        <div className="history-detail-back">
          <button
            type="button"
            className="history-control"
            aria-label={t("sessionHistory.backToTop")}
            title={t("sessionHistory.backToTop")}
            onClick={backToTop}
          >
            <ArrowUp size={16} aria-hidden />
          </button>
        </div>
      )}
    </section>
  );
}
