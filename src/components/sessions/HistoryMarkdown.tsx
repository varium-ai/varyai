import Markdown, { defaultUrlTransform, type ExtraProps } from "react-markdown";
import remarkGfm from "remark-gfm";
import { useTranslation } from "react-i18next";
import {
  isValidElement,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { toast } from "sonner";
import {
  HistorySvgCodeBlock,
  sanitizeSvgCodeBlock,
} from "./HistorySvgCodeBlock";
import { settingsApi } from "@/lib/api/settings";
import { splitHistoryMatch } from "./HistoryHighlight";
import { safeRasterImageUrls, TranscriptImages } from "./TranscriptImages";

type Element = NonNullable<ExtraProps["node"]>;

interface MarkdownNode {
  type: string;
  value?: string;
  lang?: string;
  children?: MarkdownNode[];
  position?: { start: { offset?: number }; end: { offset?: number } };
}

// Apply the shared URL boundary pass to GFM bare links while preserving
// destinations explicitly written as Markdown links or angle-bracket autolinks.
function literalLinkText() {
  return (root: MarkdownNode, file: { value: unknown }) => {
    const source = String(file.value);
    function visit(node: MarkdownNode) {
      node.children = node.children?.flatMap((child) => {
        visit(child);
        const start = child.position?.start.offset;
        const end = child.position?.end.offset;
        if (
          child.type === "link" &&
          start !== undefined &&
          end !== undefined &&
          /^https?:\/\//i.test(source.slice(start, end))
        ) {
          return child.children ?? [];
        }
        return [child];
      });
    }
    visit(root);
  };
}

function externalUrl(href: string | undefined) {
  if (!href) return;
  try {
    const url = new URL(href);
    if (url.protocol === "https:" || url.protocol === "http:") return href;
  } catch {
    // Incomplete and relative destinations remain visible as ordinary text.
  }
}

function linkText() {
  function link(element: Element) {
    if (element.tagName === "a" || element.tagName === "pre") return;
    if (element.tagName === "code") {
      const child = element.children[0];
      if (
        element.children.length !== 1 ||
        child.type !== "text" ||
        /\s/.test(child.value) ||
        !externalUrl(child.value)
      )
        return;
    }
    element.children = element.children.flatMap(
      (child): Element["children"] => {
        if (child.type === "element") link(child);
        if (child.type !== "text") return [child];
        const children: Element["children"] = [];
        let offset = 0;
        for (const match of child.value.matchAll(
          /https?:\/\/[^\s<>"'`，。；：！？、（）【】《》]+/giu,
        )) {
          let url = match[0].replace(/[.,;:!?]+$/g, "");
          while (/[)\]}]$/.test(url)) {
            const closing = url.slice(-1);
            const opening = closing === ")" ? "(" : closing === "]" ? "[" : "{";
            if (url.split(closing).length <= url.split(opening).length) break;
            url = url.slice(0, -1);
          }
          if (!externalUrl(url)) continue;
          children.push(
            { type: "text", value: child.value.slice(offset, match.index) },
            {
              type: "element",
              tagName: "a",
              properties: { href: url },
              children: [{ type: "text", value: url }],
            },
          );
          offset = match.index + url.length;
        }
        children.push({ type: "text", value: child.value.slice(offset) });
        return children;
      },
    );
  }
  return (root: { children: { type: string }[] }) => {
    for (const child of root.children)
      if (child.type === "element") link(child as Element);
  };
}

function highlightText(term: string) {
  function mark(element: Element) {
    element.children = element.children.flatMap(
      (child): Element["children"] => {
        if (child.type === "element") mark(child);
        if (child.type !== "text") return [child];
        return splitHistoryMatch(child.value, term).map((value, index) =>
          index % 2 === 0
            ? { type: "text", value }
            : {
                type: "element",
                tagName: "mark",
                properties: {},
                children: [{ type: "text", value }],
              },
        );
      },
    );
  }
  return () => (root: { children: { type: string }[] }) => {
    for (const child of root.children)
      if (child.type === "element") mark(child as Element);
  };
}

