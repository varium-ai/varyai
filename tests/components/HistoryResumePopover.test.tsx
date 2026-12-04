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
  expect(panel.getAllByRole("listitem")).toHaveLength(4);
  expect(panel.getAllByRole("button")).toHaveLength(4);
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
  fireEvent.click(panel.getByRole("button", { name: "common.back" }));
  fireEvent.click(
    panel.getByRole("button", { name: "sessionHistory.copyCommand" }),
  );
  expect(resume).toHaveBeenCalledWith("copy");
  expect(screen.getByRole("dialog")).toBeVisible();
});

it("opens the fourth item to explain a missing prerequisite without publishing", async () => {
  render(
    <HistoryResumePopover
      agent="Codex"
      other="Claude Code"
      project="/fixture"
      command="checked"
      terminals={["terminal"]}
      terminal="terminal"
      disabled={false}
      switchUnavailable="sessionHistory.projectMissing"
      canResume
      desktopAvailable={false}
      onTerminalChange={vi.fn()}
      onAction={vi.fn()}
      onInspect={vi.fn()}
    />,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.continue" }),
  );
  const fourth = within(
    within(await screen.findByRole("dialog")).getAllByRole("listitem")[3],
  );
  fireEvent.click(fourth.getByRole("button"));
  expect(
    await screen.findByText("sessionHistory.projectMissing"),
  ).toBeVisible();
  expect(screen.queryByText("sessionHistory.methods.convertCopy")).toBeNull();
});

it("lets a directory-only target copy a command without launching an absent CLI", async () => {
  const run = vi.fn();
  render(
    <HistoryResumePopover
      agent="Claude Code"
      other="Pi"
      targetHome="/pi"
      project="/project"
      command="checked"
      terminals={["terminal"]}
      terminal="terminal"
      disabled={false}
      canResume
      desktopAvailable={false}
      targetCliAvailable={false}
      onTerminalChange={vi.fn()}
      onAction={run}
      onInspect={vi.fn()}
    />,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.continue" }),
  );
  fireEvent.click(
    await screen.findByRole("button", { name: "sessionHistory.switchAgent" }),
  );
  expect(screen.getByText("sessionHistory.targetCopyOnly")).toBeVisible();
  expect(
    screen.queryByRole("button", {
      name: "sessionHistory.methods.convertOpen",
    }),
  ).toBeNull();
  fireEvent.click(
    screen.getByRole("button", { name: "sessionHistory.methods.convertCopy" }),
  );
  expect(run).toHaveBeenCalledWith("handoffCopy");
});
