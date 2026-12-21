import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { HistoryMarkdown } from "@/components/sessions/HistoryMarkdown";
import { settingsApi } from "@/lib/api/settings";

afterEach(() => vi.restoreAllMocks());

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
