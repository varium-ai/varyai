import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { HistoryMarkdown } from "@/components/sessions/HistoryMarkdown";
import { parseSvgPreview } from "@/components/sessions/HistorySvgCodeBlock";
import {
  safeRasterImageUrls,
  safeTranscriptImageUrls,
} from "@/components/sessions/TranscriptImages";
import { settingsApi } from "@/lib/api/settings";

afterEach(() => vi.restoreAllMocks());

it("previews SVG code above the former byte limit and strips script elements", () => {
  const label = "a".repeat(512 * 1024);
  const svg = "<svg><script>bad()</script><text>" + label + "</text></svg>";
  const preview = parseSvgPreview(svg);
  expect(preview).not.toBeNull();
  const decoded = atob(preview!.dataUrl.split(",")[1]);
  expect(decoded.includes(label)).toBe(true);
  expect(decoded.includes("<script")).toBe(false);
});

it("renders Markdown tables with headers, code, alignment and search highlights", () => {
  const { container } = render(
    <HistoryMarkdown
      text={
        "| Part | Content | Length |\n| --- | --- | ---: |\n| Prefix | `fixture` | 7 |\n| **Total** | | **7** |"
      }
      term="Prefix"
    />,
  );
  const table = screen.getByRole("table");
  expect(screen.getAllByRole("columnheader")).toHaveLength(3);
  expect(screen.getAllByRole("row")).toHaveLength(3);
  expect(table.querySelector("td code")).toHaveTextContent("fixture");
  expect(table.querySelector("mark")).toHaveTextContent("Prefix");
  expect(table.parentElement).toHaveClass("history-table-scroll");
  expect(container.querySelector("th:last-child")).toHaveStyle({
    textAlign: "right",
  });
});

it("preserves literal table syntax in fenced code and blocks unsafe table links", () => {
  const { container } = render(
    <HistoryMarkdown
      text={
        "```text\n| A | B |\n| --- | --- |\n```\n\n| Link | Value |\n| --- | --- |\n| [Unsafe](javascript:alert(1)) | [Guide](https://example.invalid/guide) |"
      }
    />,
  );
  expect(container.querySelector("pre")).toHaveTextContent("| A | B |");
  expect(screen.getAllByRole("table")).toHaveLength(1);
  expect(screen.queryByRole("link", { name: "Unsafe" })).toBeNull();
  expect(screen.getByRole("link", { name: "Guide" })).toHaveAttribute(
    "href",
    "https://example.invalid/guide",
  );
});

it("links plain URLs inline and keeps surrounding punctuation outside the destination", async () => {
  const open = vi.spyOn(settingsApi, "openExternal").mockResolvedValue();
  const { container } = render(
    <HistoryMarkdown
      text="Visit https://www.baidu.com，then (https://example.invalid/a_(b))."
      term="baidu"
    />,
  );
  const link = screen.getByRole("link", {
    name: /https:\/\/www\.\s*baidu\s*\.com/,
  });
  expect(link).toHaveAttribute("href", "https://www.baidu.com");
  expect(link.querySelector("mark")).toHaveTextContent("baidu");
  expect(link.parentElement?.textContent).toBe(
    "Visit https://www.baidu.com，then (https://example.invalid/a_(b)).",
  );
  expect(
    screen.getByRole("link", { name: "https://example.invalid/a_(b)" }),
  ).toHaveAttribute("href", "https://example.invalid/a_(b)");
  expect(container.querySelectorAll("a")).toHaveLength(2);
  fireEvent.click(link);
  await waitFor(() =>
    expect(open).toHaveBeenCalledWith("https://www.baidu.com"),
  );
});

it("links standalone inline-code URLs while preserving code styling and literal code blocks", () => {
  const { container } = render(
    <HistoryMarkdown
      text={
        "`https://www.baidu.com`\n\n```text\nhttps://www.baidu.com\n```\n\n[https://www.baidu.com](https://example.invalid)\n\nhttps:// https://[invalid"
      }
    />,
  );
  expect(container.querySelectorAll("a")).toHaveLength(2);
  expect(container.querySelector("code a")).toHaveAttribute(
    "href",
    "https://www.baidu.com",
  );
  expect(container.querySelector("a a, pre a")).toBeNull();
});

