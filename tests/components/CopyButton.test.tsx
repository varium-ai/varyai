import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { CopyButton } from "@/components/ui/copy-button";

afterEach(() => vi.useRealTimers());

it("confirms only a completed write and resets two seconds after the latest success", async () => {
  vi.useFakeTimers();
  let finish!: () => void;
  const write = vi.fn(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
  );
  render(<CopyButton aria-label="Copy link" onCopy={write} />);
  fireEvent.click(screen.getByRole("button", { name: "Copy link" }));
  expect(screen.queryByRole("button", { name: "common.copied" })).toBeNull();
  await act(async () => finish());
  expect(screen.getByRole("button", { name: "common.copied" })).toHaveAttribute(
    "data-copied",
    "true",
  );
  act(() => vi.advanceTimersByTime(1500));
  fireEvent.click(screen.getByRole("button"));
  await act(async () => finish());
  act(() => vi.advanceTimersByTime(1500));
  expect(screen.getByRole("button")).toHaveAttribute("data-copied", "true");
  act(() => vi.advanceTimersByTime(500));
  expect(screen.getByRole("button", { name: "Copy link" })).not.toHaveAttribute(
    "data-copied",
  );
});

it("does not confirm failures or mark another button", async () => {
  const failure = vi.fn();
  render(
    <>
      <CopyButton
        aria-label="First"
        onCopy={async () => {
          throw new Error("synthetic");
        }}
        onCopyError={failure}
      />
      <CopyButton aria-label="Second" onCopy={async () => {}} />
    </>,
  );
  await act(async () =>
    fireEvent.click(screen.getByRole("button", { name: "First" })),
  );
  expect(failure).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("button", { name: "common.copied" })).toBeNull();
  await act(async () =>
    fireEvent.click(screen.getByRole("button", { name: "Second" })),
  );
  expect(screen.getByRole("button", { name: "First" })).not.toHaveAttribute(
    "data-copied",
  );
  expect(
    screen.getByRole("button", { name: "common.copied" }),
  ).toBeInTheDocument();
});

it("ignores a completed write after its source changes or the control unmounts", async () => {
  let finish!: () => void;
  const write = () =>
    new Promise<void>((resolve) => {
      finish = resolve;
    });
  const view = render(
    <CopyButton copyKey="first" aria-label="Copy" onCopy={write} />,
  );
  fireEvent.click(screen.getByRole("button"));
  view.rerender(
    <CopyButton copyKey="second" aria-label="Copy" onCopy={write} />,
  );
  await act(async () => finish());
  expect(screen.getByRole("button")).not.toHaveAttribute("data-copied");
  fireEvent.click(screen.getByRole("button"));
  view.unmount();
  await act(async () => finish());
});
