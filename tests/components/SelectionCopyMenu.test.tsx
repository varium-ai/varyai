import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { SelectionCopyMenu } from "@/components/sessions/SelectionCopyMenu";
import { copyText } from "@/lib/clipboard";

vi.mock("@/lib/clipboard", () => ({ copyText: vi.fn() }));
vi.mock("sonner", () => ({ toast: { error: vi.fn() } }));

afterEach(() => {
  window.getSelection()?.removeAllRanges();
  vi.restoreAllMocks();
  vi.mocked(copyText).mockReset();
  vi.mocked(toast.error).mockReset();
});

function select(node: Node, start = 0, end = node.textContent!.length) {
  const range = document.createRange();
  range.setStart(node, start);
  range.setEnd(node, end);
  const selection = window.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
}

it("copies the exact captured selection even after menu interaction changes the live selection", async () => {
  vi.mocked(copyText).mockResolvedValue(undefined);
  render(
    <SelectionCopyMenu>
      <p>{"First line\nSecond line"}</p>
    </SelectionCopyMenu>,
  );
  const paragraph = screen.getByText(/First line/);
  select(paragraph.firstChild!, 2, 17);
  const selected = window.getSelection()!.toString();
  fireEvent.contextMenu(paragraph, { clientX: 50, clientY: 60 });
  const button = screen.getByRole("button", {
    name: "sessionHistory.copySelection",
  });
  window.getSelection()!.removeAllRanges();
  await act(async () => fireEvent.click(button));
  expect(copyText).toHaveBeenCalledExactlyOnceWith(selected);
  expect(button).toHaveAttribute("data-copied", "true");
});

it("handles the application's capture-phase native-menu suppression and dismisses with Escape", () => {
  render(
    <SelectionCopyMenu>
      <p>Selectable fixture</p>
    </SelectionCopyMenu>,
  );
  const paragraph = screen.getByText("Selectable fixture");
  select(paragraph.firstChild!);
  const suppress = (event: Event) => event.preventDefault();
  document.addEventListener("contextmenu", suppress, true);
  try {
    fireEvent.contextMenu(paragraph);
    expect(
      screen.getByRole("button", { name: "sessionHistory.copySelection" }),
    ).toBeInTheDocument();
    fireEvent.keyDown(document, { key: "Escape" });
    expect(
      screen.queryByRole("button", { name: "sessionHistory.copySelection" }),
    ).toBeNull();
  } finally {
    document.removeEventListener("contextmenu", suppress, true);
  }
});

it("does not expose an empty, outside, or unrelated selection", () => {
  render(
    <>
      <p>Outside fixture</p>
      <SelectionCopyMenu>
        <p>Inside fixture</p>
        <p>Other message</p>
      </SelectionCopyMenu>
    </>,
  );
  const inside = screen.getByText("Inside fixture");
  fireEvent.contextMenu(inside);
  expect(screen.queryByRole("button")).toBeNull();
  select(screen.getByText("Outside fixture").firstChild!);
  fireEvent.contextMenu(inside);
  expect(screen.queryByRole("button")).toBeNull();
  select(inside.firstChild!);
  fireEvent.contextMenu(screen.getByText("Other message"));
  expect(screen.queryByRole("button")).toBeNull();
  expect(copyText).not.toHaveBeenCalled();
});

it("reports a sanitized failure without a success check", async () => {
  vi.mocked(copyText).mockRejectedValue(
    new Error("synthetic private clipboard error"),
  );
  render(
    <SelectionCopyMenu>
      <pre>Tool output fixture</pre>
    </SelectionCopyMenu>,
  );
  const output = screen.getByText("Tool output fixture");
  select(output.firstChild!);
  fireEvent.contextMenu(output);
  const button = screen.getByRole("button", {
    name: "sessionHistory.copySelection",
  });
  await act(async () => fireEvent.click(button));
  expect(button).not.toHaveAttribute("data-copied");
  expect(toast.error).toHaveBeenCalledExactlyOnceWith(
    "sessionHistory.copySelectionFailed",
  );
});