it("preserves explicit URL destinations containing CJK punctuation while bounding bare URLs", () => {
  render(
    <HistoryMarkdown text="https://example.invalid/path。next [Explicit](https://example.invalid/path，tail) <https://example.invalid/path，tail>" />,
  );
  expect(
    screen.getByRole("link", { name: "https://example.invalid/path" }),
  ).toHaveAttribute("href", "https://example.invalid/path");
  for (const name of ["Explicit", "https://example.invalid/path，tail"]) {
    expect(screen.getByRole("link", { name })).toHaveAttribute(
      "href",
      "https://example.invalid/path%EF%BC%8Ctail",
    );
  }
});

it("keeps formatted link labels in their sentence and highlights only visible text", async () => {
  const open = vi.spyOn(settingsApi, "openExternal").mockResolvedValue();
  const text =
    'Read [**the guide**](https://example.invalid/guide?q=a+b#part "Guide") before continuing.';
  const { container } = render(<HistoryMarkdown text={text} term="GUIDE" />);
  const link = screen.getByRole("link", { name: "the guide" });
  expect(link.parentElement?.tagName).toBe("P");
  expect(link.parentElement?.textContent).toBe(
    "Read the guide before continuing.",
  );
  expect(link).toHaveAttribute(
    "href",
    "https://example.invalid/guide?q=a+b#part",
  );
  expect(link).toHaveAttribute("title", "Guide");
  expect(link.querySelector("strong mark")).toHaveTextContent("guide");
  expect(container.querySelectorAll("a")).toHaveLength(1);
  expect(open).not.toHaveBeenCalled();
  fireEvent.click(link);
  await waitFor(() =>
    expect(open).toHaveBeenCalledWith(
      "https://example.invalid/guide?q=a+b#part",
    ),
  );
  expect(open).toHaveBeenCalledTimes(1);
});

it("supports reference links and autolinks without changing code or fetching images", () => {
  const { container } = render(
    <HistoryMarkdown
      text={
        "See [guide][docs] or <https://example.invalid>.\n\n[docs]: http://example.invalid/docs\n\n`[literal](https://example.invalid/code)`\n\n```md\n[block](https://example.invalid/block)\n```\n\n![remote](https://example.invalid/image.png)"
      }
    />,
  );
  expect(screen.getByRole("link", { name: "guide" })).toHaveAttribute(
    "href",
    "http://example.invalid/docs",
  );
  expect(
    screen.getByRole("link", { name: "https://example.invalid" }),
  ).toHaveAttribute("href", "https://example.invalid");
  expect(
    screen.getByText("[literal](https://example.invalid/code)", {
      selector: "code",
    }),
  ).toBeVisible();
  expect(container.querySelector("pre code")).toHaveTextContent(
    "[block](https://example.invalid/block)",
  );
  expect(container.querySelectorAll("a")).toHaveLength(2);
  expect(container.querySelector("img")).toBeNull();
  expect(screen.getByText("sessionHistory.imagesUnavailable")).toBeVisible();
});

it("renders inline raster Markdown images with preview while keeping unsafe images inert", () => {
  const png = "data:image/png;base64,iVBORw0KGgo=";
  const { container } = render(
    <HistoryMarkdown
      text={`![reply](${png})\n\n![svg](data:image/svg+xml;base64,PHN2Zy8+)\n\n![local](outputs/pelican-bicycle-2d.svg)\n\n![remote](https://example.invalid/image.png)`}
    />,
  );
  const imgs = container.querySelectorAll("img");
  expect(imgs).toHaveLength(1);
  expect(imgs[0]).toHaveAttribute("src", png);
  expect(screen.getAllByText("sessionHistory.imagesUnavailable")).toHaveLength(
    3,
  );
  fireEvent.click(imgs[0].closest("button")!);
  expect(screen.getByRole("dialog")).toBeVisible();
});

it.each([
  "javascript:alert%281%29",
  "data:text/html,test",
  "file:///tmp/fixture",
  "vscode://file/fixture",
  "//example.invalid",
  "/relative",
  "#section",
  "https://",
  "https://[invalid",
])("keeps unsupported destination %s inert", (destination) => {
  const open = vi.spyOn(settingsApi, "openExternal");
  const { container } = render(
    <HistoryMarkdown text={`Before [visible label](${destination}) after.`} />,
  );
  expect(container.textContent).toBe("Before visible label after.");
  expect(container.querySelector("a")).toBeNull();
  expect(open).not.toHaveBeenCalled();
});

