import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { ThemeProvider, useTheme } from "@/components/theme-provider";
import { ThemeSettings } from "@/components/settings/ThemeSettings";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => {}) }));

let systemDark = false;
let changeSystemTheme: (() => void) | undefined;

function ThemeValue() {
  return <output>{useTheme().theme}</output>;
}

beforeEach(() => {
  localStorage.clear();
  document.documentElement.classList.remove("light", "dark");
  systemDark = false;
  changeSystemTheme = undefined;
  vi.stubGlobal("matchMedia", () => ({
    get matches() {
      return systemDark;
    },
    addEventListener: (_: string, listener: () => void) => {
      changeSystemTheme = listener;
    },
    removeEventListener: vi.fn(),
  }));
});

afterEach(() => {
  document.documentElement.classList.remove("light", "dark");
  delete document.documentElement.dataset.uiStyle;
  vi.unstubAllGlobals();
});

it("selects Pixel independently of color mode and restores it on reopen", () => {
  const tree = (
    <ThemeProvider>
      <ThemeSettings />
    </ThemeProvider>
  );
  const view = render(tree);
  const root = document.documentElement;
  expect(
    screen.getByRole("button", { name: "settings.styleClassic" }),
  ).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "settings.stylePixel" }));
  expect(root).toHaveAttribute("data-ui-style", "pixel");
  expect(localStorage.getItem("cc-switch-theme")).toBe("system");
  act(() => {
    systemDark = true;
    changeSystemTheme?.();
  });
  expect(root).toHaveClass("dark");
  expect(root).toHaveAttribute("data-ui-style", "pixel");
  fireEvent.click(screen.getByRole("button", { name: "settings.themeLight" }));
  view.unmount();
  delete root.dataset.uiStyle;
  render(tree);
  expect(root).toHaveClass("light");
  expect(root).toHaveAttribute("data-ui-style", "pixel");
  fireEvent.click(
    screen.getByRole("button", { name: "settings.styleClassic" }),
  );
  expect(root).not.toHaveAttribute("data-ui-style");
  expect(localStorage.getItem("cc-switch-theme")).toBe("light");
});

it("synchronizes style with the quick panel and safely defaults on reset", () => {
  const key = "cc-switch-ui-style";
  localStorage.setItem(key, "unknown");
  render(
    <ThemeProvider>
      <ThemeValue />
    </ThemeProvider>,
  );
  const root = document.documentElement;
  expect(root).not.toHaveAttribute("data-ui-style");
  for (const newValue of ["pixel", "classic", "pixel", null]) {
    act(() => {
      if (newValue) localStorage.setItem(key, newValue);
      else localStorage.removeItem(key);
      window.dispatchEvent(
        new StorageEvent("storage", {
          key,
          newValue,
          storageArea: localStorage,
        }),
      );
    });
    expect(root.dataset.uiStyle).toBe(
      newValue === "pixel" ? "pixel" : undefined,
    );
    expect(root).toHaveClass("light");
  }
});

it("applies the saved dark theme to a newly opened window", () => {
  localStorage.setItem("cc-switch-theme", "dark");
  render(
    <ThemeProvider>
      <ThemeValue />
    </ThemeProvider>,
  );
  expect(screen.getByRole("status")).toHaveTextContent("dark");
  expect(document.documentElement).toHaveClass("dark");
  expect(invoke).toHaveBeenCalledWith("set_window_theme", { theme: "dark" });
});

it("follows theme changes made by another application window", async () => {
  render(
    <ThemeProvider defaultTheme="light">
      <ThemeValue />
    </ThemeProvider>,
  );
  for (const theme of ["dark", "light", "system"]) {
    act(() => {
      localStorage.setItem("cc-switch-theme", theme);
      window.dispatchEvent(
        new StorageEvent("storage", {
          key: "cc-switch-theme",
          newValue: theme,
          storageArea: localStorage,
        }),
      );
    });
    await waitFor(() => {
      expect(screen.getByRole("status")).toHaveTextContent(theme);
      expect(document.documentElement).toHaveClass(
        theme === "dark" ? "dark" : "light",
      );
      expect(invoke).toHaveBeenCalledWith("set_window_theme", { theme });
    });
  }
  act(() => {
    systemDark = true;
    changeSystemTheme?.();
  });
  expect(document.documentElement).toHaveClass("dark");
});

it("ignores unrelated storage events and unsupported theme values", () => {
  render(
    <ThemeProvider defaultTheme="dark">
      <ThemeValue />
    </ThemeProvider>,
  );
  act(() => {
    for (const [key, newValue] of [
      ["other-preference", "light"],
      ["cc-switch-theme", "invalid"],
    ]) {
      window.dispatchEvent(
        new StorageEvent("storage", {
          key,
          newValue,
          storageArea: localStorage,
        }),
      );
    }
  });
  expect(screen.getByRole("status")).toHaveTextContent("dark");
  expect(document.documentElement).toHaveClass("dark");
});
