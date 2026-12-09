import { readFileSync } from "node:fs";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { SharedModelPicker } from "@/components/models/SharedModelPicker";
import { AccountMask, maskedAccountText } from "@/components/AccountLabel";

it.each([
  { variant: "agent" as const },
  {},
  { multiple: true },
  { readOnly: true },
])(
  "keeps Magpie provider suffixes inline for distinct model names with options %j",
  (options) => {
    const pick = vi.fn();
    render(
      <SharedModelPicker
        {...options}
        selected={[]}
        onPick={pick}
        models={[
          { id: "relay/sol", name: "GPT Synthetic Sol", group: "Team Relay" },
          {
            id: "relay/terra",
            name: "GPT Synthetic Terra · Team Relay",
            group: "Team Relay",
          },
          { id: "custom", name: "My Team Relay model", group: "Team Relay" },
          {
            id: "native",
            name: "Native model",
            group: "Native Client",
            source: "native",
          },
        ]}
      />,
    );
    for (const name of ["GPT Synthetic Sol", "GPT Synthetic Terra"]) {
      const row = screen.getByTitle(`${name} · Team Relay`);
      expect(row.querySelector(".mp-am-name")).toHaveTextContent(
        `${name} · Team Relay`,
      );
      expect(row.querySelector(".mp-am-source")).toBeNull();
    }
    expect(
      screen.getByTitle("My Team Relay model").querySelector(".mp-am-name"),
    ).toHaveTextContent(/^My Team Relay model$/);
    expect(
      screen.getByTitle("Native model").querySelector(".mp-am-name"),
    ).toHaveTextContent(/^Native model$/);
    if (!options.readOnly) {
      fireEvent.click(screen.getByTitle("GPT Synthetic Sol · Team Relay"));
      expect(pick).toHaveBeenCalledExactlyOnceWith("relay/sol");
    }
  },
);

it("masks inline account suffixes in names, accessible labels and tooltips", () => {
  const source = "Codex · synthetic-person@example.test";
  const label = `GPT Synthetic · ${source}`;
  render(
    <AccountMask masked>
      <SharedModelPicker
        variant="agent"
        selected={[]}
        models={[{ id: "account/model", name: "GPT Synthetic", group: source }]}
      />
    </AccountMask>,
  );
  const row = screen.getByRole("radio", {
    name: maskedAccountText(label, true),
  });
  expect(row).toHaveAttribute("title", maskedAccountText(label, true));
  expect(row.querySelector(".mp-am-name")).toHaveTextContent(
    "GPT Synthetic · Codex ·",
  );
  expect(row).not.toHaveTextContent("synthetic-person@example.test");
});

it("preserves a source-qualified backend label independently of the account group", () => {
  render(
    <SharedModelPicker
      variant="agent"
      selected={[]}
      models={[
        {
          id: "account/model",
          name: "GPT Synthetic · Codex",
          group: "Codex · synthetic-person@example.test",
        },
      ]}
    />,
  );
  expect(
    screen.getByTitle("GPT Synthetic · Codex").querySelector(".mp-am-name"),
  ).toHaveTextContent(/^GPT Synthetic · Codex$/);
});

it("updates provider icons in model rows and the provider rail", () => {
  const first =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'%3E%3Ccircle fill='red' r='8'/%3E%3C/svg%3E";
  const second =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'%3E%3Ccircle fill='blue' r='8'/%3E%3C/svg%3E";
  const props = {
    variant: "agent" as const,
    selected: [],
    models: [
      { id: "gs/model", name: "Synthetic model", group: "gs", icon: first },
    ],
  };
  const { rerender } = render(<SharedModelPicker {...props} />);
  const row = () => screen.getByRole("radio", { name: "Synthetic model · gs" });
  const rail = () =>
    within(screen.getByRole("navigation")).getByRole("button", { name: "gs" });
  expect(row().querySelector(".mp-am-logo img")).toHaveAttribute("src", first);
  expect(rail().querySelector("img")).toHaveAttribute("src", first);
  rerender(
    <SharedModelPicker
      {...props}
      models={[{ ...props.models[0], icon: second }]}
    />,
  );
  expect(row().querySelector(".mp-am-logo img")).toHaveAttribute("src", second);
  expect(rail().querySelector("img")).toHaveAttribute("src", second);
  fireEvent.error(row().querySelector(".mp-am-logo img")!);
  expect(row().querySelector(".mp-am-logo img")).toBeNull();
  expect(row().querySelector(".mp-am-logo svg")).toBeInTheDocument();
});

