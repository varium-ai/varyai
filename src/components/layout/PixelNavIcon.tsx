import type { WorkspaceView } from "./WorkspaceNavigation";

// Filled, grid-aligned shapes keep the single-pixel gaps visible at 16px.
const glyphs: Record<WorkspaceView, string> = {
  agents:
    "M7 1h2v3h4v1h2v8h-2v1H3v-1H1V5h2V4h4z M3 6v6h10V6z M5 8h2v2H5z M9 8h2v2H9z",
  routing: "M1 6h4v4H1z M6 7h1V3h4V1h4v4h-4V4H8v8h3v-1h4v4h-4v-2H7V9H6z",
  providers:
    "M1 1h6v6H1z M3 3v2h2V3z M9 1h6v6H9z M11 3v2h2V3z M1 9h6v6H1z M3 11v2h2v-2z M11 9h2v2h2v2h-2v2h-2v-2H9v-2h2z",
  sessions:
    "M2 2h12v1h1v9h-1v1H7v1H5v1H3v-3H1V3h1z M3 4v7h10V4z M5 6h6v1H5z M5 8h4v1H5z",
  stats: "M1 13h14v2H1z M2 7h3v5H2z M7 3h3v9H7z M12 5h3v7h-3z",
  security:
    "M6 1h4v1h3v1h2v6h-1v2h-2v2h-2v1H9v1H7v-1H6v-1H4v-2H2V9H1V3h2V2h3z M6 4H3v5h1v1h2v2h4v-2h2V9h1V4h-3V3H6z M7 5h2v4H7z M7 10h2v1H7z",
  settings:
    "M1 3h2V1h5v2h7v2H8v2H3V5H1z M5 3h1v2H5z M1 11h7V9h5v2h2v2h-2v2H8v-2H1z M10 11h1v2h-1z",
};

export function PixelNavIcon({ view }: { view: WorkspaceView }) {
  return (
    <svg
      className="pixel-nav-icon"
      viewBox="0 0 16 16"
      aria-hidden="true"
      shapeRendering="crispEdges"
    >
      <path fill="currentColor" fillRule="evenodd" d={glyphs[view]} />
    </svg>
  );
}