function localFilePath(value: string | undefined): string | null {
  if (!value) return null;
  const trimmed = value.trim();
  if (!trimmed || /[\u0000-\u001f\u007f]/.test(trimmed)) return null;
  if (/^file:\/\//i.test(trimmed)) {
    try {
      const u = new URL(trimmed);
      if (u.protocol !== "file:") return null;
      const decoded = decodeURIComponent(u.pathname);
      if (/(^|[\\/])\.\.([\\/]|$)/.test(decoded)) return null;
      return trimmed;
    } catch {
      return null;
    }
  }
  const searchFrom = trimmed.startsWith("\\\\?\\") ? 4 : 0;
  const cut = trimmed.slice(searchFrom).search(/[?#]/);
  const stripped = cut >= 0 ? trimmed.slice(0, searchFrom + cut) : trimmed;
  if (!stripped || stripped.startsWith("//")) return null;
  const isPosixAbs = stripped.startsWith("/");
  const isWinAbs =
    /^[A-Za-z]:[\\/]/.test(stripped) || stripped.startsWith("\\\\?\\");
  if (!isPosixAbs && !isWinAbs) return null;
  if (/(^|[\\/])\.\.([\\/]|$)/.test(stripped)) return null;
  return stripped;
}

function ExternalLink({
  url,
  title,
  children,
}: {
  url: string;
  title?: string;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <a
      href={url}
      title={title}
      onClick={(event) => {
        event.preventDefault();
        void settingsApi.openExternal(url).catch(() => {
          toast.error(t("notifications.openLinkFailed"));
        });
      }}
    >
      {children}
    </a>
  );
}

function LocalFileLink({
  path,
  title,
  children,
}: {
  path: string;
  title?: string;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const [exists, setExists] = useState(false);
  useEffect(() => {
    let active = true;
    setExists(false);
    void settingsApi
      .localFileExists(path)
      .then((ok) => {
        if (active) setExists(Boolean(ok));
      })
      .catch(() => {
        if (active) setExists(false);
      });
    return () => {
      active = false;
    };
  }, [path]);
  if (!exists) return <>{children}</>;
  return (
    <a
      href={path}
      title={title || path}
      onClick={(event) => {
        event.preventDefault();
        void settingsApi.revealLocalFile(path).catch(() => {
          toast.error(t("notifications.openLinkFailed"));
        });
      }}
    >
      {children}
    </a>
  );
}

function extractText(node: ReactNode): string {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(extractText).join("");
  if (isValidElement<{ children?: ReactNode }>(node)) {
    return extractText(node.props.children);
  }
  return "";
}

function svgCodeFromPre(children: ReactNode): string | null {
  const only = Array.isArray(children)
    ? children.length === 1
      ? children[0]
      : null
    : children;
  if (
    !isValidElement<{ className?: string; children?: ReactNode }>(only) ||
    only.type !== "code"
  ) {
    return null;
  }
  const className = only.props.className ?? "";
  if (!/(?:^|\s)language-(?:svg|xml)(?:\s|$)/i.test(className)) {
    return null;
  }
  const raw = extractText(only.props.children);
  return sanitizeSvgCodeBlock(raw) ? raw : null;
}

// Convert standalone SVG documents to the existing isolated preview. Never
// enable raw HTML, and never reinterpret examples inside code or other tags.
function assistantSvgBlocks() {
  return (root: MarkdownNode, file: { value: unknown }) => {
    const source = String(file.value);
    for (const node of root.children ?? []) {
      if (node.type !== "html" && node.type !== "paragraph") continue;
      const position = node.position;
      if (!position) continue;
      const raw = source
        .slice(position.start.offset, position.end.offset)
        .trim();
      if (!/^<svg[\s>]/i.test(raw) || !sanitizeSvgCodeBlock(raw)) continue;
      node.type = "code";
      node.lang = "svg";
      node.value = raw;
      delete node.children;
    }
  };
}

const REMARK_PLUGINS = [
  [remarkGfm, { singleTilde: false }] as const,
  literalLinkText,
];
const ASSISTANT_PLUGINS = [...REMARK_PLUGINS, assistantSvgBlocks];
const DEFAULT_REHYPE_PLUGINS = [linkText];

function markdownUrlTransform(url: string, key: string) {
  return (key === "src" && safeRasterImageUrls([url]).length === 1) ||
    (key === "href" && localFilePath(url) !== null)
    ? url
    : defaultUrlTransform(url);
}

export function HistoryMarkdown({
  text,
  term,
  assistant = false,
}: {
  text: string;
  assistant?: boolean;
  term?: string;
}) {
  const { t } = useTranslation();
  const rehypePlugins = useMemo(
    () => (term ? [linkText, highlightText(term)] : DEFAULT_REHYPE_PLUGINS),
    [term],
  );
  const components = useMemo(
    () => ({
      img: ({ src, alt }: { src?: string; alt?: string }) => {
        if (
          typeof src === "string" &&
          safeRasterImageUrls([src]).length === 1
        ) {
          return <TranscriptImages urls={[src]} inline />;
        }
        if (assistant && src) {
          // A remote reference is a user-initiated link, never a network image.
          const url = externalUrl(src);
          if (url)
            return (
              <ExternalLink url={url}>
                {alt || new URL(url).hostname}
              </ExternalLink>
            );
          const local = localFilePath(src);
          if (local) return <LocalFileLink path={local}>{local}</LocalFileLink>;
          if (
            !/^(?:[a-z][a-z\d+.-]*:|\/\/)/i.test(src) &&
            /\.(?:svg|png|jpe?g|gif|webp)$/i.test(src)
          ) {
            return <code>{src}</code>;
          }
        }
        return (
          <small className="history-image-unavailable">
            {t("sessionHistory.imagesUnavailable", { count: 1 })}
          </small>
        );
      },
      pre: ({ children }: { children?: ReactNode }) => {
        const svg = svgCodeFromPre(children);
        if (svg !== null) {
          return (
            <HistorySvgCodeBlock code={svg}>{children}</HistorySvgCodeBlock>
          );
        }
        return <pre>{children}</pre>;
      },
      table: ({ children }: { children?: ReactNode }) => (
        <div className="history-table-scroll" tabIndex={0}>
          <table>{children}</table>
        </div>
      ),
      a: ({
        href,
        title,
        children,
      }: {
        href?: string;
        title?: string;
        children?: ReactNode;
      }) => {
        const url = externalUrl(href);
        if (url) {
          return (
            <ExternalLink url={url} title={title}>
              {children}
            </ExternalLink>
          );
        }
        const local = localFilePath(href);
        if (local) {
          return (
            <LocalFileLink path={local} title={title}>
              {children}
            </LocalFileLink>
          );
        }
        return <>{children}</>;
      },
    }),
    [t, assistant],
  );
  return (
    <div className="history-markdown">
      <Markdown
        remarkPlugins={
          (assistant ? ASSISTANT_PLUGINS : REMARK_PLUGINS) as never
        }
        skipHtml
        urlTransform={markdownUrlTransform}
        components={components}
        rehypePlugins={rehypePlugins}
      >
        {text}
      </Markdown>
    </div>
  );
}
