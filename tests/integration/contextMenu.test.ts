import { expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", async (original) => ({
  ...(await original()),
  invoke: () => new Promise(() => {}),
}));
vi.mock("@tauri-apps/api/event", async (original) => ({
  ...(await original()),
  listen: async () => () => {},
}));

it("suppresses the WebView context menu and preserves clipboard events", async () => {
  await import("@/main");
  const input = document.body.appendChild(document.createElement("input"));
  try {
    const dispatch = (target: Element, type: string) =>
      target.dispatchEvent(
        new Event(type, { bubbles: true, cancelable: true }),
      );
    expect(dispatch(document.body, "contextmenu")).toBe(false);
    expect(dispatch(input, "contextmenu")).toBe(false);
    for (const type of ["copy", "cut", "paste"]) {
      expect(dispatch(input, type)).toBe(true);
    }
  } finally {
    input.remove();
  }
});