it("uses the selected built-in or letter provider icon in model rows", () => {
  const props = {
    variant: "agent" as const,
    selected: [],
    models: [
      {
        id: "gs/model",
        name: "Synthetic model",
        group: "gs",
        icon: "generic-api",
      },
    ],
  };
  const { rerender } = render(<SharedModelPicker {...props} />);
  const row = () => screen.getByRole("radio", { name: "Synthetic model · gs" });
  expect(
    row().querySelector('.mp-am-logo path[fill="#3F70FF"]'),
  ).toBeInTheDocument();
  rerender(
    <SharedModelPicker
      {...props}
      models={[{ ...props.models[0], icon: "letter" }]}
    />,
  );
  expect(row().querySelector(".mp-am-logo")).toHaveTextContent(/^GS$/);
});

it("keeps an explicit native model logo ahead of the provider icon", () => {
  render(
    <SharedModelPicker
      variant="agent"
      models={[
        {
          id: "native",
          name: "Native model",
          logo: "openai",
          icon: "letter",
          group: "gs",
          source: "native",
        },
      ]}
      selected={[]}
    />,
  );
  const row = screen.getByRole("radio", { name: "Native model" });
  expect(row.querySelector(".mp-am-logo svg")).toBeInTheDocument();
  expect(row.querySelector(".mp-am-logo")).not.toHaveTextContent("GS");
});

it.each([
  { variant: "agent" as const },
  {},
  { multiple: true },
  { readOnly: true },
])(
  "distinguishes same-name provider copies like Magpie with picker options %j",
  (options) => {
    const pick = vi.fn();
    render(
      <SharedModelPicker
        {...options}
        models={[
          {
            id: "vary-provider/model-original",
            reference: "gs/vendor/glm-5.3-flash",
            name: "GLM-5.3-Flash",
            group: "gs",
          },
          {
            id: "vary-provider/model-copy",
            reference: "gs-2/vendor/glm-5.3-flash",
            name: "GLM-5.3-Flash",
            group: "gs",
          },
        ]}
        selected={[]}
        onPick={pick}
      />,
    );
    const original = screen.getByTitle("GLM-5.3-Flash · gs · gs");
    const copy = screen.getByTitle("GLM-5.3-Flash · gs · gs-2");
    expect(original.querySelector(".mp-am-tell")).toHaveTextContent(/^gs$/);
    expect(copy.querySelector(".mp-am-tell")).toHaveTextContent(/^gs-2$/);
    if (!options.readOnly) {
      fireEvent.click(copy);
      expect(pick).toHaveBeenCalledWith("vary-provider/model-copy");
    }
    fireEvent.change(screen.getByRole("searchbox"), {
      target: { value: "gs-2" },
    });
    expect(
      screen.queryByTitle("GLM-5.3-Flash · gs · gs"),
    ).not.toBeInTheDocument();
    expect(screen.getByTitle("GLM-5.3-Flash · gs · gs-2")).toBeVisible();
  },
);

it("filters the Agent catalog by each numbered supplier without changing the selected route", () => {
  const pick = vi.fn();
  render(
    <SharedModelPicker
      variant="agent"
      models={[
        {
          id: "vary-provider/model-original",
          reference: "gs/vendor/glm",
          name: "GLM · gs (1)",
          group: "gs (1)",
        },
        {
          id: "vary-provider/model-copy",
          reference: "gs-2/vendor/glm",
          name: "GLM · gs (2)",
          group: "gs (2)",
        },
      ]}
      selected={[]}
      onPick={pick}
    />,
  );
  const rail = screen.getByRole("navigation", {
    name: "agentConnections.modelProviders",
  });
  fireEvent.click(within(rail).getByRole("button", { name: "gs (2)" }));
  expect(screen.queryByRole("radio", { name: "GLM · gs (1)" })).toBeNull();
  fireEvent.click(screen.getByRole("radio", { name: "GLM · gs (2)" }));
  expect(pick).toHaveBeenCalledExactlyOnceWith("vary-provider/model-copy");
});

