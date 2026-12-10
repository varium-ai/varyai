import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { StarInvitation } from "@/components/StarInvitation";
import { settingsApi } from "@/lib/api/settings";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@/lib/api/settings", () => ({
  settingsApi: { openExternal: vi.fn() },
}));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

const cooldown = 72 * 60 * 60 * 1000;
const name = "starInvitation.title";
const findCard = () => screen.findByRole("region", { name });
const currentCard = () => screen.queryByRole("region", { name });
const button = (key: string) =>
  screen.getByRole("button", { name: `starInvitation.${key}` });

beforeEach(() => {
  vi.resetAllMocks();
  localStorage.clear();
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  vi.mocked(invoke).mockResolvedValue(true);
});

describe("Star invitation", () => {
  it("waits for eligibility, a foreground return, and a clear workspace without taking focus", async () => {
    let eligible = false;
    vi.mocked(invoke).mockImplementation(async () => eligible as never);
    const { rerender } = render(
      <>
        <button>Keep focus</button>
        <StarInvitation blocked />
      </>,
    );
    screen.getByText("Keep focus").focus();
    expect(invoke).not.toHaveBeenCalled();
    rerender(
      <>
        <button>Keep focus</button>
        <StarInvitation blocked={false} />
      </>,
    );
    expect(invoke).toHaveBeenCalledWith("is_star_invitation_eligible");
    await act(async () => {});
    expect(currentCard()).not.toBeInTheDocument();
    eligible = true;
    const modal = document.createElement("div");
    modal.setAttribute("role", "dialog");
    document.body.appendChild(modal);
    await act(async () => window.dispatchEvent(new Event("focus")));
    expect(currentCard()).not.toBeInTheDocument();
    modal.remove();
    await findCard();
    expect(screen.getByText("Keep focus")).toHaveFocus();
  });

  it.each(["later", "close"])(
    "persists a 72-hour cooldown after %s and caps display at two",
    async (action) => {
      const now = vi.spyOn(Date, "now").mockReturnValue(1_800_000_000_000);
      const first = render(<StarInvitation blocked={false} />);
      await findCard();
      fireEvent.click(button(action));
      expect(currentCard()).not.toBeInTheDocument();
      first.unmount();
      now.mockReturnValue(1_800_000_000_000 + cooldown - 1);
      const second = render(<StarInvitation blocked={false} />);
      expect(currentCard()).not.toBeInTheDocument();
      now.mockReturnValue(1_800_000_000_000 + cooldown);
      fireEvent.focus(window);
      await findCard();
      fireEvent.click(button("close"));
      second.unmount();
      now.mockReturnValue(1_800_000_000_000 + cooldown * 3);
      render(<StarInvitation blocked={false} />);
      expect(currentCard()).not.toBeInTheDocument();
      expect(invoke).toHaveBeenCalledTimes(1);
    },
  );

  it("waits for GitHub confirmation, deduplicates clicks and suppresses later invitations", async () => {
    let confirm: (value: boolean) => void = () => {};
    vi.mocked(invoke)
      .mockResolvedValueOnce(true)
      .mockImplementationOnce(
        () =>
          new Promise<boolean>((resolve) => {
            confirm = resolve;
          }) as never,
      );
    const first = render(<StarInvitation blocked={false} />);
    await findCard();
    fireEvent.click(button("star"));
    expect(button("starring")).toBeDisabled();
    fireEvent.click(button("starring"));
    expect(invoke).toHaveBeenCalledTimes(2);
    expect(invoke).toHaveBeenLastCalledWith("star_varyai_repository");
    await act(async () => confirm(true));
    expect(currentCard()).not.toBeInTheDocument();
    first.unmount();
    render(<StarInvitation blocked={false} />);
    expect(currentCard()).not.toBeInTheDocument();
    expect(invoke).toHaveBeenCalledTimes(2);
  });

  it("offers an explicit browser fallback and keeps the card on browser failure", async () => {
    vi.mocked(invoke).mockResolvedValueOnce(true).mockResolvedValueOnce(false);
    vi.mocked(settingsApi.openExternal)
      .mockRejectedValueOnce(new Error("synthetic"))
      .mockResolvedValueOnce(undefined);
    render(<StarInvitation blocked={false} />);
    await findCard();
    fireEvent.click(button("star"));
    await screen.findByText("starInvitation.directFailed");
    expect(settingsApi.openExternal).not.toHaveBeenCalled();
    fireEvent.click(button("openGitHub"));
    await screen.findByText("starInvitation.browserFailed");
    fireEvent.click(button("openGitHub"));
    await waitFor(() => expect(currentCard()).not.toBeInTheDocument());
    expect(settingsApi.openExternal).toHaveBeenCalledWith(
      "https://github.com/varium-ai/varyai",
    );
  });
});
