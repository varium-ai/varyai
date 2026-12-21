import Markdown, { defaultUrlTransform, type ExtraProps } from "react-markdown";
import remarkGfm from "remark-gfm";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { settingsApi } from "@/lib/api/settings";
import { splitHistoryMatch } from "./HistoryHighlight";
import { safeRasterImageUrls, TranscriptImages } from "./TranscriptImages";

type Element = NonNullable<ExtraProps["node"]>;

interface MarkdownNode {
  type: string;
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

export function HistoryMarkdown({
  text,
  term,
}: {
  text: string;
  term?: string;
}) {
  const { t } = useTranslation();
  return (
    <div className="history-markdown">
      <Markdown
        remarkPlugins={[[remarkGfm, { singleTilde: false }], literalLinkText]}
        skipHtml
        urlTransform={(url, key) =>
          key === "src" && safeRasterImageUrls([url]).length === 1
            ? url
            : defaultUrlTransform(url)
        }
        components={{
          img: ({ src }) => {
            if (
              typeof src === "string" &&
              safeRasterImageUrls([src]).length === 1
            ) {
              return <TranscriptImages urls={[src]} inline />;
            }
            return (
              <small className="history-image-unavailable">
                {t("sessionHistory.imagesUnavailable", { count: 1 })}
              </small>
            );
          },
          table: ({ children }) => (
            <div className="history-table-scroll" tabIndex={0}>
              <table>{children}</table>
            </div>
          ),
          a: ({ href, title, children }) => {
            const url = externalUrl(href);
            if (!url) return <>{children}</>;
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
          },
        }}
        rehypePlugins={term ? [linkText, highlightText(term)] : [linkText]}
      >
        {text}
      </Markdown>
    </div>
  );
}