it("only adds Magpie identity hints for equal labels within the same provider group", () => {
  const { container } = render(
    <SharedModelPicker
      variant="agent"
      models={[
        { id: "relay/a", name: "Shared", group: "One" },
        { id: "other/a", name: "Shared", group: "Two" },
        { id: "relay/b", name: "SHARED", group: "One" },
      ]}
      selected={[]}
    />,
  );
  expect(container.querySelector(".mp-am-tell")).toBeNull();
});

it("keeps encoded classifier selections while displaying public model references", () => {
  const pick = vi.fn();
  const original = JSON.stringify(["gs", "vendor/glm"]);
  const copy = JSON.stringify(["gs-2", "vendor/glm"]);
  render(
    <SharedModelPicker
      models={[
        { id: original, reference: "gs/vendor/glm", name: "GLM", group: "gs" },
        { id: copy, reference: "gs-2/vendor/glm", name: "GLM", group: "gs" },
      ]}
      selected={[]}
      onPick={pick}
    />,
  );
  fireEvent.click(screen.getByRole("radio", { name: "GLM · gs · gs-2" }));
  expect(pick).toHaveBeenCalledExactlyOnceWith(copy);
  expect(screen.queryByText(copy)).not.toBeInTheDocument();
});

it.each([
  { variant: "agent" as const },
  {},
  { multiple: true },
  { readOnly: true },
])("shows readable model tooltips with picker options %j", (options) => {
  const pick = vi.fn();
  const directId = `vary-provider/model-${"a".repeat(64)}`;
  const { container } = render(
    <SharedModelPicker
      {...options}
      models={[
        { id: directId, name: "GPT Example · Vendor", group: "Vendor" },
        {
          id: "vary-auto/group-example",
          name: "Smart · routing group",
          group: "routing",
        },
        {
          id: "native",
          modelId: "vendor/wire-model",
          name: "Native model",
          source: "native",
        },
      ]}
      selected={[]}
      onPick={pick}
    />,
  );
  expect(screen.getByTitle("GPT Example · Vendor")).toHaveTextContent(
    "GPT Example",
  );
  expect(screen.getByTitle("Smart · routing group")).toHaveTextContent("Smart");
  expect(screen.getByTitle("Native model")).toHaveTextContent("Native model");
  expect(container.querySelector('[title^="vary-"]')).toBeNull();
  expect(screen.queryByTitle("vendor/wire-model")).not.toBeInTheDocument();
  if (!options.readOnly) {
    fireEvent.click(screen.getByTitle("GPT Example · Vendor"));
    expect(pick).toHaveBeenCalledExactlyOnceWith(directId);
  }
});

it("uses the same provider panel for single selection without visibility controls", () => {
  const pick = vi.fn();
  const { container } = render(
    <SharedModelPicker
      models={[
        {
          id: "native",
          name: "Native model",
          group: "Claude Code",
          disabled: true,
        },
        { id: "route", name: "Smart · routing group", group: "routing" },
        { id: "a", name: "Alpha · Vendor", group: "Vendor" },
      ]}
      selected={["native"]}
      onPick={pick}
    />,
  );
  expect(
    container.querySelector(".mp-shared-picker .mp-am-body"),
  ).not.toBeNull();
  const rail = screen.getByRole("navigation", {
    name: "agentConnections.modelProviders",
  });
  fireEvent.click(within(rail).getByRole("button", { name: "Vendor" }));
  expect(
    screen.getByRole("radio", { name: "Alpha · Vendor" }),
  ).toBeInTheDocument();
  expect(
    screen.queryByRole("radio", { name: "Smart · routing group" }),
  ).not.toBeInTheDocument();
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "Smart" },
  });
  fireEvent.click(screen.getByRole("radio", { name: "Smart · routing group" }));
  expect(pick).toHaveBeenCalledExactlyOnceWith("route");
  expect(screen.queryByRole("switch")).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "agentConnections.modelViewOrder" }),
  ).not.toBeInTheDocument();
});