it("does not execute raw HTML or lose incomplete Markdown text", () => {
  const { container } = render(
    <HistoryMarkdown
      text={
        '<script>alert(1)</script>\n\n<a href="https://example.invalid">raw</a>\n\nBefore [unfinished]( after.'
      }
    />,
  );
  expect(container.querySelector("script, a, img")).toBeNull();
  expect(container).toHaveTextContent("Before [unfinished]( after.");
});

it("reports opener failures without disclosing the destination or native error", async () => {
  vi.spyOn(settingsApi, "openExternal").mockRejectedValue(
    new Error("synthetic-private-error"),
  );
  const error = vi
    .spyOn(toast, "error")
    .mockImplementation(() => "fixture-toast");
  render(
    <HistoryMarkdown text="[guide](https://example.invalid/private?token=synthetic)" />,
  );
  fireEvent.click(screen.getByRole("link", { name: "guide" }));
  await waitFor(() =>
    expect(error).toHaveBeenCalledWith("notifications.openLinkFailed"),
  );
});

it("allows sanitized base64 SVG data URLs only in transcript image helpers, not Markdown", () => {
  const svgUrl = `data:image/svg+xml;base64,${btoa("<svg viewBox='0 0 10 10'></svg>")}`;
  const rawSvgUrl = "data:image/svg+xml;utf8,<svg></svg>";
  expect(safeRasterImageUrls([svgUrl, rawSvgUrl])).toEqual([]);
  expect(safeTranscriptImageUrls([svgUrl, rawSvgUrl])).toEqual([svgUrl]);
  const { container } = render(<HistoryMarkdown text={`![svg](${svgUrl})`} />);
  expect(container.querySelector("img")).toBeNull();
});

it("reveals existing absolute local file links in the file manager and leaves missing ones inert", async () => {
  const existing = "/Users/fixture/pelican-bicycle.svg";
  const missing = "/Users/fixture/missing.svg";
  vi.spyOn(settingsApi, "localFileExists").mockImplementation(
    async (path) => path === existing,
  );
  const reveal = vi.spyOn(settingsApi, "revealLocalFile").mockResolvedValue();
  const open = vi.spyOn(settingsApi, "openExternal").mockResolvedValue();
  render(
    <HistoryMarkdown
      text={`Open [pelican-bicycle.svg](${existing}) or [missing.svg](${missing}).`}
    />,
  );
  const link = await screen.findByRole("link", { name: "pelican-bicycle.svg" });
  expect(link).toHaveAttribute("title", existing);
  expect(screen.queryByRole("link", { name: "missing.svg" })).toBeNull();
  fireEvent.click(link);
  await waitFor(() => expect(reveal).toHaveBeenCalledWith(existing));
  expect(open).not.toHaveBeenCalled();
});

it("previews fenced XML declarations with local SVG references", () => {
  const svg =
    '<?xml version="1.0" encoding="UTF-8"?>\n<svg><g id="wheel"/><use xlink:href="#wheel"/></svg>';
  const { container } = render(
    <HistoryMarkdown text={"```xml\n" + svg + "\n```"} />,
  );
  expect(container.querySelector("img")).not.toBeNull();
});

