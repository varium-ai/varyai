import { useEffect, useRef, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { Maximize, Minus, Plus, X } from "lucide-react";
import { useTranslation } from "react-i18next";

const MIN_ZOOM = 0.25;
const MAX_ZOOM = 4;

export function safeRasterImageUrls(urls: string[]) {
  return urls.filter((url) =>
    /^data:image\/(png|jpeg|gif|webp);base64,[A-Za-z0-9+/=]+$/.test(url),
  );
}

export function safeTranscriptImageUrls(urls: string[]) {
  return urls.filter((url) =>
    /^data:image\/(png|jpeg|gif|webp|svg\+xml);base64,[A-Za-z0-9+/=]+$/.test(
      url,
    ),
  );
}

export function TranscriptImages({
  urls,
  inline = false,
  allowSvg = false,
}: {
  urls: string[];
  inline?: boolean;
  allowSvg?: boolean;
}) {
  const { t } = useTranslation();
  const [selected, setSelected] = useState<{ url: string; index: number }>();
  const opener = useRef<HTMLButtonElement | null>(null);
  const safeUrls =
    allowSvg && !inline
      ? safeTranscriptImageUrls(urls)
      : safeRasterImageUrls(urls);
  const Grid = inline ? "span" : "div";
  return (
    <>
      <Grid className="history-image-grid">
        {safeUrls.map((url, index) => (
          <button
            type="button"
            key={index}
            onClick={(event) => {
              opener.current = event.currentTarget;
              setSelected({ url, index });
            }}
            aria-label={t("sessionHistory.images", { count: index + 1 })}
          >
            <img
              src={url}
              alt={t("sessionHistory.images", { count: index + 1 })}
              loading={url.startsWith("data:image/svg+xml;") ? "eager" : "lazy"}
            />
          </button>
        ))}
      </Grid>
      <Dialog.Root
        open={!!selected}
        onOpenChange={(open) => {
          if (!open) setSelected(undefined);
        }}
      >
        {selected && (
          <ImagePreview
            {...selected}
            onDismiss={() => setSelected(undefined)}
            onReturnFocus={() => {
              if (opener.current?.isConnected)
                opener.current.focus({ preventScroll: true });
            }}
          />
        )}
      </Dialog.Root>
    </>
  );
}

function ImagePreview({
  url,
  index,
  onDismiss,
  onReturnFocus,
}: {
  url: string;
  index: number;
  onDismiss: () => void;
  onReturnFocus: () => void;
}) {
  const { t } = useTranslation();
  const viewport = useRef<HTMLDivElement>(null);
  const image = useRef<HTMLImageElement>(null);
  const close = useRef<HTMLButtonElement>(null);
  const [zoom, setZoom] = useState(1);
  const [fit, setFit] = useState<{ width: number; height: number }>();

  function measure() {
    const pane = viewport.current;
    const img = image.current;
    if (!pane || !img?.naturalWidth || !pane.clientWidth || !pane.clientHeight)
      return;
    const ratio = Math.min(
      1,
      pane.clientWidth / img.naturalWidth,
      pane.clientHeight / img.naturalHeight,
    );
    setFit({
      width: img.naturalWidth * ratio,
      height: img.naturalHeight * ratio,
    });
  }

  useEffect(() => {
    measure();
    const observer = new ResizeObserver(measure);
    if (viewport.current) observer.observe(viewport.current);
    return () => observer.disconnect();
  }, []);

  function changeZoom(delta: number) {
    setZoom((value) => Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, value + delta)));
  }
  function reset() {
    setZoom(1);
    if (viewport.current) {
      viewport.current.scrollTop = 0;
      viewport.current.scrollLeft = 0;
    }
  }

  return (
    <Dialog.Portal>
      <Dialog.Overlay className="history-image-backdrop" />
      <Dialog.Content
        className="history-image-preview"
        aria-describedby={undefined}
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          close.current?.focus({ preventScroll: true });
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          onReturnFocus();
        }}
        onKeyDown={(event) => {
          if (event.altKey || event.ctrlKey || event.metaKey) return;
          if (event.key === "+" || event.key === "=") changeZoom(0.25);
          else if (event.key === "-") changeZoom(-0.25);
          else if (event.key === "0") reset();
          else return;
          event.preventDefault();
        }}
      >
        <Dialog.Close asChild>
          <button
            ref={close}
            type="button"
            className="history-image-close"
            aria-label={t("common.close")}
            title={t("common.close")}
          >
            <X size={20} aria-hidden />
          </button>
        </Dialog.Close>
        <div
          ref={viewport}
          className="history-image-viewport"
          onClick={(event) => {
            const target = event.target;
            if (
              target === event.currentTarget ||
              (target instanceof HTMLElement &&
                target.classList.contains("history-image-canvas"))
            )
              onDismiss();
          }}
        >
          <div
            className="history-image-canvas"
            style={
              fit
                ? { width: fit.width * zoom, height: fit.height * zoom }
                : undefined
            }
          >
            <img
              ref={image}
              src={url}
              alt={t("sessionHistory.images", { count: index + 1 })}
              onLoad={measure}
              draggable={false}
              style={
                fit
                  ? { width: fit.width * zoom, height: fit.height * zoom }
                  : undefined
              }
            />
          </div>
        </div>
        <div className="history-image-toolbar">
          <Dialog.Title className="sr-only">
            {t("sessionHistory.imagePreview")}
          </Dialog.Title>
          <button
            type="button"
            aria-label={t("sessionHistory.imageZoomOut")}
            title={t("sessionHistory.imageZoomOut")}
            disabled={zoom <= MIN_ZOOM}
            onClick={() => changeZoom(-0.25)}
          >
            <Minus size={18} aria-hidden />
          </button>
          <output role="status" aria-live="polite">
            {Math.round(zoom * 100)}%
          </output>
          <button
            type="button"
            aria-label={t("sessionHistory.imageZoomIn")}
            title={t("sessionHistory.imageZoomIn")}
            disabled={zoom >= MAX_ZOOM}
            onClick={() => changeZoom(0.25)}
          >
            <Plus size={18} aria-hidden />
          </button>
          <button
            type="button"
            aria-label={t("sessionHistory.imageFit")}
            title={t("sessionHistory.imageFit")}
            onClick={reset}
          >
            <Maximize size={18} aria-hidden />
          </button>
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  );
}