it("filters grouped models and keeps the multi-picker open after each choice", () => {
  const onPick = vi.fn();
  const models = [
    { id: "a", name: "Alpha", group: "Vendor one", contextWindow: 1000000 },
    { id: "b", name: "Beta", group: "Vendor two" },
  ];
  const { rerender } = render(
    <SharedModelPicker
      models={models}
      selected={[]}
      onPick={onPick}
      multiple
    />,
  );
  fireEvent.click(screen.getByRole("checkbox", { name: /Alpha/ }));
  expect(onPick).toHaveBeenCalledWith("a");
  rerender(
    <SharedModelPicker
      models={models}
      selected={["a"]}
      onPick={onPick}
      multiple
    />,
  );
  expect(screen.getByRole("checkbox", { name: /Alpha/ })).toBeChecked();
  expect(screen.getByText("Vendor two")).toBeInTheDocument();
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "Vendor two" },
  });
  expect(
    screen.queryByRole("checkbox", { name: /Alpha/ }),
  ).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("checkbox", { name: /Beta/ }));
  expect(onPick).toHaveBeenLastCalledWith("b");
});

it("isolates an unnamed provider instead of confusing it with All providers", () => {
  render(
    <SharedModelPicker
      models={[
        { id: "a", name: "Alpha" },
        { id: "b", name: "Beta", group: "Vendor one" },
        { id: "c", name: "Gamma", group: "Vendor two" },
      ]}
      selected={[]}
      onPick={vi.fn()}
    />,
  );
  fireEvent.click(
    within(screen.getByRole("navigation")).getByRole("button", {
      name: "modelProviders.title",
    }),
  );
  expect(screen.getByRole("radio", { name: "Alpha" })).toBeInTheDocument();
  expect(
    screen.queryByRole("radio", { name: "Beta · Vendor one" }),
  ).not.toBeInTheDocument();
  fireEvent.click(
    within(screen.getByRole("navigation")).getByRole("button", {
      name: "agentConnections.allProviders",
    }),
  );
  expect(
    screen.getByRole("radio", { name: "Beta · Vendor one" }),
  ).toBeInTheDocument();
});

it("keeps a long provider containing the current single choice expanded and disables picks when busy", () => {
  const pick = vi.fn();
  const { rerender } = render(
    <SharedModelPicker
      models={[
        ...Array.from({ length: 9 }, (_, index) => ({
          id: String(index),
          name: `Model ${index}`,
          group: "Vendor",
        })),
        { id: "other", name: "Other", group: "Other vendor" },
      ]}
      selected={["8"]}
      onPick={pick}
    />,
  );
  expect(screen.getByRole("radio", { name: "Model 8 · Vendor" })).toBeChecked();
  rerender(
    <SharedModelPicker
      models={[{ id: "a", name: "Alpha", group: "Vendor" }]}
      selected={[]}
      onPick={pick}
      disabled
    />,
  );
  fireEvent.keyDown(screen.getByRole("searchbox"), { key: "ArrowDown" });
  fireEvent.click(screen.getByRole("radio", { name: "Alpha · Vendor" }));
  expect(pick).not.toHaveBeenCalled();
});

