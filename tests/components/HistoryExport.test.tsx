import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { vi, expect, it } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { copyText } from "@/lib/clipboard";
import { HistoryExport } from "@/components/sessions/HistoryExport";
import type { HistoryRow } from "@/lib/api/sessions";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@/lib/clipboard", () => ({ copyText: vi.fn() }));
const row: HistoryRow = {
  reference: { agent: "codex", key: "fixture" },
  nativeId: "fixture-id",
  title: "Private title",
  project: "/private/project",
  updated: 0,
  archived: false,
};
const key = (name: string) => "sessionHistory.exportMenu." + name;
const button = (name: string) =>
  screen.getByRole("button", { name: key(name) });
const open = () => fireEvent.click(button("title"));

it("copies only native sanitized Markdown and resets the tool option on reopen", async () => {
  vi.mocked(invoke).mockResolvedValueOnce("## User\n\n    Hello\n");
  render(<HistoryExport row={row} revision="v1" disabled={false} />);
  open();
  expect(screen.getByRole("checkbox")).not.toBeChecked();
  fireEvent.click(button("copy"));
  await waitFor(() =>
    expect(copyText).toHaveBeenCalledWith("## User\n\n    Hello\n"),
  );
  expect(invoke).toHaveBeenCalledWith("native_history_markdown", {
    reference: row.reference,
    revision: "v1",
    includeTools: false,
  });
  fireEvent.click(screen.getByRole("checkbox"));
  fireEvent.click(screen.getByRole("button", { name: "common.close" }));
  open();
  expect(screen.getByRole("checkbox")).not.toBeChecked();
});

it("requests native Markdown save for the chosen scope and handles cancellation", async () => {
  vi.mocked(invoke).mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  render(<HistoryExport row={row} revision="v2" disabled={false} />);
  open();
  fireEvent.click(screen.getByRole("checkbox"));
  fireEvent.click(button("save"));
  await waitFor(() => expect(button("save")).toBeEnabled());
  expect(invoke).toHaveBeenCalledWith("save_native_history_markdown", {
    reference: row.reference,
    revision: "v2",
    includeTools: true,
  });
  expect(screen.queryByText(key("saved"))).toBeNull();
  fireEvent.click(button("save"));
  expect(await screen.findByText(key("saved"))).toBeVisible();
  expect(copyText).not.toHaveBeenCalled();
});

it("discards a pending copy on revision change and respects disabled", async () => {
  let finish!: (value: string) => void;
  vi.mocked(invoke).mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  const { rerender } = render(
    <HistoryExport row={row} revision="old" disabled={false} />,
  );
  open();
  fireEvent.click(button("copy"));
  rerender(<HistoryExport row={row} revision="new" disabled />);
  await act(async () => finish("stale fixture"));
  expect(copyText).not.toHaveBeenCalled();
  expect(button("title")).toBeDisabled();
});

it("shows a safe failure for native and clipboard errors", async () => {
  vi.mocked(invoke)
    .mockRejectedValueOnce("private fixture")
    .mockResolvedValueOnce("safe");
  vi.mocked(copyText).mockRejectedValueOnce("private clipboard error");
  render(<HistoryExport row={row} revision="v1" disabled={false} />);
  open();
  fireEvent.click(button("copy"));
  expect(await screen.findByRole("alert")).toHaveTextContent(key("failed"));
  expect(copyText).not.toHaveBeenCalled();
  fireEvent.click(button("copy"));
  await waitFor(() => expect(copyText).toHaveBeenCalledTimes(1));
  expect(await screen.findByRole("alert")).toHaveTextContent(key("failed"));
  expect(screen.queryByText(/private/i)).toBeNull();
});
