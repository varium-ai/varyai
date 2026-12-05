import { invoke } from "@tauri-apps/api/core";

export async function copyText(text: string): Promise<void> {
  try {
    await invoke("copy_text_to_clipboard", { text });
    return;
  } catch (nativeError) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch (webError) {
      throw webError instanceof Error
        ? webError
        : nativeError instanceof Error
          ? nativeError
          : new Error(String(webError || nativeError));
    }
  }
}

// WebKit checks for a user gesture when write() starts. Supply the command
// lazily so native conversion can finish after that gesture.
export async function copyPendingText(command: Promise<string>): Promise<void> {
  if (typeof ClipboardItem === "function" && navigator.clipboard?.write) {
    const blob = command.then(
      (text) => new Blob([text], { type: "text/plain" }),
    );
    try {
      await Promise.all([
        blob,
        navigator.clipboard.write([new ClipboardItem({ "text/plain": blob })]),
      ]);
      return;
    } catch {
      await blob;
    }
  }
  await copyText(await command);
}
