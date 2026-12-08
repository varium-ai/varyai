import Markdown, { type ExtraProps } from "react-markdown";
import { splitHistoryMatch } from "./HistoryHighlight";

type Element = NonNullable<ExtraProps["node"]>;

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
  return (
    <div className="history-markdown">
      <Markdown
        skipHtml
        disallowedElements={["img", "a"]}
        unwrapDisallowed
        rehypePlugins={term ? [highlightText(term)] : []}
      >
        {text}
      </Markdown>
    </div>
  );
}