it("searches the exact model ID without adding reasoning or image badges", () => {
  render(
    <SharedModelPicker
      models={[
        {
          id: "alias-a",
          modelId: "exact-vendor-model",
          name: "My model",
          group: "Vendor",
          reasoningLevels: ["low", "medium", "high"],
          images: true,
        },
        { id: "alias-b", name: "Unknown model", group: "Vendor" },
      ]}
      selected={[]}
      onPick={vi.fn()}
    />,
  );
  expect(screen.queryByText("low–high")).not.toBeInTheDocument();
  expect(
    screen.queryByRole("img", { name: "modelProviders.acceptsImages" }),
  ).not.toBeInTheDocument();
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "exact-vendor-model" },
  });
  expect(screen.getByRole("radio", { name: /My model/ })).toBeInTheDocument();
  expect(
    screen.queryByRole("radio", { name: /Unknown model/ }),
  ).not.toBeInTheDocument();
});

it("omits provider navigation when an Agent menu only has a native model", () => {
  render(
    <SharedModelPicker
      variant="agent"
      models={[
        {
          id: "native",
          name: "opus[1m]",
          source: "native",
          disabled: true,
        },
      ]}
      selected={["native"]}
    />,
  );
  expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
  const native = screen.getByRole("radio", { name: "opus[1m]" });
  expect(native).toBeChecked();
  expect(native).toBeDisabled();
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "missing-model" },
  });
  expect(screen.queryByRole("radio")).not.toBeInTheDocument();
  expect(screen.getByText("modelPicker.empty")).toBeInTheDocument();
});

it("keeps the native model visible when the last shared provider disappears", () => {
  const native = {
    id: "native",
    name: "opus[1m]",
    source: "native" as const,
    disabled: true,
  };
  const { rerender } = render(
    <SharedModelPicker
      variant="agent"
      models={[native, { id: "shared", name: "Shared", group: "Vendor" }]}
      selected={["native"]}
    />,
  );
  fireEvent.click(
    within(screen.getByRole("navigation")).getByRole("button", {
      name: "Vendor",
    }),
  );
  expect(screen.queryByRole("radio", { name: native.name })).toBeNull();
  rerender(
    <SharedModelPicker
      variant="agent"
      models={[native]}
      selected={["native"]}
    />,
  );
  expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
  expect(screen.getByRole("radio", { name: native.name })).toBeChecked();
});

it("uses a search-first Agent menu with icon navigation and explicit routing sources", () => {
  const pick = vi.fn();
  const disconnect = vi.fn();
  const { container } = render(
    <SharedModelPicker
      variant="agent"
      description="Configuration recovery information"
      models={[
        {
          id: "native",
          name: "Native model",
          source: "native",
          disabled: true,
        },
        { id: "route", name: "Smart · routing group", group: "routing" },
        { id: "a", name: "Alpha", group: "Vendor" },
      ]}
      selected={["native"]}
      onPick={pick}
      onDisconnect={disconnect}
    />,
  );
  const panel = container.querySelector(".mp-agent-model-picker")!;
  expect(panel.firstElementChild).toContainElement(
    screen.getByRole("searchbox"),
  );
  expect(panel.lastElementChild).toHaveTextContent(
    "Configuration recovery information",
  );
  const rail = screen.getByRole("navigation");
  expect(within(rail).getByRole("button", { name: "Vendor" })).toHaveAttribute(
    "title",
    "Vendor",
  );
  expect(within(rail).queryByText("Vendor")).not.toBeInTheDocument();
  expect(
    within(
      screen.getByRole("radio", { name: "Smart · routing group" }),
    ).getByText("agentConnections.viaVary"),
  ).toBeInTheDocument();
  expect(
    within(screen.getByRole("radio", { name: "Native model" })).queryByText(
      "agentConnections.viaVary",
    ),
  ).not.toBeInTheDocument();
  fireEvent.click(
    screen.getByRole("button", { name: "agentConnections.restore" }),
  );
  expect(disconnect).toHaveBeenCalledOnce();
  expect(pick).not.toHaveBeenCalled();
  fireEvent.click(within(rail).getByRole("button", { name: "Vendor" }));
  expect(
    screen.getByRole("radio", { name: "Alpha · Vendor" }),
  ).toBeInTheDocument();
  expect(
    screen.queryByRole("radio", { name: "Smart · routing group" }),
  ).not.toBeInTheDocument();
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "Smart" },
  });
  fireEvent.keyDown(screen.getByRole("searchbox"), { key: "ArrowDown" });
  expect(
    screen.getByRole("radio", { name: "Smart · routing group" }),
  ).toHaveFocus();
  fireEvent.keyDown(
    screen.getByRole("radio", { name: "Smart · routing group" }),
    {
      key: "Enter",
    },
  );
  expect(pick).toHaveBeenCalledExactlyOnceWith("route");
});

