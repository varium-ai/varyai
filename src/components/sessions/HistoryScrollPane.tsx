import { useEffect, useRef, useState, type ReactNode } from "react";
import { ArrowUp } from "lucide-react";
import { useTranslation } from "react-i18next";

const SCROLLBAR_IDLE_HIDE_MS = 1000;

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

    let hideTimer: ReturnType<typeof setTimeout> | undefined;
    const clearScrollActive = () => {
      if (hideTimer !== undefined) {
        clearTimeout(hideTimer);
        hideTimer = undefined;
      }
      pane.removeAttribute("data-scrolling");
    };
    const markScrollActive = () => {
      pane.setAttribute("data-scrolling", "true");
      if (hideTimer !== undefined) {
        clearTimeout(hideTimer);
      }
      hideTimer = setTimeout(() => {
        hideTimer = undefined;
        pane.removeAttribute("data-scrolling");
      }, SCROLLBAR_IDLE_HIDE_MS);
    };

    const updateScrolled = () => {
      setScrolled(
        pane.scrollTop > 1 ||
          (columns.scrollTop > 0 &&
            pane.getBoundingClientRect().top <
              columns.getBoundingClientRect().top - 1),
      );
    };
    const onPaneScroll = () => {
      updateScrolled();
      markScrollActive();
    };
    // The stacked layout can also scroll its containing columns.
    pane.addEventListener("scroll", onPaneScroll);
    columns.addEventListener("scroll", updateScrolled);
    pane.scrollTop = 0;
    clearScrollActive();
    updateScrolled();
    return () => {
      clearScrollActive();
      pane.removeEventListener("scroll", onPaneScroll);
      columns.removeEventListener("scroll", updateScrolled);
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
      className={`history-${kind}-content history-scroll-content`}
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
