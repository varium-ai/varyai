import { afterEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { copyPendingText } from "@/lib/clipboard";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
afterEach(() => {
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

it("starts the clipboard write before conversion finishes and writes the target command", async () => {
  let finish!: (value: string) => void;
  const command = new Promise<string>((resolve) => (finish = resolve));
  let content!: Promise<Blob>;
  vi.stubGlobal(
    "ClipboardItem",
    class {
      constructor(items: Record<string, Promise<Blob>>) {
        content = items["text/plain"];
      }
    },
  );
  const write = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { clipboard: { write } });
  const done = copyPendingText(command);
  expect(write).toHaveBeenCalledTimes(1);
  finish("target resume fixture");
  await done;
  const reader = new FileReader();
  const read = new Promise(
    (resolve) => (reader.onload = () => resolve(reader.result)),
  );
  reader.readAsText(await content);
  expect(await read).toBe("target resume fixture");
  expect(invoke).not.toHaveBeenCalled();
});

it("uses the native clipboard if a WebView lacks deferred writes and skips failed conversions", async () => {
  vi.stubGlobal("navigator", {});
  await copyPendingText(Promise.resolve("target command"));
  expect(invoke).toHaveBeenCalledWith("copy_text_to_clipboard", {
    text: "target command",
  });
  await expect(
    copyPendingText(Promise.reject(new Error("conversion"))),
  ).rejects.toThrow("conversion");
  expect(invoke).toHaveBeenCalledTimes(1);
});