it("previews fenced svg code blocks with sanitized SMIL animations and toggles to raw code", () => {
  const svg = [
    '<svg viewBox="0 0 100 100" onload="alert(1)">',
    "<script>alert(1)</script>",
    "<foreignObject><div>html</div></foreignObject>",
    '<circle cx="50" cy="50" r="10">',
    '<animate attributeName="opacity" values="1;0.5;1" dur="1s" repeatCount="indefinite"/>',
    '<animate attributeName="href" values="https://evil.invalid"/>',
    "</circle>",
    "</svg>",
  ].join("");
  const { container } = render(
    <HistoryMarkdown text={`\`\`\`svg\n${svg}\n\`\`\``} />,
  );
  const img = container.querySelector("img");
  expect(img).not.toBeNull();
  const src = img?.getAttribute("src") ?? "";
  expect(src.startsWith("data:image/svg+xml;base64,")).toBe(true);
  const decoded = atob(src.slice("data:image/svg+xml;base64,".length));
  expect(decoded).toContain('attributeName="opacity"');
  expect(decoded).not.toContain("<script");
  expect(decoded).not.toContain("foreignObject");
  expect(decoded).not.toContain("onload");
  expect(decoded).not.toContain("evil.invalid");

  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.svgCode" }),
  );
  expect(container.querySelector("img")).toBeNull();
  expect(container.querySelector("pre code")?.textContent).toContain(
    "<svg viewBox=",
  );

  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.svgPreview" }),
  );
  expect(container.querySelector("img")).not.toBeNull();

  const xml = render(
    <HistoryMarkdown text={"```xml\n<root><item/></root>\n```"} />,
  );
  expect(xml.container.querySelector("img")).toBeNull();
  expect(xml.container.querySelector("pre code")).toHaveTextContent("<root>");
});

it("keeps SVG preview mounted with reserved aspect-ratio across parent rerenders", () => {
  const markdown = [
    "```svg",
    '<svg viewBox="0 0 640 400"><rect width="640" height="400" fill="#87ceeb"/></svg>',
    "```",
  ].join("\n");
  const { container, rerender } = render(<HistoryMarkdown text={markdown} />);
  const preview = container.querySelector(
    ".history-svg-preview",
  ) as HTMLElement | null;
  const img = container.querySelector("img");
  expect(preview).not.toBeNull();
  expect(preview?.style.aspectRatio).toBe("640 / 400");
  expect(img).not.toBeNull();

  rerender(<HistoryMarkdown text={markdown} />);
  expect(container.querySelector(".history-svg-preview")).toBe(preview);
  expect(container.querySelector("img")).toBe(img);
});

it("previews standalone assistant SVG safely and retains unavailable image links", async () => {
  const open = vi.spyOn(settingsApi, "openExternal").mockResolvedValue();
  const { container } = render(
    <HistoryMarkdown
      assistant
      text={[
        "Before",
        '<svg viewBox="0 0 30 20" onload="bad()"><script>bad()</script><circle r="5"/></svg>',
        "![chart](https://example.invalid/plot.svg)",
        "![diagram](outputs/diagram.svg)",
        "After",
      ].join("\n\n")}
    />,
  );
  const preview = container.querySelector(".history-svg-preview img");
  expect(preview).not.toBeNull();
  const decoded = atob(preview!.getAttribute("src")!.split(",")[1]);
  expect(decoded).toContain("circle");
  expect(decoded).not.toContain("bad()");
  expect(container.querySelector("script, img[src^='https:']")).toBeNull();
  expect(container).toHaveTextContent("outputs/diagram.svg");
  expect(open).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("link", { name: "chart" }));
  expect(open).toHaveBeenCalledWith("https://example.invalid/plot.svg");
});

it.each(["standalone", "fenced"])(
  "keeps shapes in the SVG namespace for %s assistant fragments",
  (kind) => {
    const svg =
      '<svg viewBox="0 0 96 60"><g><rect width="96" height="60" fill="#ebe6fe"/></g></svg>';
    const text = kind === "fenced" ? `\`\`\`svg\n${svg}\n\`\`\`` : svg;
    const serializer = vi.spyOn(XMLSerializer.prototype, "serializeToString");
    const { container } = render(<HistoryMarkdown assistant text={text} />);
    const url = container.querySelector("img")!.getAttribute("src")!;
    const decoded = atob(url.split(",")[1]);
    const document = new DOMParser().parseFromString(decoded, "image/svg+xml");
    // WebKit serializes unnamespaced children with xmlns="", unlike jsdom.
    // Check the actual DOM handed to the serializer as well as its output.
    const root = serializer.mock.calls.at(-1)?.[0] as Element;
    expect(root.querySelector("rect")?.namespaceURI).toBe(
      "http://www.w3.org/2000/svg",
    );
    for (const tag of ["svg", "g", "rect"]) {
      expect(document.querySelector(tag)?.namespaceURI).toBe(
        "http://www.w3.org/2000/svg",
      );
    }
  },
);