it("moves through available choices with the keyboard and keeps the multi-picker open", () => {
  const pick = vi.fn();
  render(
    <SharedModelPicker
      models={[
        { id: "a", name: "Alpha", group: "Vendor" },
        { id: "off", name: "Disabled", group: "Vendor", disabled: true },
        { id: "b", name: "Beta", group: "Vendor" },
      ]}
      selected={[]}
      onPick={pick}
      multiple
    />,
  );
  fireEvent.keyDown(screen.getByRole("searchbox"), { key: "ArrowDown" });
  expect(
    screen.getByRole("checkbox", { name: "Alpha · Vendor" }),
  ).toHaveFocus();
  fireEvent.keyDown(screen.getByRole("checkbox", { name: "Alpha · Vendor" }), {
    key: "ArrowDown",
  });
  expect(screen.getByRole("checkbox", { name: "Beta · Vendor" })).toHaveFocus();
  fireEvent.keyDown(screen.getByRole("checkbox", { name: "Beta · Vendor" }), {
    key: "Enter",
  });
  expect(pick).toHaveBeenCalledWith("b");
  expect(
    screen.getByRole("checkbox", { name: "Alpha · Vendor" }),
  ).toBeInTheDocument();
});

it("does not apply an already selected starting model again", () => {
  const pick = vi.fn();
  render(
    <SharedModelPicker
      models={[{ id: "a", name: "Alpha", group: "Vendor" }]}
      selected={["a"]}
      onPick={pick}
    />,
  );
  fireEvent.click(screen.getByRole("radio", { name: "Alpha · Vendor" }));
  expect(pick).not.toHaveBeenCalled();
});

it("displays a disabled reason label and dimmed styling rules for unselected disabled choices while keeping checked native rows crisp", () => {
  const pick = vi.fn();
  render(
    <SharedModelPicker
      variant="agent"
      models={[
        {
          id: "native",
          name: "Native default",
          source: "native",
          disabled: true,
          disabledReason: "Selected",
        },
        {
          id: "used",
          name: "Alpha",
          group: "Vendor",
          disabled: true,
          disabledReason: "Selected",
        },
        { id: "free", name: "Beta", group: "Vendor" },
      ]}
      selected={["native"]}
      onPick={pick}
    />,
  );
  const used = screen.getByRole("radio", { name: "Alpha · Vendor" });
  expect(used).toBeDisabled();
  expect(used).toHaveAttribute("aria-checked", "false");
  expect(used).toHaveAttribute("title", "Alpha · Vendor · Selected");
  expect(used.querySelector(".mp-am-disabled-reason")).toHaveTextContent(
    "Selected",
  );
  fireEvent.click(used);
  expect(pick).not.toHaveBeenCalled();

  const native = screen.getByRole("radio", { name: "Native default" });
  expect(native).toBeDisabled();
  expect(native).toHaveAttribute("aria-checked", "true");
  expect(native.querySelector(".mp-am-disabled-reason")).toBeNull();
  expect(native.querySelector(".mp-am-check svg")).not.toBeNull();

  const css = readFileSync("src/components/models/model-picker.css", "utf8");
  expect(css).toMatch(
    /\.mp-agent-model-picker\s+\.mp-am-row:not\(:disabled\):is\(:hover,\s*:focus-visible\)/,
  );
  expect(css).toMatch(
    /\.mp-agent-model-picker\s+\.mp-am-row:disabled\s*\{[^}]*opacity:\s*0\.45/,
  );
  expect(css).toMatch(
    /\.mp-agent-model-picker\s+\.mp-am-row\[aria-checked="true"\]:disabled\s*\{[^}]*opacity:\s*1/,
  );
});
