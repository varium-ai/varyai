import { useMemo, useState, type ReactNode } from "react";
import { Code2, Eye } from "lucide-react";
import { useTranslation } from "react-i18next";
import { TranscriptImages } from "./TranscriptImages";

const MAX_SVG_BYTES = 512 * 1024;
const SVG_NAMESPACE = "http://www.w3.org/2000/svg";
const SVG_DATA_PREFIX = "data:image/svg+xml;base64,";

const DROPPED_ELEMENTS = new Set([
  "script",
  "foreignobject",
  "iframe",
  "object",
  "embed",
  "audio",
  "video",
  "link",
  "meta",
  "base",
  "set",
  "image",
  "feimage",
]);

const ANIMATION_ELEMENTS = new Set([
  "animate",
  "animatetransform",
  "animatemotion",
]);

const URL_ATTRIBUTES = new Set([
  "href",
  "xlink:href",
  "src",
  "action",
  "formaction",
  "poster",
]);

function hasUnsafeCssUrl(lower: string): boolean {
  let rest = lower;
  while (true) {
    const pos = rest.indexOf("url(");
    if (pos < 0) return false;
    const after = rest.slice(pos + 4);
    const end = after.indexOf(")");
    if (end < 0) return true;
    const target = after
      .slice(0, end)
      .trim()
      .replace(/^["']|["']$/g, "")
      .trim();
    if (!target.startsWith("#")) return true;
    rest = after.slice(end + 1);
  }
}

function sanitizeCss(input: string): string {
  const lower = input.toLowerCase();
  if (
    !lower.includes("url(") &&
    !lower.includes("@import") &&
    !lower.includes("expression(") &&
    !lower.includes("javascript:") &&
    !lower.includes("vbscript:")
  ) {
    return input;
  }
  return input
    .split(";")
    .filter((decl) => {
      const d = decl.trim().toLowerCase();
      return (
        d.length > 0 &&
        !d.includes("@import") &&
        !d.includes("expression(") &&
        !d.includes("javascript:") &&
        !d.includes("vbscript:") &&
        !hasUnsafeCssUrl(d)
      );
    })
    .join(";");
}

function hasUnsafeAnimationTarget(el: Element): boolean {
  for (const attr of Array.from(el.attributes)) {
    if (attr.name.toLowerCase() !== "attributename") continue;
    const target = attr.value.trim().toLowerCase();
    const local = target.split(":").pop() ?? target;
    if (
      local.startsWith("on") ||
      local === "href" ||
      local === "src" ||
      local === "srcdoc" ||
      local === "style" ||
      local === "action" ||
      local === "formaction" ||
      local === "poster"
    ) {
      return true;
    }
  }
  return false;
}

function parseViewBoxSize(value: string): [string, string] | null {
  const nums = value
    .split(/[\s,]+/)
    .map((s) => s.trim())
    .filter(Boolean);
  if (nums.length !== 4) return null;
  const w = Number(nums[2]);
  const h = Number(nums[3]);
  if (!Number.isFinite(w) || !Number.isFinite(h) || w <= 0 || h <= 0) {
    return null;
  }
  return [nums[2], nums[3]];
}

function utf8ToBase64(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  const step = 0x8000;
  for (let i = 0; i < bytes.length; i += step) {
    binary += String.fromCharCode(...bytes.subarray(i, i + step));
  }
  return btoa(binary);
}

/**
 * Sanitize a standalone `<svg>...</svg>` code block for isolated `<img>` display.
 * Keeps declarative SMIL animations on safe visual attributes while stripping scripts,
 * active elements, event handlers, and external references.
 */
export function parseSvgPreview(
  raw: string,
): { dataUrl: string; aspectRatio?: string } | null {
  let trimmed = raw.trim();
  if (!trimmed || trimmed.length > MAX_SVG_BYTES) return null;
  trimmed = trimmed.replace(/^<\?xml\s+[^?]*\?>\s*/, "");
  const lower = trimmed.toLowerCase();
  if (!/^<svg(?:\s|>|\/)/.test(lower) || !lower.endsWith("</svg>")) {
    return null;
  }
  if (
    typeof DOMParser === "undefined" ||
    typeof XMLSerializer === "undefined"
  ) {
    return null;
  }
  const parser = new DOMParser();
  if (
    trimmed.includes("xlink:") &&
    !/^<svg\b[^>]*\sxmlns:xlink\s*=/.test(trimmed)
  ) {
    trimmed = trimmed.replace(
      /^<svg/,
      '$& xmlns:xlink="http://www.w3.org/1999/xlink"',
    );
  }
  let doc = parser.parseFromString(trimmed, "image/svg+xml");
  if (doc.querySelector("parsererror")) return null;
  // Adding xmlns after parsing does not change the children's namespace.
  // WebKit serializes them with xmlns="", producing a blank image.
  if (!doc.documentElement.hasAttribute("xmlns")) {
    doc = parser.parseFromString(
      trimmed.replace(/^<svg/i, `$& xmlns="${SVG_NAMESPACE}"`),
      "image/svg+xml",
    );
  }
  const root = doc.documentElement;
  if (
    root.localName !== "svg" ||
    root.namespaceURI !== SVG_NAMESPACE ||
    doc.querySelector("parsererror")
  )
    return null;

  const walk = (node: Node) => {
    for (const child of Array.from(node.childNodes)) {
      if (child.nodeType === 8 || child.nodeType === 7) {
        child.parentNode?.removeChild(child);
        continue;
      }
      if (child.nodeType !== 1) continue;
      const el = child as Element;
      const local = (el.localName || el.nodeName).toLowerCase();
      if (
        DROPPED_ELEMENTS.has(local) ||
        (ANIMATION_ELEMENTS.has(local) && hasUnsafeAnimationTarget(el))
      ) {
        el.parentNode?.removeChild(el);
        continue;
      }
      if (local === "style") {
        el.textContent = sanitizeCss(el.textContent ?? "");
        continue;
      }
      for (const attr of Array.from(el.attributes)) {
        const lname = attr.name.toLowerCase();
        const vTrim = attr.value.trim();
        const vLower = vTrim.toLowerCase();
        if (
          lname.startsWith("on") ||
          lname === "srcdoc" ||
          (URL_ATTRIBUTES.has(lname) && !vTrim.startsWith("#")) ||
          vLower.includes("javascript:") ||
          vLower.includes("vbscript:")
        ) {
          el.removeAttribute(attr.name);
          continue;
        }
        if (lname === "style") {
          const clean = sanitizeCss(attr.value);
          if (!clean.trim()) el.removeAttribute(attr.name);
          else el.setAttribute(attr.name, clean);
        } else if (hasUnsafeCssUrl(vLower)) {
          el.removeAttribute(attr.name);
        }
      }
      walk(el);
    }
  };

  for (const attr of Array.from(root.attributes)) {
    const lname = attr.name.toLowerCase();
    const vTrim = attr.value.trim();
    const vLower = vTrim.toLowerCase();
    if (
      lname.startsWith("on") ||
      lname === "srcdoc" ||
      (URL_ATTRIBUTES.has(lname) && !vTrim.startsWith("#")) ||
      vLower.includes("javascript:") ||
      vLower.includes("vbscript:") ||
      hasUnsafeCssUrl(vLower)
    ) {
      root.removeAttribute(attr.name);
    }
  }
  walk(root);

  const viewBox = root.getAttribute("viewBox");
  const widthAttr = root.getAttribute("width")?.trim() ?? "";
  if (widthAttr.endsWith("%") && viewBox) {
    const size = parseViewBoxSize(viewBox);
    if (size) {
      root.setAttribute("width", size[0]);
      if (!root.hasAttribute("height")) {
        root.setAttribute("height", size[1]);
      }
    }
  }

  const serialized = new XMLSerializer().serializeToString(root);
  if (serialized.length > MAX_SVG_BYTES) return null;
  const serializedLower = serialized.toLowerCase();
  if (
    serializedLower.includes("<script") ||
    serializedLower.includes("<foreignobject") ||
    serializedLower.includes("javascript:") ||
    serializedLower.includes("vbscript:")
  ) {
    return null;
  }
  let aspectRatio: string | undefined;
  const viewBoxSize = viewBox ? parseViewBoxSize(viewBox) : null;
  if (viewBoxSize) {
    aspectRatio = `${viewBoxSize[0]} / ${viewBoxSize[1]}`;
  } else {
    const rawW = Number.parseFloat(root.getAttribute("width") ?? "");
    const rawH = Number.parseFloat(root.getAttribute("height") ?? "");
    if (
      Number.isFinite(rawW) &&
      Number.isFinite(rawH) &&
      rawW > 0 &&
      rawH > 0 &&
      !widthAttr.endsWith("%") &&
      !(root.getAttribute("height")?.trim().endsWith("%") ?? false)
    ) {
      aspectRatio = `${rawW} / ${rawH}`;
    }
  }

  return {
    dataUrl: `${SVG_DATA_PREFIX}${utf8ToBase64(serialized)}`,
    aspectRatio,
  };
}

export function sanitizeSvgCodeBlock(raw: string): string | null {
  return parseSvgPreview(raw)?.dataUrl ?? null;
}

export function HistorySvgCodeBlock({
  code,
  children,
}: {
  code: string;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const [mode, setMode] = useState<"preview" | "code">("preview");
  const preview = useMemo(() => parseSvgPreview(code), [code]);
  if (!preview) {
    return <pre>{children}</pre>;
  }
  return (
    <div className="history-svg-card">
      <div className="history-svg-toolbar">
        <span className="history-svg-label">SVG</span>
        <div className="history-svg-toggle" role="group" aria-label="SVG">
          <button
            type="button"
            aria-pressed={mode === "preview"}
            onClick={() => setMode("preview")}
          >
            <Eye aria-hidden="true" />
            <span>{t("sessionHistory.svgPreview")}</span>
          </button>
          <button
            type="button"
            aria-pressed={mode === "code"}
            onClick={() => setMode("code")}
          >
            <Code2 aria-hidden="true" />
            <span>{t("sessionHistory.svgCode")}</span>
          </button>
        </div>
      </div>
      {mode === "preview" ? (
        <div
          className="history-svg-preview"
          style={
            preview.aspectRatio
              ? { aspectRatio: preview.aspectRatio }
              : undefined
          }
        >
          <TranscriptImages urls={[preview.dataUrl]} allowSvg />
        </div>
      ) : (
        <pre>{children}</pre>
      )}
    </div>
  );
}
