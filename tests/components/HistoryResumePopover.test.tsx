import { render, screen, fireEvent, within } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { HistoryResumePopover } from "@/components/sessions/HistoryResumePopover";

it("offers copy and a confirmed handoff when no terminal is installed", async () => {
  const resume = vi.fn();
  render(
    <HistoryResumePopover
      agent="Codex"
      other="Claude Code"
      project="/fixture"
      command="checked command"
      terminals={[]}
      terminal=""
      disabled={false}
      canSwitch
      canResume
      targetHome="/fixture/codex"
      desktopAvailable={false}
      onTerminalChange={vi.fn()}
      onAction={resume}
      onInspect={vi.fn()}
    />,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.continue" }),
  );
  const panel = within(await screen.findByRole("dialog"));
  expect(panel.getAllByRole("listitem")).toHaveLength(5);
  expect(panel.getAllByRole("button")).toHaveLength(4);
  expect(
    within(panel.getAllByRole("listitem")[4]).queryByRole("button"),
  ).toBeNull();
  expect(panel.getByText("sessionHistory.methods.noTerminal")).toBeVisible();
  expect(panel.queryByRole("combobox")).toBeNull();
  expect(
    panel.getByRole("button", { name: /sessionHistory.methods.terminal/ }),
  ).toBeDisabled();
  expect(
    panel.getByRole("button", { name: /sessionHistory.switchAgent/ }),
  ).toBeEnabled();
  fireEvent.click(
    panel.getByRole("button", { name: /sessionHistory.switchAgent/ }),
  );
  expect(
    panel.queryByRole("button", { name: "sessionHistory.methods.convertOpen" }),
  ).toBeNull();
  expect(
    panel.getByRole("button", { name: "sessionHistory.methods.convertCopy" }),
  ).toBeVisible();
  expect(resume).not.toHaveBeenCalled();
  fireEvent.click(
    panel.getByRole("button", { name: /sessionHistory.methods.copy/ }),
  );
  expect(resume).toHaveBeenCalledWith("copy");
});
