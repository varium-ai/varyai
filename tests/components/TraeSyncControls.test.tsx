import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { TraeSyncControls } from "@/components/agents/TraeSyncControls";
import { agentConnectionsApi } from "@/lib/api/agentConnections";

describe("TraeSyncControls", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it("checks automatically after connecting and stays hidden when clean", async () => {
    const listSpy = vi
      .spyOn(agentConnectionsApi, "listTraeForeignModels")
      .mockResolvedValue([]);

    const { container } = render(
      <TraeSyncControls
        app="trae"
        appName="TRAE CN"
        desktopStopped={false}
        foreignConflict={false}
        enabled
      />,
    );

    await waitFor(() => expect(listSpy).toHaveBeenCalledWith("trae"));
    expect(container.firstChild).toBeNull();
  });

  it("shows notice automatically when unowned entries exist and removes only confirmed selections", async () => {
    const listSpy = vi
      .spyOn(agentConnectionsApi, "listTraeForeignModels")
      .mockResolvedValueOnce([
        {
          id: "foreign-1",
          name: "supplier/model-a",
          displayName: "Model A · VaryAI · Office-PC",
          baseUrl:
            "http://127.0.0.1:15722/connections/trae/v1/chat/completions",
          provider: "custom_openai_compatible",
        },
        {
          id: "foreign-2",
          name: "supplier/model-b",
          displayName: "Model B · VaryAI · Office-PC",
          baseUrl:
            "http://127.0.0.1:15722/connections/trae/v1/chat/completions",
          provider: "custom_openai_compatible",
        },
      ])
      .mockResolvedValueOnce([
        {
          id: "foreign-2",
          name: "supplier/model-b",
          displayName: "Model B · VaryAI · Office-PC",
          baseUrl:
            "http://127.0.0.1:15722/connections/trae/v1/chat/completions",
          provider: "custom_openai_compatible",
        },
      ]);
    const removeSpy = vi
      .spyOn(agentConnectionsApi, "removeTraeForeignModels")
      .mockResolvedValue(["foreign-1"]);
    const onChanged = vi.fn();

    render(
      <TraeSyncControls
        app="trae"
        appName="TRAE CN"
        desktopStopped={false}
        foreignConflict={false}
        enabled
        onChanged={onChanged}
      />,
    );

    await waitFor(() => expect(listSpy).toHaveBeenCalledWith("trae"));
    expect(removeSpy).not.toHaveBeenCalled();

    const reviewButton = await screen.findByRole("button", {
      name: /traeForeignModelsReview|review & clean up/i,
    });
    fireEvent.click(reviewButton);

    expect(
      screen.getByRole("button", { name: /common\.close|close/i }),
    ).toBeInTheDocument();

    const checkboxes = screen.getAllByRole("checkbox");
    expect(checkboxes).toHaveLength(3);
    const selectAll = checkboxes[0] as HTMLInputElement;
    expect(selectAll.checked).toBe(true);
    // Toggle deselect all -> removes disabled until re-selected.
    fireEvent.click(selectAll);
    expect(selectAll.checked).toBe(false);
    expect(
      screen.getByRole("button", {
        name: /traeForeignModelsRemove|remove selected \(0\)/i,
      }),
    ).toBeDisabled();
    // Toggle select all back on.
    fireEvent.click(selectAll);
    expect(selectAll.checked).toBe(true);
    // Uncheck the second item so partial selection sets indeterminate.
    fireEvent.click(checkboxes[2]);
    expect(selectAll.indeterminate).toBe(true);
    fireEvent.click(
      screen.getByRole("button", {
        name: /traeForeignModelsRemove|remove selected \(1\)/i,
      }),
    );

    await waitFor(() =>
      expect(removeSpy).toHaveBeenCalledWith("trae", ["foreign-1"]),
    );
    expect(onChanged).toHaveBeenCalledTimes(1);
  });

  it("ignores offline bridge errors silently without rendering an error banner", async () => {
    const listSpy = vi
      .spyOn(agentConnectionsApi, "listTraeForeignModels")
      .mockRejectedValue(new Error("offline"));

    const { container } = render(
      <TraeSyncControls
        app="trae-intl"
        appName="TRAE International"
        desktopStopped={false}
        foreignConflict={false}
        enabled
      />,
    );

    await waitFor(() => expect(listSpy).toHaveBeenCalledWith("trae-intl"));
    expect(container.firstChild).toBeNull();
  });
});
