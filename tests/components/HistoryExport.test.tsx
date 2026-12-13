import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import { copyText } from "@/lib/clipboard";
import { HistoryExport } from "@/components/sessions/HistoryExport";
import type { HistoryRow } from "@/lib/api/sessions";
import zh from "@/i18n/locales/zh.json";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import tw from "@/i18n/locales/zh-TW.json";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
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
const i18n = createInstance();
const words = zh.sessionHistory.exportMenu;
const preview = "preview_native_history_markdown";
const safeText = "## User\n\n    Safe fixture\n";
const args = (includeTools: boolean) => ({
  reference: row.reference,
  revision: "v1",
  includeTools,
});
function component(revision = "v1", disabled = false) {
  return (
    <I18nextProvider i18n={i18n}>
      <HistoryExport row={row} revision={revision} disabled={disabled} />
    </I18nextProvider>
  );
}
const open = () =>
  fireEvent.click(screen.getByRole("button", { name: words.title }));
const button = (name: "copy" | "save") =>
  screen.getByRole("button", { name: words[name] });
const option = (full: boolean) =>
  screen.getByRole("radio", { name: full ? words.full : words.qa });
beforeEach(async () => {
  await i18n.init({ lng: "zh", resources: { zh: { translation: zh } } });
  vi.mocked(invoke).mockReset();
  vi.mocked(copyText).mockReset();
  vi.mocked(toast.success).mockClear();
  vi.mocked(toast.error).mockClear();
});

it("previews the default Q&A scope, copies its Markdown, and resets on reopen", async () => {
  vi.mocked(invoke)
    .mockResolvedValueOnce(2)
    .mockResolvedValueOnce(safeText)
    .mockResolvedValueOnce(0);
  render(component());
  open();
  expect(screen.getByRole("dialog", { name: words.dialogTitle })).toBeVisible();
  expect(option(false)).toBeChecked();
  expect(
    await screen.findByText(words.masked.replace("{{count}}", "2")),
  ).toBeVisible();
  expect(invoke).toHaveBeenCalledWith(preview, args(false));
  fireEvent.click(button("copy"));
  await waitFor(() => expect(toast.success).toHaveBeenCalledOnce());
  expect(toast.success).toHaveBeenCalledWith(words.copied);
  expect(screen.queryByText(words.copied)).not.toBeInTheDocument();
  expect(invoke).toHaveBeenCalledWith("native_history_markdown", args(false));
  expect(copyText).toHaveBeenCalledWith(safeText);
  fireEvent.click(screen.getByRole("button", { name: zh.common.close }));
  open();
  expect(option(false)).toBeChecked();
  expect(await screen.findByText(words.noMatches)).toBeVisible();
});

it("ignores an out-of-order preview, saves the selected scope, and allows cancel", async () => {
  let finish!: (value: number) => void;
  vi.mocked(invoke)
    .mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    )
    .mockResolvedValueOnce(4)
    .mockResolvedValueOnce(false)
    .mockResolvedValueOnce(true)
    .mockResolvedValueOnce(0);
  render(component());
  open();
  expect(button("save")).toBeDisabled();
  fireEvent.click(option(true));
  expect(option(true)).toBeChecked();
  expect(
    await screen.findByText(words.masked.replace("{{count}}", "4")),
  ).toBeVisible();
  await act(async () => finish(99));
  expect(screen.queryByText(/99/)).toBeNull();
  expect(invoke).toHaveBeenCalledWith(preview, args(true));
  fireEvent.click(button("save"));
  await waitFor(() => expect(button("save")).toBeEnabled());
  expect(invoke).toHaveBeenCalledWith(
    "save_native_history_markdown",
    args(true),
  );
  expect(toast.success).not.toHaveBeenCalled();
  expect(toast.error).not.toHaveBeenCalled();
  fireEvent.click(button("save"));
  await waitFor(() => expect(toast.success).toHaveBeenCalledOnce());
  expect(toast.success).toHaveBeenCalledWith(words.saved);
  expect(screen.queryByText(words.saved)).not.toBeInTheDocument();
  expect(copyText).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: zh.common.close }));
  open();
  expect(option(false)).toBeChecked();
  expect(await screen.findByText(words.noMatches)).toBeVisible();
});

it("drops an in-flight copy when the selected revision loses access", async () => {
  let finish!: (value: string) => void;
  vi.mocked(invoke)
    .mockResolvedValueOnce(0)
    .mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
  const { rerender } = render(component());
  open();
  await screen.findByText(words.noMatches);
  fireEvent.click(button("copy"));
  rerender(component("new", true));
  await act(async () => finish(safeText));
  expect(copyText).not.toHaveBeenCalled();
  expect(toast.success).not.toHaveBeenCalled();
  expect(toast.error).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: words.title })).toBeDisabled();
});

it("blocks both actions on preview failure and keeps native and clipboard errors private", async () => {
  vi.mocked(invoke)
    .mockRejectedValueOnce("private preview")
    .mockResolvedValueOnce(0)
    .mockRejectedValueOnce("sessionHistory.denied")
    .mockResolvedValueOnce(safeText);
  vi.mocked(copyText).mockRejectedValueOnce("private clipboard error");
  render(component());
  open();
  expect(await screen.findByRole("alert")).toHaveTextContent(words.failed);
  expect(button("save")).toBeDisabled();
  expect(button("copy")).toBeDisabled();
  expect(toast.error).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: zh.common.retry }));
  await screen.findByText(words.noMatches);
  fireEvent.click(button("save"));
  await waitFor(() =>
    expect(toast.error).toHaveBeenNthCalledWith(1, zh.sessionHistory.denied),
  );
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  expect(copyText).not.toHaveBeenCalled();
  fireEvent.click(button("copy"));
  await waitFor(() =>
    expect(toast.error).toHaveBeenNthCalledWith(2, words.failed),
  );
  expect(toast.error).toHaveBeenCalledTimes(2);
  expect(copyText).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  expect(screen.queryByText(/private/i)).toBeNull();
});

it.each([en, zh, ja, tw])(
  "ships the export options and interpolated preview for each locale",
  (locale) => {
    const menu = locale.sessionHistory.exportMenu;
    for (const key of Object.keys(words) as (keyof typeof words)[]) {
      expect(menu[key]?.trim()).toBeTruthy();
    }
    expect(menu.masked).toContain("{{count}}");
  },
);

it.each(["incomplete", "unsupported", "tooLarge", "redactionFailed"] as const)(
  "shows the export-specific %s reason and keeps both actions disabled",
  async (reason) => {
    vi.mocked(invoke).mockRejectedValueOnce(
      `sessionHistory.exportMenu.${reason}`,
    );
    render(component());
    open();
    expect(await screen.findByRole("alert")).toHaveTextContent(words[reason]);
    expect(button("copy")).toBeDisabled();
    expect(button("save")).toBeDisabled();
    expect(screen.queryByText(zh.sessionHistory.incomplete)).toBeNull();
  },
);

it("maps older backend completeness errors to export-specific guidance", async () => {
  vi.mocked(invoke).mockRejectedValueOnce("sessionHistory.incomplete");
  render(component());
  open();
  expect(await screen.findByRole("alert")).toHaveTextContent(words.incomplete);
});
