import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { describe, expect, it, vi } from "vitest";
import { TranscriptImages } from "@/components/sessions/TranscriptImages";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import ja from "@/i18n/locales/ja.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import { readFileSync } from "node:fs";

const source = "data:image/png;base64,iVBORw0KGgo=";

describe("transcript image preview", () => {
  it("uses a full-window image viewport and a white floating bottom toolbar", () => {
    const style = document.createElement("style");
    const css = readFileSync(
      "src/components/sessions/native-history.css",
      "utf8",
    );
    style.textContent = css.slice(css.indexOf(".history-image-backdrop {"));
    document.head.append(style);
    try {
      render(<TranscriptImages urls={[source]} />);
      fireEvent.click(screen.getByRole("button"));
      const preview = screen.getByRole("dialog");
      const close = within(preview).getByRole("button", {
        name: "common.close",
      });
      const toolbar = preview.querySelector(".history-image-toolbar")!;
      const viewport = preview.querySelector(".history-image-viewport")!;
      expect(toolbar).not.toContainElement(close);
      expect(viewport.nextElementSibling).toBe(toolbar);
      expect(getComputedStyle(close).position).toBe("absolute");
      expect(getComputedStyle(toolbar).justifyContent).toBe("center");
      expect(getComputedStyle(preview).backgroundColor).toBe(
        "rgba(0, 0, 0, 0)",
      );
      expect(getComputedStyle(preview).boxShadow).toBe("none");
      expect(getComputedStyle(preview).inset).toBe("0");
      expect(getComputedStyle(preview).padding).toBe("0px");
      expect(getComputedStyle(viewport).position).toBe("absolute");
      expect(getComputedStyle(viewport).inset).toBe("0");
      expect(getComputedStyle(toolbar).backgroundColor).toBe(
        "rgb(255, 255, 255)",
      );
      expect(getComputedStyle(toolbar).position).toBe("absolute");
      expect(getComputedStyle(toolbar).bottom).toBe("20px");
    } finally {
      style.remove();
    }
  });

  it.each(["close", "escape", "backdrop", "empty margin"])(
    "dismisses with %s, removes the surface and restores thumbnail focus",
    async (method) => {
      const user = userEvent.setup();
      render(<TranscriptImages urls={[source]} />);
      const opener = screen.getByRole("button");
      await user.click(opener);
      const dialog = screen.getByRole("dialog");
      expect(dialog.parentElement).toBe(document.body);
      expect(
        within(dialog).getByRole("button", { name: "common.close" }),
      ).toHaveFocus();
      await user.click(within(dialog).getByRole("img"));
      expect(dialog).toBeInTheDocument();
      if (method === "close")
        await user.click(
          within(dialog).getByRole("button", { name: "common.close" }),
        );
      else if (method === "escape") await user.keyboard("{Escape}");
      else if (method === "empty margin")
        await user.click(dialog.querySelector(".history-image-canvas")!);
      else await user.click(document.querySelector(".history-image-backdrop")!);
      await waitFor(() => expect(dialog).not.toBeInTheDocument());
      await waitFor(() => expect(opener).toHaveFocus());
      expect(document.querySelector(".history-image-preview")).toBeNull();
      expect(document.querySelector(".history-image-backdrop")).toBeNull();
    },
  );

  it("fits actual raster dimensions, bounds zoom, scrolls enlarged content and resets on reopen", async () => {
    const user = userEvent.setup();
    const width = vi
      .spyOn(HTMLElement.prototype, "clientWidth", "get")
      .mockReturnValue(800);
    const height = vi
      .spyOn(HTMLElement.prototype, "clientHeight", "get")
      .mockReturnValue(600);
    try {
      render(<TranscriptImages urls={[source]} />);
      const opener = screen.getByRole("button");
      await user.click(opener);
      const dialog = screen.getByRole("dialog");
      const image = within(dialog).getByRole("img");
      Object.defineProperties(image, {
        naturalWidth: { value: 1600 },
        naturalHeight: { value: 1200 },
      });
      fireEvent.load(image);
      expect(image).toHaveStyle({ width: "800px", height: "600px" });
      await user.keyboard("+");
      expect(image).toHaveStyle({ width: "1000px", height: "750px" });
      const zoomIn = within(dialog).getByRole("button", {
        name: "sessionHistory.imageZoomIn",
      });
      for (let i = 0; i < 20; i++) fireEvent.click(zoomIn);
      expect(zoomIn).toBeDisabled();
      expect(screen.getByRole("status")).toHaveTextContent("400%");
      await user.keyboard("0");
      expect(screen.getByRole("status")).toHaveTextContent("100%");
      const zoomOut = within(dialog).getByRole("button", {
        name: "sessionHistory.imageZoomOut",
      });
      for (let i = 0; i < 10; i++) fireEvent.click(zoomOut);
      expect(zoomOut).toBeDisabled();
      expect(screen.getByRole("status")).toHaveTextContent("25%");
      fireEvent.click(
        within(dialog).getByRole("button", { name: "sessionHistory.imageFit" }),
      );
      expect(image).toHaveStyle({ width: "800px", height: "600px" });
      await user.keyboard("-");
      expect(screen.getByRole("status")).toHaveTextContent("75%");
      await user.keyboard("{Escape}");
      await user.click(opener);
      expect(screen.getByRole("status")).toHaveTextContent("100%");
    } finally {
      width.mockRestore();
      height.mockRestore();
    }
  });

  it.each(Object.entries({ en, zh, ja, "zh-TW": zhTW }))(
    "localizes the preview controls in %s",
    async (locale, translations) => {
      const i18n = createInstance();
      await i18n.init({
        lng: locale,
        resources: { [locale]: { translation: translations } },
      });
      render(
        <I18nextProvider i18n={i18n}>
          <TranscriptImages urls={[source]} />
        </I18nextProvider>,
      );
      fireEvent.click(screen.getByRole("button"));
      expect(
        screen.getByRole("dialog", {
          name: translations.sessionHistory.imagePreview,
        }),
      ).toBeInTheDocument();
      for (const label of [
        translations.sessionHistory.imageZoomIn,
        translations.sessionHistory.imageZoomOut,
        translations.sessionHistory.imageFit,
        translations.common.close,
      ])
        expect(screen.getByRole("button", { name: label })).toBeVisible();
    },
  );

  it("rejects SVG data URLs unless allowSvg is explicitly enabled", () => {
    const svg = `data:image/svg+xml;base64,${btoa("<svg viewBox='0 0 10 10'></svg>")}`;
    const view = render(<TranscriptImages urls={[svg]} />);
    expect(screen.queryByRole("img")).toBeNull();
    view.rerender(<TranscriptImages urls={[svg]} inline allowSvg />);
    expect(screen.queryByRole("img")).toBeNull();
    view.rerender(<TranscriptImages urls={[svg]} allowSvg />);
    expect(screen.getByRole("img")).toHaveAttribute("src", svg);
  });
});
