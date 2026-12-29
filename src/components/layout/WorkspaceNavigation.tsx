import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  Command,
  Shuffle,
  Component,
  MessageSquare,
  ChartColumn,
  ScanEye,
  Settings,
} from "lucide-react";
import { CatMark } from "@/components/PixelCat";
import { PixelNavIcon } from "./PixelNavIcon";
import { UpdateBadge } from "@/components/UpdateBadge";
export type WorkspaceView =
  | "agents"
  | "routing"
  | "providers"
  | "sessions"
  | "stats"
  | "security"
  | "settings";
const items = [
  ["agents", Command],
  ["routing", Shuffle],
  ["providers", Component],
  ["sessions", MessageSquare],
  ["stats", ChartColumn],
  ["security", ScanEye],
  ["settings", Settings],
] as const;
export function WorkspaceNavigation({
  view,
  onSelect,
  footer,
}: {
  view: WorkspaceView;
  onSelect: (view: WorkspaceView) => void;
  footer?: ReactNode;
}) {
  const { t, i18n } = useTranslation();
  const sidebar = useRef<HTMLElement>(null);
  const [selection, setSelection] = useState<{
    top: number;
    left: number;
    width: number;
    height: number;
  } | null>(null);

  useLayoutEffect(() => {
    const root = sidebar.current;
    const active = root?.querySelector<HTMLElement>('[aria-current="page"]');
    if (!root || !active) return;

    function measure() {
      if (!active) return;
      const next = {
        top: active.offsetTop,
        left: active.offsetLeft,
        width: active.offsetWidth,
        height: active.offsetHeight,
      };
      setSelection((previous) =>
        previous &&
        previous.top === next.top &&
        previous.left === next.left &&
        previous.width === next.width &&
        previous.height === next.height
          ? previous
          : next,
      );
    }

    // Follow the accepted view, including guarded navigation and resized labels.
    measure();
    const observer =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(measure);
    observer?.observe(root);
    const nav = root.querySelector("nav");
    if (nav) observer?.observe(nav);
    observer?.observe(active);
    window.addEventListener("resize", measure);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [view, i18n.language]);

  return (
    <aside
      ref={sidebar}
      className="workspace-sidebar"
      aria-label={t("workspaceNav.label")}
    >
      {selection && (
        <span
          className="workspace-nav-selection"
          aria-hidden="true"
          style={{
            left: selection.left,
            width: selection.width,
            height: selection.height,
            transform: `translate3d(0px, ${selection.top}px, 0)`,
          }}
        />
      )}
      <button
        className="workspace-brand"
        aria-label="Vary AI"
        onClick={() => onSelect("agents")}
      >
        <CatMark />
        <span>
          Vary<span className="workspace-brand-accent">AI</span>
        </span>
      </button>
      <nav>
        {items.map(([id, Icon]) => (
          <div className="workspace-nav-row" key={id}>
            <button
              aria-label={t(`workspaceNav.${id}`)}
              aria-current={view === id ? "page" : undefined}
              title={t(`workspaceNav.${id}`)}
              onClick={() => onSelect(id)}
              className="workspace-nav-item"
            >
              <Icon aria-hidden="true" strokeWidth={1.75} />
              <PixelNavIcon view={id} />
              <span>{t(`workspaceNav.${id}`)}</span>
            </button>
            {id === "settings" && (
              <UpdateBadge className="workspace-update-badge" />
            )}
          </div>
        ))}
      </nav>
      {footer && <div className="workspace-sidebar-bottom">{footer}</div>}
    </aside>
  );
}
