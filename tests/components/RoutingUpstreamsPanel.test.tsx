import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { RoutingUpstreamsPanel } from "@/components/providers/RoutingUpstreamsPanel";
import {
  routingUpstreamsApi,
  type RoutingUpstream,
} from "@/lib/api/routingUpstreams";
import { intentRoutingApi } from "@/lib/api/intentRouting";
import { providerImportApi } from "@/lib/api/providerImport";
import { fetchModelsForConfig } from "@/lib/api/model-fetch";
import { detectProviderProtocols } from "@/lib/api/provider-protocol-detection";
import i18n from "i18next";
import { copyText } from "@/lib/clipboard";
import { toast } from "sonner";

vi.mock("sonner", () => ({
  toast: {
    error: vi.fn(),
    dismiss: vi.fn(),
    success: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));
vi.mock("@/lib/api/providerImport", () => ({
  providerImportApi: { preview: vi.fn(), import: vi.fn() },
}));

vi.mock("@/lib/clipboard", () => ({ copyText: vi.fn() }));
import {
  finishDialogAnimation,
  mockDialogAnimationStyles,
} from "../utils/dialogAnimation";
vi.mock("@/lib/api/model-fetch", () => ({ fetchModelsForConfig: vi.fn() }));
vi.mock("@/lib/api/provider-protocol-detection", () => ({
  detectProviderProtocols: vi.fn(),
}));
vi.mock("@/lib/api/intentRouting", () => ({
  intentRoutingApi: { providers: vi.fn(async () => []) },
}));

vi.mock("@/lib/api/routingUpstreams", () => ({
  routingUpstreamsApi: {
    fetchIcon: vi.fn(),
    list: vi.fn(),
    discover: vi.fn(),
    save: vi.fn(),
    remove: vi.fn(),
    probe: vi.fn(),
    editor: vi.fn(),
    codexQuota: vi.fn(),
    quota: vi.fn(),
    keys: vi.fn(async () => []),
  },
}));
function mount(
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } }),
  onEditingChange?: (state: { dirty: boolean; busy: boolean }) => void,
) {
  return render(
    <QueryClientProvider client={client}>
      <RoutingUpstreamsPanel onEditingChange={onEditingChange} />
    </QueryClientProvider>,
  );
}
beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(copyText).mockResolvedValue(undefined);
  vi.mocked(routingUpstreamsApi.list).mockResolvedValue([]);
  vi.mocked(routingUpstreamsApi.save).mockImplementation(async (value) => ({
    ...value,
    revision: 1,
    hasApiKey: true,
  }));
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it.each(["magpie", "cc-switch", "claude-code", "codex", "opencode"])(
  "reports a successful %s import and returns to the refreshed list",
  async (id) => {
    vi.mocked(providerImportApi.preview).mockResolvedValue([
      {
        id,
        name: "Fixture source",
        path: "",
        found: true,
        items: [
          {
            reference: "fixture",
            fingerprint: "digest",
            name: "Fixture relay",
            host: "relay.example",
            modelCount: 1,
            status: "new",
            enabled: true,
          },
        ],
      },
    ]);
    vi.mocked(providerImportApi.import).mockResolvedValue({
      added: 1,
      skipped: 0,
    });
    mount();
    const add = await screen.findByRole("button", {
      name: "modelProviders.add",
    });
    await waitFor(() => expect(add).toBeEnabled());
    fireEvent.click(add);
    fireEvent.click(
      screen.getByRole("button", { name: /routingUpstreams.import/ }),
    );
    const dialog = await screen.findByRole("dialog", {
      name: "providerImport.title",
    });
    await within(dialog).findByRole("checkbox", { name: "Fixture relay" });
    fireEvent.click(
      within(dialog).getByRole("button", { name: "providerFlow.import" }),
    );
    expect(
      await screen.findByRole("heading", { name: "modelProviders.title" }),
    ).toBeVisible();
    expect(dialog).not.toBeInTheDocument();
    expect(toast.success).toHaveBeenCalledWith(
      "providerImport.success",
      expect.any(Object),
    );
    await waitFor(() =>
      expect(routingUpstreamsApi.list).toHaveBeenCalledTimes(2),
    );
  },
);
describe("provider loading", () => {
  it("keeps a safe load failure in context and retries from the list", async () => {
    vi.mocked(routingUpstreamsApi.list)
      .mockRejectedValueOnce(new Error("synthetic-private-error"))
      .mockResolvedValueOnce([]);
    mount();

    const error = await screen.findByRole("alert");
    expect(error).toHaveTextContent("modelProviders.errors.loadProviders");
    expect(error).not.toHaveTextContent("synthetic-private-error");
    expect(screen.queryByText("modelProviders.empty")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "common.retry" }));

    expect(await screen.findByText("modelProviders.empty")).toBeVisible();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("does not query API allowances for an original provider or its saved copy", async () => {
    const source = {
      kind: "api" as const,
      apiFormat: "openai_chat" as const,
      baseUrl: "https://relay.example/v1",
      models: [{ id: "synthetic-model" }],
      catalog: [],
      mode: "vendor" as const,
      groupsOnly: false,
    };
    const rows = ["original", "copy"].map((id) => ({
      schemaVersion: 1 as const,
      id,
      name: `Synthetic ${id}`,
      revision: 1,
      hasApiKey: true,
      source,
    }));
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue(rows);
    vi.mocked(routingUpstreamsApi.quota).mockRejectedValue(
      new Error("synthetic-private-error"),
    );
    mount();
    for (const record of rows) {
      const row = await screen.findByRole("article", { name: record.name });
      expect(within(row).getByText(/relay\.example/)).toBeVisible();
      expect(within(row).queryByRole("status")).not.toBeInTheDocument();
    }
    expect(routingUpstreamsApi.quota).not.toHaveBeenCalled();
    expect(
      screen.queryByText("codexProvider.quotaFailed"),
    ).not.toBeInTheDocument();
  });

  it("preserves loaded rows during background refresh", async () => {
    const client = new QueryClient();
    const record = {
      schemaVersion: 1 as const,
      id: "cached",
      revision: 1,
      name: "Synthetic cached provider",
      hasApiKey: false,
      source: {
        kind: "api" as const,
        apiFormat: "openai_chat" as const,
        baseUrl: "https://cached.example/v1",
        models: [],
        catalog: [],
        mode: "vendor" as const,
        groupsOnly: false,
      },
    };
    client.setQueryData(["routing-upstreams"], [record]);
    vi.mocked(routingUpstreamsApi.list).mockReturnValue(new Promise(() => {}));
    const view = mount(client);
    expect(
      await screen.findByRole("article", { name: record.name }),
    ).toBeVisible();
    expect(view.container.querySelector(".pv-list-skeleton")).toBeNull();
  });
  it("shows decorative list skeletons until an empty response arrives", async () => {
    let resolve!: (value: []) => void;
    vi.mocked(routingUpstreamsApi.list).mockReturnValue(
      new Promise((done) => {
        resolve = done;
      }),
    );
    const view = mount();
    const status = screen.getByRole("status", { name: "common.loading" });
    expect(status).toHaveAttribute("aria-busy", "true");
    expect(status.querySelectorAll(".pv-skeleton-row").length).toBeGreaterThan(
      1,
    );
    expect(within(status).queryByRole("button")).not.toBeInTheDocument();
    expect(screen.queryByText("modelProviders.empty")).not.toBeInTheDocument();
    await act(async () => resolve([]));
    expect(await screen.findByText("modelProviders.empty")).toBeVisible();
    expect(view.container.querySelector(".pv-list-skeleton")).toBeNull();
  });
});
describe("provider setup-help shortcut", () => {
  it("copies the onboarding prompt from the header before the add action", async () => {
    mount();
    const button = screen.getByRole("button", {
      name: "onboarding.copyForAgent",
    });
    const actions = within(button.parentElement!);
    expect(actions.getAllByRole("button")).toEqual([
      button,
      actions.getByRole("button", { name: "modelProviders.add" }),
    ]);
    await act(async () => fireEvent.click(button));
    expect(copyText).toHaveBeenCalledWith("onboarding.helpPrompt");
    expect(button).toHaveAccessibleName("common.copied");
    expect(button).toBeEnabled();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
  });

  it("shows a safe copy error and clears it after a successful retry", async () => {
    vi.mocked(copyText).mockRejectedValueOnce(
      new Error("Synthetic private detail"),
    );
    mount();
    const button = screen.getByRole("button", {
      name: "onboarding.copyForAgent",
    });
    await act(async () => fireEvent.click(button));
    expect(toast.error).toHaveBeenCalledWith(
      "onboarding.copyFailed",
      expect.any(Object),
    );
    expect(
      screen.queryByText("Synthetic private detail"),
    ).not.toBeInTheDocument();
    expect(button).toBeEnabled();
    await act(async () => fireEvent.click(button));
    expect(button).toHaveAccessibleName("common.copied");
    expect(screen.queryByText("onboarding.copyFailed")).not.toBeInTheDocument();
  });

  it("returns to the Agent label two seconds after the latest copy", async () => {
    vi.useFakeTimers();
    try {
      const view = mount();
      const button = screen.getByRole("button", {
        name: "onboarding.copyForAgent",
      });
      await act(async () => fireEvent.click(button));
      act(() => vi.advanceTimersByTime(1500));
      await act(async () => fireEvent.click(button));
      act(() => vi.advanceTimersByTime(1999));
      expect(button).toHaveAccessibleName("common.copied");
      act(() => vi.advanceTimersByTime(1));
      expect(button).toHaveAccessibleName("onboarding.copyForAgent");
      expect(copyText).toHaveBeenCalledTimes(2);
      view.unmount();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("global upstream editor", () => {
  const primary = {
    schemaVersion: 1 as const,
    id: "primary",
    name: "Synthetic primary",
    revision: 4,
    hasApiKey: true,
    source: {
      kind: "api" as const,
      catalog: [],
      mode: "picked" as const,
      groupsOnly: false,
      apiFormat: "openai_responses" as const,
      baseUrl: "https://primary.example/v1",
      models: [
        { model: "large-model", contextWindow: 1000000, contextSource: "user" },
        {
          model: "small-model",
          contextWindow: 128000,
          contextSource: "vendor",
        },
      ],
    },
  };
  it("does not warn on provider enable or save for legacy all-off keys", async () => {
    const transport = {
      endpoints: {},
      fullUrl: false,
      primaryOff: true,
      keys: [{ id: "backup", name: "Backup", enabled: false }],
    };
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      { ...primary, enabled: false, transport },
    ]);
    vi.mocked(routingUpstreamsApi.save).mockImplementation(async (value) => ({
      ...value,
      revision: value.revision + 1,
    }));
    mount(new QueryClient());
    fireEvent.change(await screen.findByLabelText("modelProviders.find"), {
      target: { value: primary.name },
    });
    fireEvent.click(
      await screen.findByRole("switch", {
        name: `modelPicker.enableProvider ${primary.name}`,
      }),
    );
    await waitFor(() => expect(routingUpstreamsApi.save).toHaveBeenCalled());
    expect(toast.warning).not.toHaveBeenCalled();
    expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
      expect.objectContaining({ enabled: true, transport }),
    );
  });
  it("acknowledges a saved toggle while catalog queries are still pending", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.save).mockImplementation(async (value) => ({
      ...value,
      revision: value.revision + 1,
    }));
    mount(client);
    const toggle = await screen.findByRole("switch", {
      name: `modelPicker.enableProvider ${primary.name}`,
    });
    fireEvent.change(screen.getByLabelText("modelProviders.find"), {
      target: { value: primary.name },
    });
    vi.spyOn(client, "invalidateQueries").mockReturnValue(
      new Promise(() => {}),
    );
    fireEvent.click(toggle);
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledTimes(1),
    );
    await waitFor(() =>
      expect(
        screen.getByRole("switch", {
          name: `modelPicker.enableProvider ${primary.name}`,
        }),
      ).toBeEnabled(),
    );
    expect(client.getQueryData(["routing-upstreams"])).toEqual([
      expect.objectContaining({ id: primary.id, revision: 5, enabled: false }),
    ]);
    fireEvent.click(
      screen.getByRole("switch", {
        name: `modelPicker.enableProvider ${primary.name}`,
      }),
    );
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledTimes(2),
    );
    expect(routingUpstreamsApi.save).toHaveBeenLastCalledWith(
      expect.objectContaining({ revision: 5, enabled: true }),
    );
  });
  it.each([
    [0, "generic-model-y"],
    [0.999, "generic-memory"],
  ] as const)(
    "assigns a stable built-in icon when creating a custom provider (random %s)",
    async (randomValue, icon) => {
      mount();
      const add = await screen.findByRole("button", {
        name: "modelProviders.add",
      });
      await waitFor(() => expect(add).toBeEnabled());
      fireEvent.click(add);
      const random = vi.spyOn(Math, "random").mockReturnValue(randomValue);
      fireEvent.click(
        await screen.findByRole("button", { name: "providerFlow.custom" }),
      );
      const preview = () =>
        screen.getByRole("dialog").querySelector(".pv-icon-preview svg")
          ?.outerHTML;
      const selected = preview();
      expect(selected).toBeTruthy();
      random.mockReturnValue(0.5);
      fireEvent.change(screen.getByLabelText("modelProviders.name"), {
        target: { value: "Synthetic new provider" },
      });
      fireEvent.change(screen.getByLabelText("modelProviders.baseUrl"), {
        target: { value: "https://new.example/v1" },
      });
      fireEvent.change(screen.getByLabelText("modelProviders.apiKey"), {
        target: { value: "synthetic-key" },
      });
      expect(preview()).toBe(selected);
      fireEvent.click(screen.getByRole("button", { name: "common.add" }));
      await waitFor(() =>
        expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
          expect.objectContaining({ icon, name: "Synthetic new provider" }),
        ),
      );
    },
  );

  it("retains an existing provider's saved icon while editing and saving", async () => {
    const saved = { ...primary, icon: "generic-api" };
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([saved]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    vi.spyOn(Math, "random").mockReturnValue(0.999);
    fireEvent.change(screen.getByLabelText("modelProviders.name"), {
      target: { value: "Synthetic renamed" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({ icon: saved.icon }),
      ),
    );
  });

  it("keeps a renamed provider when a background read already returned its new ID", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.save).mockImplementation(async (value) => {
      const saved = {
        ...value,
        id: "renamed-provider",
        revision: value.revision + 1,
      };
      client.setQueryData(["routing-upstreams"], [saved]);
      return saved;
    });
    mount(client);
    fireEvent.click(
      await screen.findByRole("button", {
        name: `common.edit ${primary.name}`,
      }),
    );
    fireEvent.change(await screen.findByLabelText("modelProviders.name"), {
      target: { value: "Renamed provider" },
    });
    vi.spyOn(client, "invalidateQueries").mockReturnValue(
      new Promise(() => {}),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledTimes(1),
    );
    await waitFor(() =>
      expect(client.getQueryData(["routing-upstreams"])).toEqual([
        expect.objectContaining({ id: "renamed-provider", revision: 5 }),
      ]),
    );
  });

  it("edits the provider name without exposing or changing its saved identity", async () => {
    const saved = { ...primary, notes: "Synthetic original note" };
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([saved]);
    vi.mocked(routingUpstreamsApi.editor).mockResolvedValue(saved);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    const name = await screen.findByLabelText("modelProviders.name");
    expect(screen.queryByLabelText("ID")).not.toBeInTheDocument();
    expect(
      screen.queryByText("providerEditor.idReference"),
    ).not.toBeInTheDocument();
    expect(screen.queryByLabelText("provider.notes")).not.toBeInTheDocument();
    fireEvent.change(name, { target: { value: "Renamed provider" } });
    vi.mocked(routingUpstreamsApi.probe).mockResolvedValue([]);
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await waitFor(() =>
      expect(routingUpstreamsApi.probe).toHaveBeenCalledWith(
        saved.id,
        saved.revision,
        "large-model",
      ),
    );
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled(),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          id: saved.id,
          name: "Renamed provider",
          notes: "Synthetic original note",
        }),
      ),
    );
  });
  it("rejects a duplicate provider name after trimming and case folding, while allowing its own name", async () => {
    const other = { ...primary, id: "other", name: "Second relay" };
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary, other]);
    vi.mocked(routingUpstreamsApi.editor).mockResolvedValue(primary);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: `common.edit ${primary.name}`,
      }),
    );
    const name = await screen.findByLabelText("modelProviders.name");
    const save = screen.getByRole("button", { name: "common.save" });
    expect(save).toBeEnabled();
    fireEvent.change(name, { target: { value: "  SECOND RELAY  " } });
    expect(name).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "modelProviders.nameExists",
    );
    expect(save).toBeDisabled();
    fireEvent.submit(name.closest("form")!);
    expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
    fireEvent.change(name, { target: { value: "Renamed relay" } });
    expect(save).toBeEnabled();
    fireEvent.click(save);
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({ id: primary.id, name: "Renamed relay" }),
      ),
    );
  });

  it.each(["Synthetic primary", "  SYNTHETIC PRIMARY  "])(
    "allows editing a legacy duplicate with its original normalized name: %s",
    async (unchangedName) => {
      const duplicate = {
        ...primary,
        id: "legacy-duplicate",
        name: " SYNTHETIC PRIMARY ",
      };
      const other = { ...primary, id: "other", name: "Second relay" };
      vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
        primary,
        duplicate,
        other,
      ]);
      vi.mocked(routingUpstreamsApi.editor).mockResolvedValue(primary);
      mount();
      fireEvent.click(
        await screen.findByRole("button", {
          name: `common.edit ${primary.name}`,
        }),
      );
      const name = await screen.findByLabelText("modelProviders.name");
      const save = screen.getByRole("button", { name: "common.save" });
      expect(name).toHaveAttribute("aria-invalid", "false");
      expect(save).toBeEnabled();
      fireEvent.change(name, { target: { value: "Second relay" } });
      expect(name).toHaveAttribute("aria-invalid", "true");
      expect(save).toBeDisabled();
      fireEvent.change(name, { target: { value: unchangedName } });
      expect(name).toHaveAttribute("aria-invalid", "false");
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      expect(save).toBeEnabled();
      fireEvent.click(screen.getByRole("button", { name: "small-model" }));
      fireEvent.click(save);
      await waitFor(() =>
        expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
          expect.objectContaining({
            id: primary.id,
            source: expect.objectContaining({
              models: [primary.source.models[0]],
            }),
          }),
        ),
      );
    },
  );

  it("keeps a conflicting draft editable when the backend detects a name created after loading", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.editor).mockResolvedValue(primary);
    vi.mocked(routingUpstreamsApi.save).mockRejectedValue(
      "routingUpstreams.nameExists",
    );
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: `common.edit ${primary.name}`,
      }),
    );
    const name = await screen.findByLabelText("modelProviders.name");
    fireEvent.change(name, { target: { value: "Conflicting relay" } });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(name).toHaveAttribute("aria-invalid", "true"));
    expect(name).toHaveValue("Conflicting relay");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "modelProviders.nameExists",
    );
    expect(toast.error).toHaveBeenCalledWith(
      "modelProviders.errors.save",
      expect.objectContaining({ description: "modelProviders.nameExists" }),
    );
    fireEvent.change(name, { target: { value: "Available relay" } });
    expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
  });
  it("saves selected catalog models without exposing removed manual-entry controls", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    expect(screen.queryByLabelText("providerEditor.addModelId")).toBeNull();
    expect(
      screen.queryByRole("button", { name: "providerEditor.addModel" }),
    ).toBeNull();
    fireEvent.click(
      screen.getByRole("checkbox", { name: "providerEditor.selectAll" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "small-model" }));
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          source: expect.objectContaining({
            mode: "picked",
            models: [primary.source.models[1]],
          }),
        }),
      ),
    );
  });
  it("loads models only on the fetch button and preserves edits made while fetching", async () => {
    let resolve!: (rows: Array<{ id: string; ownedBy: string }>) => void;
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.discover).mockReturnValue(
      new Promise((done) => {
        resolve = done;
      }),
    );
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    const fetch = screen.getByRole("button", {
      name: "providerForm.fetchModels",
    });
    fireEvent.click(fetch);
    expect(fetch).toHaveAttribute("aria-busy", "true");
    expect(fetch).toBeDisabled();
    const name = screen.getByLabelText("modelProviders.name");
    expect(name).toBeEnabled();
    expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "common.cancel" })).toBeEnabled();
    const small = screen.getByRole("button", { name: "small-model" });
    expect(small).toBeEnabled();
    fireEvent.change(name, { target: { value: "Renamed during discovery" } });
    fireEvent.click(small);
    fireEvent.click(fetch);
    expect(routingUpstreamsApi.discover).toHaveBeenCalledTimes(1);
    await act(async () => resolve([{ id: "fresh-model", ownedBy: "" }]));
    expect(fetch).toBeEnabled();
    expect(fetch).toHaveAttribute("aria-busy", "false");
    expect(name).toHaveValue("Renamed during discovery");
    expect(screen.getByRole("button", { name: "small-model" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    expect(
      screen.getByRole("button", { name: "fresh-model" }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          name: "Renamed during discovery",
          source: expect.objectContaining({ mode: "picked" }),
        }),
      ),
    );
  });

  it("ignores discovery results after the endpoint changes and allows a fresh request", async () => {
    let resolve!: (rows: Array<{ id: string; ownedBy: string }>) => void;
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.discover).mockReturnValueOnce(
      new Promise((done) => {
        resolve = done;
      }),
    );
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    const fetch = screen.getByRole("button", {
      name: "providerForm.fetchModels",
    });
    fireEvent.click(fetch);
    const endpoint = screen.getByLabelText("modelProviders.baseUrl");
    expect(endpoint).toBeEnabled();
    fireEvent.change(endpoint, {
      target: { value: "https://changed.example/v1" },
    });
    await act(async () => resolve([{ id: "stale-model", ownedBy: "" }]));
    expect(
      screen.queryByRole("button", { name: "stale-model" }),
    ).not.toBeInTheDocument();
    expect(endpoint).toHaveValue("https://changed.example/v1");
    expect(fetch).toBeEnabled();
    fireEvent.change(endpoint, { target: { value: primary.source.baseUrl } });
    vi.mocked(routingUpstreamsApi.discover).mockResolvedValueOnce([
      { id: "current-model", ownedBy: "" },
    ]);
    fireEvent.click(fetch);
    expect(
      await screen.findByRole("button", { name: "current-model" }),
    ).toBeInTheDocument();
  });

  it("can save during discovery and isolates a reopened editor from the previous request", async () => {
    let first!: (rows: Array<{ id: string; ownedBy: string }>) => void;
    let second!: (rows: Array<{ id: string; ownedBy: string }>) => void;
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.discover)
      .mockReturnValueOnce(
        new Promise((done) => {
          first = done;
        }),
      )
      .mockReturnValueOnce(
        new Promise((done) => {
          second = done;
        }),
      );
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );
    const save = screen.getByRole("button", { name: "common.save" });
    expect(save).toBeEnabled();
    fireEvent.click(save);
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledTimes(1),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "common.edit Synthetic primary" }),
    );
    const fetch = screen.getByRole("button", {
      name: "providerForm.fetchModels",
    });
    expect(fetch).toBeEnabled();
    fireEvent.click(fetch);
    await act(async () => first([{ id: "old-session-model", ownedBy: "" }]));
    expect(
      screen.queryByRole("button", { name: "old-session-model" }),
    ).not.toBeInTheDocument();
    expect(fetch).toHaveAttribute("aria-busy", "true");
    await act(async () => second([{ id: "new-session-model", ownedBy: "" }]));
    expect(
      await screen.findByRole("button", { name: "new-session-model" }),
    ).toBeInTheDocument();
    expect(fetch).toBeEnabled();
  });

  it("shows a saved supplier's discovery error inline and clears it on retry", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.discover)
      .mockRejectedValueOnce(new Error("Synthetic discovery failure"))
      .mockResolvedValueOnce([{ id: "retry-model", ownedBy: "" }]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    const fetch = screen.getByRole("button", {
      name: "providerForm.fetchModels",
    });
    fireEvent.click(fetch);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "modelProviders.errors.fetchModels",
    );
    await waitFor(() => expect(fetch).toHaveAttribute("aria-busy", "false"));
    expect(fetch).toBeEnabled();
    expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
    fireEvent.click(fetch);
    expect(
      await screen.findByRole("button", { name: "retry-model" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(routingUpstreamsApi.discover).toHaveBeenCalledTimes(2);
  });

  it.each(["close", "timeout"] as const)(
    "dismisses a new supplier's model discovery error via %s without leaving the draft",
    async (dismissal) => {
      vi.mocked(fetchModelsForConfig).mockRejectedValueOnce(
        new Error("synthetic-private-detail"),
      );
      mount();
      const add = await screen.findByRole("button", {
        name: "modelProviders.add",
      });
      await waitFor(() => expect(add).toBeEnabled());
      fireEvent.click(add);
      fireEvent.click(
        await screen.findByRole("button", { name: "providerFlow.custom" }),
      );
      const editor = screen.getByRole("dialog", {
        name: "providerFlow.custom",
      });
      const name = within(editor).getByLabelText("modelProviders.name");
      const endpoint = within(editor).getByLabelText("modelProviders.baseUrl");
      fireEvent.change(name, { target: { value: "Unsaved supplier" } });
      fireEvent.change(endpoint, {
        target: { value: "https://fixture.example/v1" },
      });
      fireEvent.change(within(editor).getByLabelText("modelProviders.apiKey"), {
        target: { value: "synthetic-key" },
      });
      const fetch = within(editor).getByRole("button", {
        name: "providerForm.fetchModels",
      });
      vi.useFakeTimers();
      try {
        await act(async () => fireEvent.click(fetch));
        const error = within(editor).getByRole("alert");
        expect(error).toHaveClass("pv-inline-provider-error");
        expect(error).toHaveTextContent("modelProviders.errors.fetchModels");
        expect(error).not.toHaveTextContent("synthetic-private-detail");
        expect(toast.error).not.toHaveBeenCalled();

        if (dismissal === "close") {
          fireEvent.click(
            within(error).getByRole("button", { name: "common.close" }),
          );
        } else {
          act(() => vi.advanceTimersByTime(5999));
          expect(error).toBeVisible();
          act(() => vi.advanceTimersByTime(1));
        }
        expect(within(editor).queryByRole("alert")).not.toBeInTheDocument();
        expect(screen.getAllByRole("dialog")).toEqual([editor]);
        expect(name).toHaveValue("Unsaved supplier");
        expect(endpoint).toHaveValue("https://fixture.example/v1");
        expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
      } finally {
        vi.useRealTimers();
      }
    },
  );

  it("uses a tri-state select-all checkbox beside model discovery", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.discover).mockResolvedValue([]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    const all = screen.getByRole("checkbox", {
      name: "providerEditor.selectAll",
    });
    const fetch = screen.getByRole("button", {
      name: "providerForm.fetchModels",
    });
    expect(all).toBeChecked();
    expect(all.closest("label")?.nextElementSibling).toBe(fetch);
    expect(
      screen.queryByRole("button", { name: "providerEditor.selectAll" }),
    ).toBeNull();
    expect(
      screen.queryByRole("button", { name: "providerEditor.selectNone" }),
    ).toBeNull();
    fireEvent.click(all);
    expect(all).not.toBeChecked();
    expect(screen.getByRole("button", { name: "small-model" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    fireEvent.click(screen.getByRole("button", { name: "small-model" }));
    expect(all).toHaveAttribute("aria-checked", "mixed");
    fireEvent.click(all);
    expect(all).toBeChecked();
    expect(all).not.toHaveAttribute("aria-checked", "mixed");
    expect(screen.getByRole("button", { name: "large-model" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    fireEvent.click(fetch);
    await waitFor(() =>
      expect(routingUpstreamsApi.discover).toHaveBeenCalled(),
    );
  });

  it("preserves image models when clearing the chat model selection", async () => {
    const image = { model: "synthetic-image", kind: "image" };
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      {
        ...primary,
        source: {
          ...primary.source,
          models: [...primary.source.models, image],
        },
      },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("checkbox", { name: "providerEditor.selectAll" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          source: expect.objectContaining({ models: [image], mode: "picked" }),
        }),
      ),
    );
  });

  it("applies select-all to the filtered models while retaining hidden selections", async () => {
    const catalog = Array.from({ length: 26 }, (_, index) => ({
      model: `synthetic-${index}`,
    }));
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      { ...primary, source: { ...primary.source, models: catalog } },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.change(
      screen.getByRole("searchbox", { name: "providerEditor.filterModels" }),
      { target: { value: "synthetic-25" } },
    );
    fireEvent.click(
      screen.getByRole("checkbox", { name: "providerEditor.selectAll" }),
    );
    expect(
      screen.getByRole("button", { name: "synthetic-25" }),
    ).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          source: expect.objectContaining({ models: catalog.slice(0, 25) }),
        }),
      ),
    );
  });

  it("keeps model discovery beside disabled select-all before a new provider has a catalog", async () => {
    mount();
    const add = await screen.findByRole("button", {
      name: "modelProviders.add",
    });
    await waitFor(() => expect(add).toBeEnabled());
    fireEvent.click(add);
    fireEvent.click(
      await screen.findByRole("button", { name: "providerFlow.custom" }),
    );
    const all = screen.getByRole("checkbox", {
      name: "providerEditor.selectAll",
    });
    const fetch = screen.getByRole("button", {
      name: "providerForm.fetchModels",
    });
    expect(all).toBeDisabled();
    expect(all.closest("label")?.nextElementSibling).toBe(fetch);
    expect(fetch).toBeDisabled();
  });

  it.each(["all", "partial", "empty", "limited"] as const)(
    "preselects a new provider's fetched models and saves the %s selection",
    async (selection) => {
      const catalog = [
        { id: "first-chat", ownedBy: null },
        { id: "second-chat", ownedBy: null },
        { id: "image-fixture", ownedBy: null, kind: "image" as const },
        ...(selection === "limited"
          ? Array.from({ length: 254 }, (_, index) => ({
              id: `extra-chat-${index}`,
              ownedBy: null,
            }))
          : []),
      ];
      vi.mocked(fetchModelsForConfig).mockResolvedValueOnce(catalog);
      mount();
      const add = await screen.findByRole("button", {
        name: "modelProviders.add",
      });
      await waitFor(() => expect(add).toBeEnabled());
      fireEvent.click(add);
      fireEvent.click(
        await screen.findByRole("button", { name: "providerFlow.custom" }),
      );
      fireEvent.change(screen.getByLabelText("modelProviders.name"), {
        target: { value: "Synthetic new provider" },
      });
      fireEvent.change(screen.getByLabelText("modelProviders.baseUrl"), {
        target: { value: "https://fixture.example/v1" },
      });
      fireEvent.change(screen.getByLabelText("modelProviders.apiKey"), {
        target: { value: "synthetic-key" },
      });

      const fetch = screen.getByRole("button", {
        name: "providerForm.fetchModels",
      });
      const selectAll = screen.getByRole("checkbox", {
        name: "providerEditor.selectAll",
      });
      fireEvent.click(fetch);
      const second = await screen.findByRole("button", { name: "second-chat" });
      const image = screen.getByRole("button", { name: "image-fixture" });
      if (selection === "limited") expect(selectAll).toBePartiallyChecked();
      else expect(selectAll).toBeChecked();
      expect(second).toHaveAttribute("aria-pressed", "true");
      expect(image).toHaveAttribute("aria-pressed", "true");

      if (selection === "partial") fireEvent.click(second);
      if (selection === "empty") {
        fireEvent.click(selectAll);
        fireEvent.click(image);
        vi.mocked(fetchModelsForConfig).mockResolvedValueOnce([
          ...catalog,
          { id: "refresh-chat", ownedBy: null },
        ]);
        fireEvent.click(fetch);
        expect(
          await screen.findByRole("button", { name: "refresh-chat" }),
        ).toHaveAttribute("aria-pressed", "false");
        expect(selectAll).not.toBeChecked();
      }

      const savedModels =
        selection === "empty"
          ? []
          : catalog
              .slice(0, 256)
              .filter(
                ({ id }) => selection !== "partial" || id !== "second-chat",
              )
              .map((row) => ({
                model: row.id,
                ...("kind" in row ? { kind: row.kind } : {}),
              }));
      fireEvent.click(screen.getByRole("button", { name: "common.add" }));
      await waitFor(() =>
        expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
          expect.objectContaining({
            source: expect.objectContaining({
              mode: "picked",
              models: savedModels,
            }),
          }),
        ),
      );
    },
  );

  it("shows subscription allowance beneath the provider name without opening the form", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      {
        ...primary,
        id: "codex",
        name: "Codex fixture",
        hasApiKey: false,
        source: { kind: "codex" },
        subscriptionPlans: ["ChatGPT Prolite"],
        reauthRequired: false,
        codexSettings: {
          accounts: ["selected"],
          mode: "vendor",
          models: [],
          groupsOnly: false,
        },
      },
    ]);
    vi.mocked(routingUpstreamsApi.editor).mockResolvedValue({
      ...primary,
      id: "codex",
      name: "Codex fixture",
      source: { kind: "codex" },
      codex: {
        settings: {
          accounts: ["selected"],
          mode: "vendor",
          models: [],
          groupsOnly: false,
        },
        accounts: [
          { id: "selected", login: "Fixture", native: false, ready: true },
        ],
        models: [],
      },
    });
    vi.mocked(routingUpstreamsApi.codexQuota).mockResolvedValue({
      credentialStatus: "valid",
      success: true,
      tiers: [{ name: "five_hour", utilization: 27, resetsAt: null }],
    } as never);
    mount();
    const row = await screen.findByRole("article", { name: "Codex fixture" });
    expect(
      await within(row).findByText("codexProvider.remaining"),
    ).toBeVisible();
    expect(within(row).getByText("ChatGPT Pro 100")).toBeVisible();
    expect(within(row).queryByText("ChatGPT / Codex")).not.toBeInTheDocument();
    expect(routingUpstreamsApi.codexQuota).toHaveBeenCalledWith("selected");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    fireEvent.click(
      within(row).getByRole("button", { name: "common.edit Codex fixture" }),
    );
    await screen.findByRole("dialog");
    expect(
      within(row).getByText("codexProvider.remaining"),
    ).toBeInTheDocument();
  });
  it.each([
    ["ChatGPT Prolite", "ChatGPT Pro 100"],
    ["ChatGPT Pro", "ChatGPT Pro 200"],
    ["ChatGPT Promax", "ChatGPT Pro 500"],
    ["ChatGPT Go", "ChatGPT Go"],
    ["ChatGPT Plus", "ChatGPT Plus"],
    ["ChatGPT Team", "ChatGPT Team"],
    ["ChatGPT Edu", "ChatGPT Edu"],
  ])("shows the %s plan on the provider row", async (plan, label) => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      {
        ...primary,
        id: "codex",
        name: "Codex fixture",
        hasApiKey: false,
        source: { kind: "codex" },
        subscriptionPlans: [plan],
        reauthRequired: false,
      },
    ] as never);
    mount();
    const row = await screen.findByRole("article", { name: "Codex fixture" });
    expect(within(row).getByText(label)).toBeVisible();
    expect(row.querySelector(".pv-key")).not.toHaveClass("imported");
  });
  it("shows ChatGPT for a valid sign-in with no known plan without claiming Plus", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      {
        ...primary,
        id: "codex",
        name: "Codex fixture",
        hasApiKey: false,
        source: { kind: "codex" },
        subscriptionPlans: [null],
        reauthRequired: false,
      },
    ] as never);
    mount();
    const row = await screen.findByRole("article", { name: "Codex fixture" });
    expect(within(row).getByText("ChatGPT")).toBeVisible();
    expect(row.querySelector(".pv-key")).not.toHaveClass("imported");
    expect(within(row).queryByText("ChatGPT Plus")).toBeNull();
  });
  it.each(["api", "disabled", "subscription"])(
    "opens row deletion confirmation without editing the %s provider",
    async (kind) => {
      const record =
        kind === "subscription"
          ? {
              ...primary,
              source: {
                kind: "subscription" as const,
                provider: "antigravity" as const,
                accountId: "fixture-account",
                models: [],
                catalog: [],
                mode: "picked" as const,
                groupsOnly: false,
              },
            }
          : { ...primary, enabled: kind !== "disabled" };
      vi.mocked(routingUpstreamsApi.list).mockResolvedValue([record]);
      mount();
      if (kind === "disabled")
        fireEvent.click(
          await screen.findByRole("button", {
            name: "modelProviders.turnedOff",
          }),
        );
      const row = await screen.findByRole("article", { name: record.name });
      const remove = within(row).getByRole("button", {
        name: `common.delete ${record.name}`,
      });
      const copy = within(row).getByRole("button", {
        name: `providerEditor.duplicate ${record.name}`,
      });
      expect(
        within(row).getByRole("switch").closest(".pv-row-state")
          ?.nextElementSibling,
      ).toBe(copy.closest(".pv-row-actions"));
      expect(copy.nextElementSibling).toBe(remove);
      if (kind === "subscription") expect(copy).toBeDisabled();
      else expect(copy).toBeEnabled();
      expect(remove.nextElementSibling).toHaveClass("pv-chevron");
      fireEvent.click(remove);
      expect(routingUpstreamsApi.editor).not.toHaveBeenCalled();
      expect(screen.queryByLabelText("modelProviders.name")).toBeNull();
      const confirm = screen.getByRole("dialog", {
        name: "modelProviders.delete",
      });
      expect(
        within(confirm).getByText(record.name, { exact: false }),
      ).toBeInTheDocument();
      expect(routingUpstreamsApi.remove).not.toHaveBeenCalled();
      fireEvent.click(
        within(confirm).getByRole("button", { name: "common.cancel" }),
      );
      expect(routingUpstreamsApi.remove).not.toHaveBeenCalled();
      expect(row).toBeInTheDocument();
    },
  );

  it.each([false, true])(
    "deletes the confirmed row with its revision and handles failure (failure: %s)",
    async (failure) => {
      const secondary = {
        ...primary,
        id: "secondary",
        name: "Synthetic secondary",
        revision: 7,
      };
      vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
        primary,
        secondary,
      ]);
      let finish!: () => void;
      vi.mocked(routingUpstreamsApi.remove).mockImplementationOnce(
        () =>
          new Promise((resolve, reject) => {
            finish = () =>
              failure ? reject("routingUpstreams.referenced") : resolve();
          }),
      );
      mount();
      const row = await screen.findByRole("article", { name: secondary.name });
      fireEvent.click(
        within(row).getByRole("button", {
          name: `common.delete ${secondary.name}`,
        }),
      );
      const confirm = within(
        screen.getByRole("dialog", { name: "modelProviders.delete" }),
      ).getByRole("button", { name: "common.confirm" });
      fireEvent.click(confirm);
      expect(confirm).toBeDisabled();
      fireEvent.click(confirm);
      expect(routingUpstreamsApi.remove).toHaveBeenCalledExactlyOnceWith(
        "secondary",
        7,
      );
      if (!failure)
        vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
      await act(async () => finish());
      await waitFor(() =>
        expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
      );
      expect(
        screen.getByRole("article", { name: primary.name }),
      ).toBeInTheDocument();
      if (failure) {
        expect(
          screen.getByRole("article", { name: secondary.name }),
        ).toBeInTheDocument();
        expect(toast.error).toHaveBeenCalledWith(
          "modelProviders.errors.remove",
          expect.objectContaining({ description: "modelProviders.referenced" }),
        );
      } else
        expect(
          screen.queryByRole("article", { name: secondary.name }),
        ).not.toBeInTheDocument();
      expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
      expect(routingUpstreamsApi.editor).not.toHaveBeenCalled();
    },
  );

  it("supports batch deleting providers from the manage action next to search", async () => {
    const secondary = {
      ...primary,
      id: "secondary",
      name: "Synthetic secondary",
      revision: 7,
    };
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary, secondary]);
    vi.mocked(routingUpstreamsApi.remove).mockResolvedValue(undefined);
    mount();
    await screen.findByRole("article", { name: "Synthetic primary" });
    fireEvent.click(
      screen.getByRole("button", { name: "modelProviders.manage" }),
    );
    expect(
      screen.getByRole("button", { name: "common.cancel" }),
    ).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("checkbox", { name: "modelProviders.selectAll" }),
    );
    expect(
      screen.getByRole("checkbox", { name: "Synthetic primary" }),
    ).toBeChecked();
    expect(
      screen.getByRole("checkbox", { name: "Synthetic secondary" }),
    ).toBeChecked();
    fireEvent.click(
      screen.getByRole("button", { name: "modelProviders.removeSelected" }),
    );
    fireEvent.click(
      within(
        screen.getByRole("dialog", { name: "modelProviders.removeSelected" }),
      ).getByRole("button", { name: "common.confirm" }),
    );
    await waitFor(() => {
      expect(routingUpstreamsApi.remove).toHaveBeenCalledWith("primary", 4);
      expect(routingUpstreamsApi.remove).toHaveBeenCalledWith("secondary", 7);
    });
    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: "common.cancel" }),
      ).not.toBeInTheDocument(),
    );
  });
  it.each([false, true])(
    "keeps batch deletion local and the count stable until completion (failure: %s)",
    async (failSecond) => {
      const translations = structuredClone(
        i18n.getResourceBundle("zh", "translation"),
      );
      i18n.addResourceBundle(
        "zh",
        "translation",
        {
          modelProviders: {
            removeSelected: "Delete selected ({{count}})",
            removeSelectedHint: "Delete {{count}} providers?",
          },
        },
        true,
        true,
      );
      try {
        const secondary = {
          ...primary,
          id: "secondary",
          name: "Synthetic secondary",
          revision: 7,
        };
        let remaining = [primary, secondary];
        vi.mocked(routingUpstreamsApi.list).mockImplementation(
          async () => remaining,
        );
        let finishFirst!: () => void;
        let finishSecond!: () => void;
        vi.mocked(routingUpstreamsApi.remove)
          .mockImplementationOnce(
            () =>
              new Promise<void>((resolve) => {
                finishFirst = () => {
                  remaining = [secondary];
                  resolve();
                };
              }),
          )
          .mockImplementationOnce(
            () =>
              new Promise<void>((resolve, reject) => {
                finishSecond = () => {
                  if (failSecond) reject("routingUpstreams.referenced");
                  else {
                    remaining = [];
                    resolve();
                  }
                };
              }),
          );
        const { container } = mount();
        fireEvent.click(
          await screen.findByRole("button", { name: "modelProviders.manage" }),
        );
        fireEvent.click(
          screen.getByRole("checkbox", { name: "modelProviders.selectAll" }),
        );
        fireEvent.click(
          screen.getByRole("button", { name: "Delete selected (2)" }),
        );
        const dialog = screen.getByRole("dialog", {
          name: "Delete selected (2)",
        });
        const confirm = within(dialog).getByRole("button", {
          name: "common.confirm",
        });
        fireEvent.click(confirm);
        expect(confirm).toHaveAttribute("aria-busy", "true");
        expect(confirm).toBeDisabled();
        expect(container.querySelector(".pv-query")).toBeEnabled();
        expect(container.querySelector(".pv-add-trigger")).toBeEnabled();
        fireEvent.click(confirm);
        expect(routingUpstreamsApi.remove).toHaveBeenCalledTimes(1);
        finishFirst();
        await waitFor(() =>
          expect(routingUpstreamsApi.remove).toHaveBeenCalledTimes(2),
        );
        expect(dialog).toHaveAccessibleName("Delete selected (2)");
        expect(dialog).toHaveAccessibleDescription("Delete 2 providers?");
        expect(dialog).toBeVisible();
        expect(
          container.querySelector('.pv-row input[type="checkbox"]'),
        ).toBeChecked();
        if (!failSecond) {
          vi.mocked(routingUpstreamsApi.list).mockImplementation(
            () => new Promise(() => {}),
          );
        }
        finishSecond();
        await waitFor(() =>
          expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
        );
        if (failSecond) {
          expect(toast.error).toHaveBeenCalledWith(
            "modelProviders.errors.remove",
            expect.objectContaining({
              description: "modelProviders.referenced",
            }),
          );
          expect(
            screen.getByRole("checkbox", { name: "Synthetic secondary" }),
          ).toBeChecked();
          expect(
            screen.getByRole("button", { name: "Delete selected (1)" }),
          ).toBeEnabled();
          expect(
            screen.queryByRole("article", { name: "Synthetic primary" }),
          ).not.toBeInTheDocument();
        } else {
          expect(screen.queryByRole("article")).not.toBeInTheDocument();
          const add = screen.getByRole("button", {
            name: "modelProviders.add",
          });
          expect(add).toBeEnabled();
          fireEvent.click(add);
          expect(
            await screen.findByRole("button", { name: "providerFlow.custom" }),
          ).toBeVisible();
        }
      } finally {
        i18n.removeResourceBundle("zh", "translation");
        i18n.addResourceBundle("zh", "translation", translations);
      }
    },
  );
  it("shows the selected subscription plan in the provider row without opening the editor", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      {
        ...primary,
        id: "codex-plus",
        name: "Synthetic subscription",
        source: { kind: "codex" },
        hasApiKey: false,
        subscriptionPlans: ["ChatGPT Plus"],
      },
    ] as never);
    mount();
    const row = await screen.findByRole("article", {
      name: "Synthetic subscription",
    });
    expect(within(row).getByText("ChatGPT Plus")).toBeVisible();
    expect(row.querySelector(".pv-key")).not.toHaveClass("imported");
    expect(within(row).queryByText("providerParity.subscription")).toBeNull();
    expect(routingUpstreamsApi.editor).not.toHaveBeenCalled();
    expect(routingUpstreamsApi.probe).not.toHaveBeenCalled();
  });
  it("shows distinct plans on disabled subscriptions and keeps unknown plans explicit", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      {
        ...primary,
        id: "codex-mixed",
        name: "Synthetic multiple plans",
        source: { kind: "codex" },
        hasApiKey: false,
        enabled: false,
        subscriptionPlans: ["ChatGPT Plus", "ChatGPT Plus", "ChatGPT Pro"],
      },
      {
        ...primary,
        id: "codex-unknown",
        name: "Synthetic unknown plan",
        source: { kind: "codex" },
        hasApiKey: false,
        subscriptionPlans: [null],
      },
    ] as never);
    mount();
    const unknown = await screen.findByRole("article", {
      name: "Synthetic unknown plan",
    });
    expect(
      within(unknown).getByText("providerParity.subscription"),
    ).toBeVisible();
    expect(unknown.querySelector(".pv-key")).toHaveClass("imported");
    fireEvent.click(
      screen.getByRole("button", { name: "modelProviders.turnedOff" }),
    );
    const mixed = await screen.findByRole("article", {
      name: "Synthetic multiple plans",
    });
    expect(mixed.querySelector(".pv-key")).toHaveTextContent(
      "ChatGPT Plus · ChatGPT Pro 200",
    );
    expect(mixed.querySelector(".pv-key")).toHaveAttribute(
      "title",
      "ChatGPT Plus · ChatGPT Pro 200",
    );
  });
  it("lets a custom provider choose an icon without hiding its name field and saves the choice", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.builtinIcons" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "API" }));
    expect(screen.getByLabelText("modelProviders.name")).toHaveValue(
      primary.name,
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({ icon: "generic-api" }),
      ),
    );
  });
  it("shows an imported provider icon instead of the server fallback", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      { ...primary, icon: "deepseek-color" },
    ]);
    mount();
    const trigger = await screen.findByRole("button", {
      name: "common.edit Synthetic primary",
    });
    expect(trigger.querySelector(".pv-logo svg title")).toHaveTextContent(
      "DeepSeek",
    );
    expect(trigger.querySelector(".lucide-server")).toBeNull();
  });
  it("keeps the custom name visible when choosing an icon before the first save", async () => {
    mount();
    const add = await screen.findByRole("button", {
      name: "modelProviders.add",
    });
    await waitFor(() => expect(add).toBeEnabled());
    fireEvent.click(add);
    fireEvent.click(
      await screen.findByRole("button", { name: "providerFlow.custom" }),
    );
    fireEvent.change(screen.getByLabelText("modelProviders.name"), {
      target: { value: "Synthetic custom" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.builtinIcons" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "API" }));
    expect(screen.getByLabelText("modelProviders.name")).toHaveValue(
      "Synthetic custom",
    );
  });
  it("keeps the provider editor content mounted until its closing animation finishes", async () => {
    mockDialogAnimationStyles();
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    mount();
    const trigger = await screen.findByRole("button", {
      name: "common.edit Synthetic primary",
    });
    fireEvent.click(trigger);
    const dialog = screen.getByRole("dialog", { name: "Synthetic primary" });
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.cancel" }),
    );
    expect(dialog).toBeInTheDocument();
    expect(dialog).toHaveAttribute("data-state", "closed");
    expect(
      within(dialog).getByRole("textbox", { name: "modelProviders.baseUrl" }),
    ).toHaveValue(primary.source.baseUrl);
    finishDialogAnimation(dialog);
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
    await waitFor(() => expect(trigger).toHaveFocus());
  });
  it("opens the framed provider dialog while retaining the list behind it and restores focus on close", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    const dialog = screen.getByRole("dialog", { name: "Synthetic primary" });
    const editor = screen.getByRole("region", { name: "Synthetic primary" });
    expect(dialog).toContainElement(editor);
    expect(editor.closest(".pv-list")).toBeNull();
    expect(dialog.querySelector(".pv-editor-head")).toBeInTheDocument();
    expect(dialog.querySelector(".pv-editor-body")).toBeInTheDocument();
    expect(dialog.querySelector(".pv-editor-foot")).toBeInTheDocument();
    fireEvent.keyDown(editor, { key: "Escape" });
    await waitFor(() =>
      expect(
        screen.queryByRole("region", { name: "Synthetic primary" }),
      ).not.toBeInTheDocument(),
    );
    expect(
      screen.getByRole("button", { name: "common.edit Synthetic primary" }),
    ).toHaveFocus();
  });
  it("focuses the provider form without moving its scroll containers", async () => {
    const focus = vi.spyOn(HTMLElement.prototype, "focus");
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    const name = screen.getByRole("textbox", { name: "modelProviders.name" });
    await waitFor(() => expect(name).toHaveFocus());
    const call = focus.mock.contexts.findIndex((element) => element === name);
    expect(call).toBeGreaterThanOrEqual(0);
    expect(focus.mock.calls[call]).toEqual([{ preventScroll: true }]);
  });
  it("allows stored-key model discovery and protocol detection after switching protocol before saving", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.discover).mockResolvedValue([
      { id: "claude-sonnet-4-6", ownedBy: null },
    ]);
    vi.mocked(routingUpstreamsApi.probe).mockResolvedValue([
      {
        format: "anthropic",
        text: { status: "verified" },
        stream: { status: "verified" },
      },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(screen.getByRole("radio", { name: "Anthropic" }));
    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );
    await waitFor(() =>
      expect(routingUpstreamsApi.discover).toHaveBeenCalledWith("primary", 4, {
        apiFormat: "anthropic",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await waitFor(() =>
      expect(routingUpstreamsApi.probe).toHaveBeenCalledWith(
        "primary",
        4,
        "large-model",
      ),
    );
    expect(
      await screen.findByText(/providerEditor.verified/),
    ).toBeInTheDocument();
  });
  it("shows only a newly entered key and runs stored-key probes only after an explicit click", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.probe).mockResolvedValue([
      {
        format: "openai_responses",
        text: { status: "verified" },
        stream: { status: "verified" },
      },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    expect(routingUpstreamsApi.probe).not.toHaveBeenCalled();
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await waitFor(() =>
      expect(routingUpstreamsApi.probe).toHaveBeenCalledWith(
        "primary",
        4,
        "large-model",
      ),
    );
    expect(
      await screen.findByText(/providerEditor.verified/),
    ).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.editKey" }),
    );
    const input = screen.getByLabelText("modelProviders.apiKey");
    fireEvent.change(input, { target: { value: "synthetic-replacement-key" } });
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.showKey" }),
    );
    expect(input).toHaveAttribute("type", "text");
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.hideKey" }),
    );
    expect(input).toHaveAttribute("type", "password");
  });
  it("shows the saved primary key and imported key pool without requesting credentials", async () => {
    const transport = {
      endpoints: { openai_responses: primary.source.baseUrl },
      fullUrl: false,
      keys: [
        { id: "backup", name: "Synthetic backup", enabled: true },
        { id: "paused", name: "", enabled: false },
      ],
    };
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      { ...primary, transport },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    const keys = screen.getByRole("group", {
      name: "providerEditor.savedKeys",
    });
    const rows = within(keys).getByRole("table").querySelectorAll("tbody");
    expect(rows).toHaveLength(3);
    expect(
      within(rows[0]).getByText("providerEditor.primaryKey"),
    ).toBeVisible();
    expect(within(rows[1]).getByText("Synthetic backup")).toBeVisible();
    expect(within(rows[1]).getByRole("checkbox")).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(
      within(rows[2]).getByText("providerEditor.additionalKey"),
    ).toBeVisible();
    expect(within(rows[2]).getByRole("checkbox")).toHaveAttribute(
      "aria-checked",
      "false",
    );
    expect(
      screen.queryByLabelText("modelProviders.apiKey"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "providerEditor.showKey" }),
    ).not.toBeInTheDocument();
    expect(routingUpstreamsApi.discover).not.toHaveBeenCalled();
    expect(routingUpstreamsApi.probe).not.toHaveBeenCalled();
    expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({ source: primary.source, transport }),
      ),
    );
  });
  it.each(["", "synthetic\u0001invalid", "x".repeat(16385)])(
    "rejects invalid staged keys with safe feedback",
    async (key) => {
      const saved = {
        ...primary,
        transport: {
          endpoints: {},
          fullUrl: false,
          keys: [{ id: "new-key", name: "", enabled: true, key }],
        },
      };
      vi.mocked(routingUpstreamsApi.list).mockResolvedValue([saved]);
      vi.mocked(routingUpstreamsApi.editor).mockResolvedValue(saved);
      mount();
      fireEvent.click(
        await screen.findByRole("button", {
          name: "common.edit Synthetic primary",
        }),
      );
      await screen.findByRole("button", { name: "common.save" });
      fireEvent.submit(screen.getByRole("dialog").querySelector("form")!);
      await waitFor(() =>
        expect(toast.error).toHaveBeenCalledWith(
          "modelProviders.errors.save",
          expect.objectContaining({
            description: "modelProviders.errors.invalidApiKey",
          }),
        ),
      );
      expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
    },
  );
  it.each(["api", "subscription"] as const)(
    "explains model matches in %s vendor catalogs and display names",
    async (kind) => {
      const vendor = {
        ...primary,
        source:
          kind === "api"
            ? {
                ...primary.source,
                mode: "vendor" as const,
                models: [],
                catalog: [
                  { model: "vision-3", displayName: "Friendly vision" },
                ],
              }
            : {
                kind: "subscription" as const,
                provider: "gemini_cli" as const,
                accountId: "synthetic-account",
                mode: "vendor" as const,
                models: [],
                catalog: [
                  { model: "vision-3", displayName: "Friendly vision" },
                ],
                groupsOnly: false,
              },
      };
      const other = {
        ...primary,
        id: "other",
        name: "Another supplier",
        source: { ...primary.source, models: [{ model: "fast-model" }] },
      };
      vi.mocked(routingUpstreamsApi.list).mockResolvedValue([vendor, other]);
      mount();
      const search = await screen.findByRole("searchbox", {
        name: "modelProviders.find",
      });
      expect(search).toHaveAccessibleDescription("modelProviders.searchScope");
      expect(search.closest(".pv-head")?.firstElementChild).toContainElement(
        search,
      );
      expect(search.previousElementSibling).toHaveAttribute(
        "aria-hidden",
        "true",
      );
      fireEvent.change(search, { target: { value: "3" } });
      expect(
        screen.getByRole("article", { name: primary.name }),
      ).toHaveTextContent("vision-3");
      expect(
        screen.queryByRole("article", { name: other.name }),
      ).not.toBeInTheDocument();
      fireEvent.change(search, { target: { value: "Friendly vision" } });
      expect(
        screen.getByRole("article", { name: primary.name }),
      ).toHaveTextContent("modelProviders.matchedModels");
    },
  );
  it("shows prepared models for automatic providers without saved model rows", async () => {
    const vendor = {
      ...primary,
      source: { ...primary.source, mode: "vendor" as const, models: [] },
    };
    const picked = {
      ...vendor,
      id: "empty-selection",
      name: "Synthetic empty selection",
      source: { ...vendor.source, mode: "picked" as const },
    };
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([vendor, picked]);
    vi.mocked(intentRoutingApi.providers).mockResolvedValueOnce(
      [vendor, picked].map(({ id, name }) => ({
        id,
        name,
        taskEligible: true,
        classifierEligible: false,
        models: [{ id: "cached-vision-v3", name: "Cached vision" }],
      })),
    );
    const translations = structuredClone(
      i18n.getResourceBundle("zh", "translation"),
    );
    i18n.addResourceBundle(
      "zh",
      "translation",
      {
        modelProviders: { modelCount_other: "Models: {{count}}" },
      },
      true,
      true,
    );
    try {
      mount();
      const row = await screen.findByRole("article", { name: vendor.name });
      expect(await within(row).findByText(/Models: 1/)).toBeVisible();
      expect(
        screen.getByRole("article", { name: picked.name }),
      ).toHaveTextContent("Models: 0");
      fireEvent.change(
        screen.getByRole("searchbox", { name: "modelProviders.find" }),
        {
          target: { value: "Cached vision" },
        },
      );
      expect(row).toHaveTextContent("cached-vision-v3");
      expect(screen.queryByRole("article", { name: picked.name })).toBeNull();
      expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
    } finally {
      i18n.removeResourceBundle("zh", "translation");
      i18n.addResourceBundle("zh", "translation", translations);
    }
  });
  it("distinguishes a saved single key from a provider that still needs a key", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      primary,
      {
        ...primary,
        id: "missing",
        name: "Synthetic missing",
        hasApiKey: false,
      },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    expect(
      within(screen.getByRole("group", { name: "providerEditor.savedKeys" }))
        .getByRole("table")
        .querySelectorAll("tbody"),
    ).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "common.edit Synthetic missing" }),
    );
    expect(screen.getByLabelText("modelProviders.apiKey")).toBeRequired();
  });
  it("preserves stored model names, reasoning levels and image overrides in the simplified form", async () => {
    const model = {
      model: "large-model",
      displayName: "Vendor name",
      reasoningLevels: ["low", "high"],
      inputModalities: ["text", "image"],
      contextWindow: 1000000,
      modelPreferences: {
        sameAs: "vendor/canonical-model",
        name: "My model",
        reasoningLevels: ["high"],
        images: false,
      },
    };
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      { ...primary, source: { ...primary.source, models: [model] } },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    expect(
      screen.queryByRole("button", { name: "modelProviders.namesAndLevels" }),
    ).toBeNull();
    expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          source: expect.objectContaining({ models: [model] }),
        }),
      ),
    );
  });
  it("keeps existing empty reasoning overrides and context metadata when saving", async () => {
    const model = {
      model: "large-model",
      displayName: "Vendor name",
      reasoningLevels: ["low", "high"],
      inputModalities: ["text", "image"],
      contextWindow: 1000000,
      modelPreferences: { name: "Custom", reasoningLevels: [], images: false },
    };
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      { ...primary, source: { ...primary.source, models: [model] } },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    expect(
      screen.queryByRole("button", {
        name: "modelProviders.restoreModelDefaults large-model",
      }),
    ).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          source: expect.objectContaining({ models: [model] }),
        }),
      ),
    );
  });
  it("discards cancelled model selection edits without changing the saved models", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(screen.getByRole("button", { name: "large-model" }));
    expect(screen.getByRole("button", { name: "large-model" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    fireEvent.click(
      within(
        screen.getByRole("dialog", { name: "providerFlow.discardTitle" }),
      ).getByRole("button", { name: "providerFlow.discard" }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    expect(screen.getByRole("button", { name: "large-model" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByRole("button", { name: "small-model" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(
      screen.queryByRole("button", { name: "modelProviders.namesAndLevels" }),
    ).toBeNull();
    expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
  });
  it("keeps the draft in its modal while background filtering and folding are locked", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      primary,
      { ...primary, id: "off", name: "Synthetic off", enabled: false },
    ]);
    mount();
    const folding = await screen.findByRole("button", {
      name: "modelProviders.turnedOff",
    });
    fireEvent.click(folding);
    fireEvent.click(
      screen.getByRole("button", { name: "common.edit Synthetic off" }),
    );
    fireEvent.change(screen.getByLabelText("modelProviders.name"), {
      target: { value: "Unsaved name" },
    });
    expect(
      screen.getByRole("searchbox", {
        name: "modelProviders.find",
        hidden: true,
      }),
    ).toBeDisabled();
    expect(folding).toBeDisabled();
    expect(document.querySelectorAll(".pv-drag-handle:disabled")).toHaveLength(
      2,
    );
    expect(screen.getByLabelText("modelProviders.name")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(screen.getByLabelText("modelProviders.name")).toHaveValue(
      "Unsaved name",
    );
  });
  it.each([
    "anthropic",
    "openai_chat",
    "openai_responses",
    "gemini_native",
  ] as const)(
    "immediately saves a %s copy and displays its saved configuration when explicitly edited",
    async (apiFormat) => {
      const original: RoutingUpstream = {
        ...primary,
        notes: "Synthetic notes",
        icon: "openai",
        source: { ...primary.source, apiFormat, authType: "bearer" },
        transport: {
          endpoints: { [apiFormat]: primary.source.baseUrl },
          fullUrl: true,
          primaryName: "Synthetic primary key",
          preferredKey: "backup",
          keys: [
            {
              id: "backup",
              name: "Synthetic backup",
              enabled: false,
              models: ["small-model"],
            },
          ],
        },
      };
      vi.mocked(routingUpstreamsApi.keys).mockResolvedValueOnce([
        { id: "", label: "synt…mary", running: null },
        { id: "backup", label: "synt…ckup", running: null },
      ]);
      let rows: RoutingUpstream[] = [original];
      vi.mocked(routingUpstreamsApi.list).mockImplementation(async () => rows);
      vi.mocked(routingUpstreamsApi.save).mockImplementation(async (value) => {
        const saved = { ...value, id: "saved-copy", revision: 1 };
        rows = [...rows, saved];
        return saved;
      });
      mount();
      const copy = await screen.findByRole("button", {
        name: `providerEditor.duplicate ${primary.name}`,
      });
      expect(copy).not.toHaveAttribute("aria-haspopup", "dialog");
      fireEvent.click(copy);
      await waitFor(() =>
        expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
          {
            ...original,
            id: "",
            revision: 0,
            name: i18n.t("providerEditor.copyName", { name: primary.name }),
          },
          { id: original.id, revision: original.revision },
        ),
      );
      const savedRow = await screen.findByRole("article", {
        name: rows[1].name,
      });
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(
        within(savedRow).getByText("modelProviders.keySaved"),
      ).toBeVisible();
      expect(routingUpstreamsApi.editor).not.toHaveBeenCalled();
      fireEvent.click(
        within(savedRow).getByRole("button", {
          name: `common.edit ${rows[1].name}`,
        }),
      );
      expect(await screen.findByLabelText("modelProviders.name")).toHaveValue(
        rows[1].name,
      );
      expect(screen.getByLabelText("modelProviders.baseUrl")).toHaveValue(
        original.source.kind === "api" ? original.source.baseUrl : "",
      );
      expect(
        screen.getByRole("table", { name: "providerEditor.savedKeys" }),
      ).toBeVisible();
      expect(await screen.findByText("synt…mary")).toBeVisible();
      expect(screen.getByText("synt…ckup")).toBeVisible();
      expect(routingUpstreamsApi.keys).toHaveBeenCalledWith("saved-copy", 1);
      expect(
        screen.queryByLabelText("modelProviders.apiKey"),
      ).not.toBeInTheDocument();
      expect(
        screen.getByRole("button", { name: "large-model" }),
      ).toHaveAttribute("aria-pressed", "true");
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));
      await waitFor(() =>
        expect(routingUpstreamsApi.save).toHaveBeenLastCalledWith(rows[1]),
      );
    },
  );

  it("uses a distinct name for repeated copies, including case-insensitive conflicts", async () => {
    const copyName = i18n.t("providerEditor.copyName", { name: primary.name });
    let rows: RoutingUpstream[] = [
      primary,
      { ...primary, id: "existing-copy", name: copyName.toUpperCase() },
    ];
    vi.mocked(routingUpstreamsApi.list).mockImplementation(async () => rows);
    vi.mocked(routingUpstreamsApi.save).mockImplementation(async (value) => {
      const saved = { ...value, id: `copy-${rows.length}`, revision: 1 };
      rows = [...rows, saved];
      return saved;
    });
    mount();
    const button = await screen.findByRole("button", {
      name: `providerEditor.duplicate ${primary.name}`,
    });
    fireEvent.click(button);
    await screen.findByRole("article", { name: `${copyName} (2)` });
    await waitFor(() => expect(button).toBeEnabled());
    fireEvent.click(button);
    await screen.findByRole("article", { name: `${copyName} (3)` });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("keeps generated copy names within the Unicode character limit", async () => {
    const previous = structuredClone(
      i18n.getResourceBundle("zh", "translation"),
    );
    i18n.addResource(
      "zh",
      "translation",
      "providerEditor.copyName",
      "{{name}} copy",
    );
    try {
      const original = { ...primary, name: "😀".repeat(120) };
      let rows: RoutingUpstream[] = [original];
      vi.mocked(routingUpstreamsApi.list).mockImplementation(async () => rows);
      vi.mocked(routingUpstreamsApi.save).mockImplementation(async (value) => {
        const saved = { ...value, id: "bounded-copy", revision: 1 };
        rows = [...rows, saved];
        return saved;
      });
      mount();
      fireEvent.click(
        await screen.findByRole("button", {
          name: `providerEditor.duplicate ${original.name}`,
        }),
      );
      await waitFor(() =>
        expect(routingUpstreamsApi.save).toHaveBeenCalledTimes(1),
      );
      const value = vi.mocked(routingUpstreamsApi.save).mock.calls[0][0];
      expect(Array.from(value.name)).toHaveLength(120);
      expect(value.name).toBe(`${"😀".repeat(116)} (2)`);
      await screen.findByRole("article", { name: value.name });
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    } finally {
      i18n.removeResourceBundle("zh", "translation");
      i18n.addResourceBundle("zh", "translation", previous);
    }
  });

  it("preserves disabled status and reveals the copied provider in the disabled list", async () => {
    let rows: RoutingUpstream[] = [{ ...primary, enabled: false }];
    vi.mocked(routingUpstreamsApi.list).mockImplementation(async () => rows);
    vi.mocked(routingUpstreamsApi.save).mockImplementation(async (value) => {
      const saved = {
        ...value,
        id: "disabled-copy",
        revision: 1,
        enabled: false,
      };
      rows = [...rows, saved];
      return saved;
    });
    mount();
    fireEvent.click(
      await screen.findByRole("button", { name: "modelProviders.turnedOff" }),
    );
    fireEvent.click(
      screen.getByRole("button", {
        name: `providerEditor.duplicate ${primary.name}`,
      }),
    );
    const row = await screen.findByRole("article", {
      name: i18n.t("providerEditor.copyName", { name: primary.name }),
    });
    expect(within(row).getByRole("switch")).not.toBeChecked();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("blocks repeated clicks during a copy and safely reports failure without opening an editor", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    let reject!: (cause: Error) => void;
    vi.mocked(routingUpstreamsApi.save).mockReturnValue(
      new Promise((_, fail) => {
        reject = fail;
      }),
    );
    mount();
    const button = await screen.findByRole("button", {
      name: `providerEditor.duplicate ${primary.name}`,
    });
    fireEvent.click(button);
    expect(button).toBeDisabled();
    fireEvent.click(button);
    expect(routingUpstreamsApi.save).toHaveBeenCalledTimes(1);
    await act(async () => reject(new Error("synthetic-private-error")));
    await waitFor(() => expect(button).toBeEnabled());
    expect(toast.error).toHaveBeenCalledWith(
      "modelProviders.errors.save",
      expect.objectContaining({ description: undefined }),
    );
    expect(screen.getAllByRole("article")).toHaveLength(1);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
  it("reports a failed save in a toast and preserves the editable draft", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.save).mockRejectedValueOnce(
      new Error("synthetic-private-credential"),
    );
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.change(screen.getByLabelText("modelProviders.name"), {
      target: { value: "Unsaved draft" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        "modelProviders.errors.save",
        expect.any(Object),
      ),
    );
    expect(screen.getByLabelText("modelProviders.name")).toHaveValue(
      "Unsaved draft",
    );
    expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
    expect(within(screen.getByRole("dialog")).queryByRole("alert")).toBeNull();
    expect(JSON.stringify(vi.mocked(toast.error).mock.calls)).not.toContain(
      "synthetic-private-credential",
    );
  });
  it("does not probe a changed endpoint with a stored key and never displays raw failures", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.change(screen.getByLabelText("modelProviders.baseUrl"), {
      target: { value: "https://changed.example/v1" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "modelProviders.errors.testModels",
    );
    expect(routingUpstreamsApi.probe).not.toHaveBeenCalled();
    expect(detectProviderProtocols).not.toHaveBeenCalled();
  });
  it("closes after a successful protocol check without prompting to discard changes", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.probe).mockResolvedValueOnce([
      { format: "openai_chat", text: { status: "verified" }, stream: null },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await screen.findByText(/providerEditor.verified/);
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
  });
  it("dismisses a protocol result without closing or discarding the edited provider", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.probe).mockRejectedValueOnce(
      new Error("synthetic-private-detail"),
    );
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.change(screen.getByLabelText("modelProviders.name"), {
      target: { value: "Draft supplier" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    const result = await screen.findByRole("alert");
    expect(result).toHaveClass("pv-inline-provider-error");
    expect(result).toHaveTextContent("modelProviders.errors.testModels");
    fireEvent.click(
      within(result).getByRole("button", { name: "common.close" }),
    );
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(screen.getByLabelText("modelProviders.name")).toHaveValue(
      "Draft supplier",
    );
  });
  it("probes an available unselected catalog model without requiring another discovery", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      {
        ...primary,
        source: {
          ...primary.source,
          apiFormat: "gemini_native",
          models: [],
          catalog: [
            { model: "synthetic-image", kind: "image" },
            { model: "synthetic-chat" },
          ],
        },
      },
    ]);
    vi.mocked(routingUpstreamsApi.discover).mockRejectedValue(
      new Error("synthetic-discovery-unavailable"),
    );
    vi.mocked(routingUpstreamsApi.probe).mockResolvedValue([]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await waitFor(() =>
      expect(routingUpstreamsApi.probe).toHaveBeenCalledWith(
        "primary",
        4,
        "synthetic-chat",
      ),
    );
    expect(routingUpstreamsApi.discover).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          source: expect.objectContaining({ models: [] }),
        }),
      ),
    );
  });
  it("reports unavailable detection when discovery returns no chat models", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      { ...primary, source: { ...primary.source, models: [], catalog: [] } },
    ]);
    vi.mocked(routingUpstreamsApi.discover).mockResolvedValue([]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "modelProviders.errors.testModels",
    );
    expect(routingUpstreamsApi.probe).not.toHaveBeenCalled();
    expect(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    ).toBeEnabled();
  });
  it.each(["unavailable", "image-only"])(
    "detects Gemini through the OpenAI catalog when Gemini model discovery is %s",
    async (nativeCatalog) => {
      const baseUrl = "https://relay.example/v1";
      const apiKey = "synthetic-probe-key";
      if (nativeCatalog === "unavailable") {
        vi.mocked(fetchModelsForConfig).mockRejectedValueOnce(
          new Error("synthetic-catalog-failure"),
        );
      } else {
        vi.mocked(fetchModelsForConfig).mockResolvedValueOnce([
          { id: "synthetic-image", ownedBy: null, kind: "image" },
        ]);
      }
      vi.mocked(fetchModelsForConfig).mockResolvedValueOnce([
        { id: "synthetic-chat", ownedBy: null },
      ]);
      vi.mocked(detectProviderProtocols).mockResolvedValueOnce([
        {
          format: "gemini_native",
          text: { status: "verified" },
          stream: { status: "verified" },
        },
      ]);
      mount();
      const add = await screen.findByRole("button", {
        name: "modelProviders.add",
      });
      await waitFor(() => expect(add).toBeEnabled());
      fireEvent.click(add);
      fireEvent.click(
        await screen.findByRole("button", { name: "providerFlow.custom" }),
      );
      fireEvent.change(screen.getByLabelText("modelProviders.baseUrl"), {
        target: { value: baseUrl },
      });
      fireEvent.change(screen.getByLabelText("modelProviders.apiKey"), {
        target: { value: apiKey },
      });
      const gemini = screen.getByRole("radio", { name: "Gemini" });
      fireEvent.click(gemini);
      fireEvent.click(
        screen.getByRole("button", { name: "providerEditor.detect" }),
      );

      expect(await screen.findByText("synthetic-chat")).toBeVisible();
      expect(detectProviderProtocols).toHaveBeenCalledWith(
        expect.objectContaining({ baseUrl, apiKey, model: "synthetic-chat" }),
      );
      expect(
        vi
          .mocked(fetchModelsForConfig)
          .mock.calls.map((call) => [call[0], call[5]]),
      ).toEqual([
        [
          baseUrl,
          {
            apiFormat: "gemini_native",
            requestHeaders: { "x-goog-api-key": apiKey },
          },
        ],
        [
          baseUrl,
          {
            apiFormat: "openai_chat",
            requestHeaders: { Authorization: `Bearer ${apiKey}` },
          },
        ],
      ]);
      expect(gemini).toHaveAttribute("aria-checked", "true");
      expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
    },
  );
  it("can choose a probe model from discovery without changing the user's model selection", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      { ...primary, source: { ...primary.source, models: [] } },
    ]);
    vi.mocked(routingUpstreamsApi.discover).mockResolvedValue([
      { id: "probe-only-model", ownedBy: null },
    ]);
    vi.mocked(routingUpstreamsApi.probe).mockResolvedValue([]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await waitFor(() =>
      expect(routingUpstreamsApi.probe).toHaveBeenCalledWith(
        "primary",
        4,
        "probe-only-model",
      ),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          source: expect.objectContaining({ models: [] }),
        }),
      ),
    );
  });
  it("retains discovered reasoning and image capabilities when selecting a model", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      { ...primary, source: { ...primary.source, models: [] } },
    ]);
    vi.mocked(routingUpstreamsApi.discover).mockResolvedValue([
      {
        id: "reasoning-model",
        ownedBy: null,
        reasoningLevels: ["low", "high"],
        reasoning: true,
        inputModalities: ["text", "image"],
      },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerForm.fetchModels" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "reasoning-model" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          source: expect.objectContaining({
            models: [
              expect.objectContaining({
                model: "reasoning-model",
                reasoningLevels: ["low", "high"],
                reasoning: true,
                inputModalities: ["text", "image"],
              }),
            ],
          }),
        }),
      ),
    );
  });
  it("detects with an entered key using only the inline button loading state", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    let finish!: (
      result: Awaited<ReturnType<typeof detectProviderProtocols>>,
    ) => void;
    vi.mocked(detectProviderProtocols).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.editKey" }),
    );
    fireEvent.change(screen.getByLabelText("modelProviders.apiKey"), {
      target: { value: "synthetic-probe-key" },
    });
    const detect = screen.getByRole("button", {
      name: "providerEditor.detect",
    });
    const endpoint = screen.getByLabelText("modelProviders.baseUrl");
    expect(endpoint.parentElement).toHaveClass("pv-url-control");
    expect(endpoint.parentElement).toContainElement(detect);
    expect(detect).toHaveClass("pv-probe-button");
    expect(screen.queryByLabelText("providerEditor.probeModel")).toBeNull();
    fireEvent.click(detect);
    expect(detectProviderProtocols).toHaveBeenCalledWith(
      expect.objectContaining({
        apiKey: (
          screen.getByLabelText("modelProviders.apiKey") as HTMLInputElement
        ).value,
        model: "large-model",
      }),
    );
    expect(detect).toHaveAttribute("aria-busy", "true");
    expect(detect).toBeDisabled();
    expect(endpoint).toBeEnabled();
    expect(screen.getByLabelText("modelProviders.name")).toBeEnabled();
    expect(screen.getByLabelText("modelProviders.apiKey")).toBeEnabled();
    expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "common.cancel" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "large-model" })).toBeEnabled();
    expect(screen.getByRole("radio", { name: "Anthropic" })).toBeEnabled();
    fireEvent.click(detect);
    expect(detectProviderProtocols).toHaveBeenCalledOnce();
    await act(async () => finish([]));
    expect(detect).toHaveAttribute("aria-busy", "false");
    expect(detect).toBeEnabled();
  });

  it("keeps edits and model selection made during protocol detection", async () => {
    let finish!: (
      value: Awaited<ReturnType<typeof routingUpstreamsApi.probe>>,
    ) => void;
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.probe).mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    const detect = screen.getByRole("button", {
      name: "providerEditor.detect",
    });
    fireEvent.click(detect);
    const name = screen.getByLabelText("modelProviders.name");
    expect(name).toBeEnabled();
    fireEvent.change(name, { target: { value: "Edited during detection" } });
    fireEvent.click(screen.getByRole("button", { name: "small-model" }));
    await act(async () =>
      finish([
        { format: "openai_chat", text: { status: "verified" }, stream: null },
      ]),
    );
    expect(name).toHaveValue("Edited during detection");
    expect(screen.getByRole("button", { name: "small-model" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    expect(
      await screen.findByText(/providerEditor.verified/),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          name: "Edited during detection",
          source: expect.objectContaining({
            models: [primary.source.models[0]],
          }),
        }),
      ),
    );
  });

  it.each(["endpoint", "protocol", "credential"])(
    "ignores detection results after changing the %s",
    async (field) => {
      let finish!: (
        value: Awaited<ReturnType<typeof routingUpstreamsApi.probe>>,
      ) => void;
      vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
      vi.mocked(routingUpstreamsApi.probe).mockReturnValueOnce(
        new Promise((resolve) => {
          finish = resolve;
        }),
      );
      mount();
      fireEvent.click(
        await screen.findByRole("button", {
          name: "common.edit Synthetic primary",
        }),
      );
      const detect = screen.getByRole("button", {
        name: "providerEditor.detect",
      });
      fireEvent.click(detect);
      expect(screen.getByLabelText("modelProviders.baseUrl")).toBeEnabled();
      if (field === "endpoint")
        fireEvent.change(screen.getByLabelText("modelProviders.baseUrl"), {
          target: { value: "https://changed.example/v1" },
        });
      else if (field === "protocol")
        fireEvent.click(screen.getByRole("radio", { name: "Anthropic" }));
      else {
        fireEvent.click(
          screen.getByRole("button", { name: "providerEditor.editKey" }),
        );
        fireEvent.change(screen.getByLabelText("modelProviders.apiKey"), {
          target: { value: "synthetic-new-probe-key" },
        });
      }
      await act(async () =>
        finish([
          { format: "openai_chat", text: { status: "verified" }, stream: null },
        ]),
      );
      expect(document.querySelector(".pv-probe-results")).toBeNull();
      expect(detect).toHaveAttribute("aria-busy", "false");
      expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
    },
  );

  it("does not start a stale probe when its model discovery finishes after an endpoint edit", async () => {
    let finish!: (
      value: Awaited<ReturnType<typeof routingUpstreamsApi.discover>>,
    ) => void;
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      { ...primary, source: { ...primary.source, models: [] } },
    ]);
    vi.mocked(routingUpstreamsApi.discover).mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    const endpoint = screen.getByLabelText("modelProviders.baseUrl");
    expect(endpoint).toBeEnabled();
    fireEvent.change(endpoint, {
      target: { value: "https://changed.example/v1" },
    });
    await act(async () => finish([{ id: "stale-probe-model", ownedBy: null }]));
    expect(routingUpstreamsApi.probe).not.toHaveBeenCalled();
    expect(document.querySelector(".pv-probe-results")).toBeNull();
  });

  it("allows closing during detection and ignores an old failure in a reopened editor", async () => {
    let failOld!: (reason: Error) => void;
    let finishNew!: (
      value: Awaited<ReturnType<typeof routingUpstreamsApi.probe>>,
    ) => void;
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.probe)
      .mockReturnValueOnce(
        new Promise((_, reject) => {
          failOld = reject;
        }),
      )
      .mockReturnValueOnce(
        new Promise((resolve) => {
          finishNew = resolve;
        }),
      );
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    const cancel = screen.getByRole("button", { name: "common.cancel" });
    expect(cancel).toBeEnabled();
    fireEvent.click(cancel);
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "common.edit Synthetic primary" }),
    );
    const detect = screen.getByRole("button", {
      name: "providerEditor.detect",
    });
    fireEvent.click(detect);
    await act(async () =>
      failOld(new Error("synthetic-private-probe-failure")),
    );
    expect(detect).toHaveAttribute("aria-busy", "true");
    expect(toast.error).not.toHaveBeenCalled();
    await act(async () => finishNew([]));
    expect(detect).toHaveAttribute("aria-busy", "false");
  });

  it.each(["close", "cancel", "escape"] as const)(
    "closes cleanly via %s without discard confirmation after only running protocol detection",
    async (action) => {
      const user = userEvent.setup();
      const onEditingChange = vi.fn();
      vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
      vi.mocked(routingUpstreamsApi.probe).mockResolvedValue([
        {
          format: "openai_responses",
          text: { status: "verified" },
          stream: { status: "verified" },
        },
        {
          format: "anthropic",
          text: { status: "verified" },
          stream: { status: "verified" },
        },
        {
          format: "gemini_native",
          text: { status: "verified" },
          stream: { status: "verified" },
        },
      ]);
      mount(undefined, onEditingChange);
      fireEvent.click(
        await screen.findByRole("button", {
          name: "common.edit Synthetic primary",
        }),
      );
      fireEvent.click(
        screen.getByRole("button", { name: "providerEditor.detect" }),
      );
      await waitFor(() =>
        expect(screen.getAllByText(/providerEditor\.verified/)).toHaveLength(3),
      );
      expect(onEditingChange).not.toHaveBeenCalledWith(
        expect.objectContaining({ dirty: true }),
      );
      if (action === "close") {
        fireEvent.click(
          within(screen.getByRole("dialog").querySelector("header")!).getByRole(
            "button",
            {
              name: "common.close",
            },
          ),
        );
      } else if (action === "cancel") {
        fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
      } else {
        await user.keyboard("{Escape}");
      }
      expect(
        screen.queryByRole("dialog", { name: "providerFlow.discardTitle" }),
      ).toBeNull();
      await waitFor(() =>
        expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
      );
      expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
    },
  );

  it("closes cleanly without discard confirmation when probing a provider with existing transport endpoints", async () => {
    const withTransport = {
      ...primary,
      transport: {
        endpoints: { openai_responses: primary.source.baseUrl },
        fullUrl: false,
        keys: [],
      },
    };
    const onEditingChange = vi.fn();
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([withTransport]);
    vi.mocked(routingUpstreamsApi.probe).mockResolvedValue([
      {
        format: "openai_responses",
        text: { status: "verified" },
        stream: { status: "verified" },
      },
      {
        format: "anthropic",
        text: { status: "verified" },
        stream: { status: "verified" },
      },
    ]);
    mount(undefined, onEditingChange);
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await waitFor(() =>
      expect(screen.getAllByText(/providerEditor\.verified/)).toHaveLength(2),
    );
    expect(onEditingChange).not.toHaveBeenCalledWith(
      expect.objectContaining({ dirty: true }),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(
      screen.queryByRole("dialog", { name: "providerFlow.discardTitle" }),
    ).toBeNull();
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );

    expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
  });

  it("persists verified protocol endpoints when saving after detection and discards them when closing without saving", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.probe).mockResolvedValue([
      {
        format: "openai_responses",
        text: { status: "verified" },
        stream: { status: "verified" },
      },
      {
        format: "anthropic",
        text: { status: "verified" },
        stream: { status: "verified" },
      },
      {
        format: "gemini_native",
        text: { status: "verified" },
        stream: { status: "verified" },
      },
    ]);
    mount();
    // Session 1: probe then close without saving; probed endpoints must not leak to the next session.
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await waitFor(() =>
      expect(screen.getAllByText(/providerEditor\.verified/)).toHaveLength(3),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );

    // Session 2: edit name without probing; save must not include endpoints from Session 1.
    const renamed = { ...primary, name: "Renamed without probe", revision: 5 };
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([renamed]);
    fireEvent.click(
      screen.getByRole("button", { name: "common.edit Synthetic primary" }),
    );
    fireEvent.change(screen.getByLabelText("modelProviders.name"), {
      target: { value: "Renamed without probe" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledTimes(1),
    );
    expect(
      vi.mocked(routingUpstreamsApi.save).mock.calls[0][0].transport,
    ).toBeUndefined();
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );

    // Session 3: probe and explicitly save; verified endpoints are persisted.
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Renamed without probe",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await waitFor(() =>
      expect(screen.getAllByText(/providerEditor\.verified/)).toHaveLength(3),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledTimes(2),
    );
    expect(vi.mocked(routingUpstreamsApi.save).mock.calls[1][0]).toEqual(
      expect.objectContaining({
        transport: expect.objectContaining({
          endpoints: {
            openai_responses: "https://primary.example/v1",
            anthropic: "https://primary.example",
            gemini_native: "https://primary.example/v1beta",
          },
        }),
      }),
    );
  });

  it("uses detected endpoints when switching protocols and confirms real edits", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.probe).mockResolvedValue([
      {
        format: "openai_responses",
        text: { status: "verified" },
        stream: { status: "verified" },
      },
      {
        format: "anthropic",
        text: { status: "verified" },
        stream: { status: "verified" },
      },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await waitFor(() =>
      expect(screen.getAllByText(/providerEditor\.verified/)).toHaveLength(2),
    );

    // Real edit after detection still asks before discarding, and reverting restores clean close.
    const name = screen.getByLabelText("modelProviders.name");
    fireEvent.change(name, { target: { value: "Temporary edit" } });
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    const confirm = screen.getByRole("dialog", {
      name: "providerFlow.discardTitle",
    });
    fireEvent.click(
      within(confirm).getByRole("button", { name: "common.cancel" }),
    );
    fireEvent.change(name, { target: { value: primary.name } });
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(
      screen.queryByRole("dialog", { name: "providerFlow.discardTitle" }),
    ).toBeNull();
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );

    // Switching protocol after detection applies the derived endpoint and requires discard confirmation.
    fireEvent.click(
      screen.getByRole("button", { name: "common.edit Synthetic primary" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await waitFor(() =>
      expect(screen.getAllByText(/providerEditor\.verified/)).toHaveLength(2),
    );
    fireEvent.click(screen.getByRole("radio", { name: "Anthropic" }));
    expect(screen.getByLabelText("modelProviders.baseUrl")).toHaveValue(
      "https://primary.example",
    );
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    const protocolConfirm = screen.getByRole("dialog", {
      name: "providerFlow.discardTitle",
    });
    fireEvent.click(
      within(protocolConfirm).getByRole("button", { name: "common.cancel" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledTimes(1),
    );
    expect(vi.mocked(routingUpstreamsApi.save).mock.calls[0][0]).toEqual(
      expect.objectContaining({
        source: expect.objectContaining({
          apiFormat: "anthropic",
          baseUrl: "https://primary.example",
        }),
        transport: expect.objectContaining({
          endpoints: {
            openai_responses: "https://primary.example/v1",
            anthropic: "https://primary.example",
          },
        }),
      }),
    );
  });

  it("drops stale probed endpoints when the Base URL is edited after detection", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.probe).mockResolvedValue([
      {
        format: "openai_responses",
        text: { status: "verified" },
        stream: { status: "verified" },
      },
      {
        format: "anthropic",
        text: { status: "verified" },
        stream: { status: "verified" },
      },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "providerEditor.detect" }),
    );
    await waitFor(() =>
      expect(screen.getAllByText(/providerEditor\.verified/)).toHaveLength(2),
    );
    fireEvent.change(screen.getByLabelText("modelProviders.baseUrl"), {
      target: { value: "https://other.example/v1" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledTimes(1),
    );
    expect(
      vi.mocked(routingUpstreamsApi.save).mock.calls[0][0].transport,
    ).toBeUndefined();
  });
  it("recovers a saved preset's regional controls when editing it again", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      {
        ...primary,
        presetId: "moonshot",
        region: "china",
        name: "My Kimi",
        source: {
          ...primary.source,
          apiFormat: "openai_chat",
          baseUrl: "https://api.moonshot.cn/v1",
        },
      },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", { name: "common.edit My Kimi" }),
    );
    expect(
      screen.getByRole("radio", { name: "providerFlow.china" }),
    ).toBeChecked();
    expect(
      screen.queryByLabelText("modelProviders.baseUrl"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("radio", { name: "Anthropic" }),
    ).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          presetId: "moonshot",
          region: "china",
          name: "My Kimi",
          source: expect.objectContaining({
            apiFormat: "openai_chat",
            baseUrl: "https://api.moonshot.cn/v1",
          }),
        }),
      ),
    );
  });
  it("recovers a saved Coding Plan without falling back to its pay-as-you-go endpoint", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      {
        ...primary,
        presetId: "zai",
        region: "coding",
        name: "My plan",
        source: {
          ...primary.source,
          apiFormat: "openai_responses",
          baseUrl: "https://api.z.ai/api/v1",
        },
      },
    ]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", { name: "common.edit My plan" }),
    );
    expect(screen.getByRole("radio", { name: "Coding Plan" })).toBeChecked();
    expect(
      screen.queryByLabelText("modelProviders.baseUrl"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("radio", { name: "Chat Completions" }),
    ).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          region: "coding",
          name: "My plan",
          source: expect.objectContaining({
            apiFormat: "openai_responses",
            baseUrl: "https://api.z.ai/api/v1",
          }),
        }),
      ),
    );
  });
  it("searches provider hosts and models, revealing matching switched-off providers without changing the fold preference", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      primary,
      {
        ...primary,
        id: "secondary",
        name: "Synthetic secondary",
        enabled: false,
        source: {
          ...primary.source,
          baseUrl: "https://secondary.example/v1",
          models: [{ model: "research-model" }],
        },
      },
    ]);
    mount();
    const search = await screen.findByRole("searchbox", {
      name: "modelProviders.find",
    });
    expect(
      screen.getByRole("button", { name: "modelProviders.turnedOff" }),
    ).toHaveAttribute("aria-expanded", "false");
    expect(
      screen.queryByRole("button", { name: "common.edit Synthetic secondary" }),
    ).not.toBeInTheDocument();
    fireEvent.change(search, { target: { value: "research-model" } });
    expect(
      screen.getByRole("button", { name: "common.edit Synthetic secondary" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "common.edit Synthetic primary" }),
    ).not.toBeInTheDocument();
    fireEvent.change(search, { target: { value: "" } });
    expect(
      screen.queryByRole("button", { name: "common.edit Synthetic secondary" }),
    ).not.toBeInTheDocument();
    fireEvent.change(search, { target: { value: "primary.example" } });
    expect(
      screen.getByRole("button", { name: "common.edit Synthetic primary" }),
    ).toBeInTheDocument();
    fireEvent.change(search, { target: { value: "missing-model" } });
    const status = within(screen.getByRole("status"));
    expect(
      status.getByRole("heading", { name: "modelProviders.noMatches" }),
    ).toBeVisible();
    expect(status.getByText("modelProviders.noMatchesHint")).toBeVisible();
    const illustration = screen.getByAltText("");
    expect(illustration).toHaveAttribute(
      "src",
      expect.stringContaining("agent-search-empty"),
    );
    expect(
      illustration.closest(".search-empty-state")?.querySelector("button"),
    ).toBeNull();
    await userEvent.clear(search);
    expect(search).toHaveValue("");
    expect(search).toHaveFocus();
    expect(screen.queryByText("modelProviders.noMatches")).toBeNull();
    expect(
      screen.getByRole("button", { name: "modelProviders.turnedOff" }),
    ).toHaveAttribute("aria-expanded", "false");
    expect(
      screen.getByRole("button", { name: "common.edit Synthetic primary" }),
    ).toBeVisible();
  });
  it("switches a provider off while retaining its revision, models and saved credential", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    mount();
    fireEvent.click(
      await screen.findByRole("switch", {
        name: "modelPicker.enableProvider Synthetic primary",
      }),
    );
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith({
        ...primary,
        enabled: false,
      }),
    );
    expect(
      vi.mocked(routingUpstreamsApi.save).mock.calls[0][0].source,
    ).not.toHaveProperty("apiKey");
  });
  it("applies the existing provider's header switch immediately without saving other draft fields", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    vi.mocked(routingUpstreamsApi.save).mockImplementationOnce(
      async (value) => ({ ...value, revision: 5 }),
    );
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.change(screen.getByLabelText("modelProviders.name"), {
      target: { value: "Unsaved" },
    });
    fireEvent.click(
      screen.getByRole("switch", { name: "providerEditor.enabled" }),
    );
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledExactlyOnceWith({
        ...primary,
        enabled: false,
      }),
    );
    expect(screen.getByLabelText("modelProviders.name")).toHaveValue("Unsaved");
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenLastCalledWith(
        expect.objectContaining({
          name: "Unsaved",
          revision: 5,
          enabled: false,
        }),
      ),
    );
  });
  it("removes a selected model chip without losing the other model's metadata", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    mount();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "common.edit Synthetic primary",
      }),
    );
    fireEvent.click(
      screen.getAllByRole("button", {
        name: "large-model",
      })[0],
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
        expect.objectContaining({
          source: expect.objectContaining({
            models: [primary.source.models[1]],
          }),
        }),
      ),
    );
  });
  it("keeps only Save and Cancel in the editor footer and preserves a dirty draft", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([primary]);
    mount();
    const row = await screen.findByRole("article", { name: primary.name });
    const copy = within(row).getByRole("button", {
      name: `providerEditor.duplicate ${primary.name}`,
    });
    const remove = within(row).getByRole("button", {
      name: `common.delete ${primary.name}`,
    });
    fireEvent.click(
      within(row).getByRole("button", { name: `common.edit ${primary.name}` }),
    );
    const dialog = screen.getByRole("dialog");
    const footer = dialog.querySelector("footer")!;
    expect(
      within(footer)
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual(["common.cancel", "common.save"]);
    expect(
      within(dialog).queryByRole("button", { name: "common.delete" }),
    ).toBeNull();
    expect(
      within(dialog).queryByRole("button", {
        name: "providerEditor.duplicate",
      }),
    ).toBeNull();
    expect(copy).toBeDisabled();
    expect(remove).toBeDisabled();
    fireEvent.change(screen.getByLabelText("modelProviders.name"), {
      target: { value: "Unsaved name" },
    });
    fireEvent.click(
      within(footer).getByRole("button", { name: "common.cancel" }),
    );
    const confirmation = screen.getByRole("dialog", {
      name: "providerFlow.discardTitle",
    });
    fireEvent.click(
      within(confirmation).getByRole("button", { name: "common.cancel" }),
    );
    expect(screen.getByLabelText("modelProviders.name")).toHaveValue(
      "Unsaved name",
    );
    expect(routingUpstreamsApi.remove).not.toHaveBeenCalled();
    expect(routingUpstreamsApi.save).not.toHaveBeenCalled();
  });
  it("shows only the endpoint host in the list", async () => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      {
        ...primary,
        source: {
          ...primary.source,
          baseUrl:
            "https://synthetic-user:synthetic-pass@primary.example/private-path?token=synthetic-token",
        },
      },
    ]);
    mount();
    expect(await screen.findByText(/primary\.example/)).toBeInTheDocument();
    expect(
      screen.queryByRole("button", {
        name: "codexOauth.reauthLogin Synthetic primary",
      }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText(
        /synthetic-user|synthetic-pass|private-path|synthetic-token/,
      ),
    ).not.toBeInTheDocument();
  });
  it("never displays raw backend errors", async () => {
    vi.mocked(routingUpstreamsApi.list).mockRejectedValue(
      new Error("private-config-synthetic"),
    );
    mount();
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        "modelProviders.errors.loadProviders",
        expect.any(Object),
      ),
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "modelProviders.errors.loadProviders",
    );
    expect(
      screen.queryByText(/private-config-synthetic/),
    ).not.toBeInTheDocument();
  });
});

it("shows logged out instead of a cached subscription plan when selected credentials need re-login", async () => {
  vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
    {
      schemaVersion: 1,
      id: "codex",
      revision: 1,
      name: "Expired fixture",
      hasApiKey: false,
      source: { kind: "codex" },
      subscriptionPlans: ["ChatGPT Plus"],
      reauthRequired: true,
    },
  ] as never);
  mount();
  const row = await screen.findByRole("article", { name: "Expired fixture" });
  expect(within(row).getByText("codexProvider.loggedOut")).toBeVisible();
  expect(
    within(row).getByRole("button", {
      name: "codexOauth.reauthLogin Expired fixture",
    }),
  ).toBeVisible();
  expect(row.querySelector(".pv-key")).toHaveClass("missing");
  expect(routingUpstreamsApi.editor).not.toHaveBeenCalled();
  expect(routingUpstreamsApi.probe).not.toHaveBeenCalled();
});

it.each([
  "claude",
  "chatgpt_api",
  "github_copilot",
  "gemini_cli",
  "antigravity",
  "xai_oauth",
] as const)(
  "prioritizes known signed-out status for %s subscriptions",
  async (provider) => {
    vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
      {
        schemaVersion: 1,
        id: "subscription",
        revision: 1,
        name: "Subscription fixture",
        hasApiKey: false,
        source: {
          kind: "subscription",
          provider,
          accountId: "fixture",
          models: [],
          catalog: [],
          mode: "vendor",
          groupsOnly: false,
        },
        subscriptionPlans: ["Synthetic plan"],
        reauthRequired: true,
      },
    ] as never);
    mount();
    const row = await screen.findByRole("article", {
      name: "Subscription fixture",
    });
    expect(within(row).getByText("codexProvider.loggedOut")).toBeVisible();
    expect(
      within(row).getByRole("button", {
        name: "codexOauth.reauthLogin Subscription fixture",
      }),
    ).toBeVisible();
    expect(row.querySelector(".pv-key")).toHaveClass("missing");
  },
);

it("flags selected models missing from the fetched provider catalog and offers one-click removal", async () => {
  vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
    {
      schemaVersion: 1,
      id: "cc-imported",
      revision: 1,
      name: "Imported provider",
      hasApiKey: true,
      enabled: true,
      source: {
        kind: "api",
        baseUrl: "https://relay.example/v1",
        apiFormat: "openai_responses",
        mode: "picked",
        models: [{ model: "gpt-5.6-luna" }, { model: "gpt-5.6-sol" }],
        catalog: [{ model: "gpt-5.6-luna" }, { model: "gpt-5.6-sol" }],
        groupsOnly: false,
      },
    },
  ]);
  vi.mocked(routingUpstreamsApi.discover).mockResolvedValue([
    { id: "gpt-5.6-luna", ownedBy: "openai" },
    { id: "gpt-6-sol", ownedBy: "openai" },
  ]);

  mount();
  fireEvent.click(
    await screen.findByRole("button", {
      name: "common.edit Imported provider",
    }),
  );

  expect(
    screen.queryByRole("button", {
      name: "providerEditor.removeUnlistedModels",
    }),
  ).toBeNull();

  fireEvent.click(
    screen.getByRole("button", { name: "providerForm.fetchModels" }),
  );

  const removeUnlisted = await screen.findByRole("button", {
    name: "providerEditor.removeUnlistedModels",
  });
  const staleChip = screen.getByRole("button", { name: "gpt-5.6-sol" });
  expect(staleChip).toHaveAttribute("data-unlisted", "true");
  expect(staleChip).toHaveAttribute("aria-pressed", "true");
  expect(
    screen.getByRole("button", { name: "gpt-5.6-luna" }),
  ).not.toHaveAttribute("data-unlisted");

  fireEvent.click(removeUnlisted);

  expect(
    screen.queryByRole("button", { name: "gpt-5.6-sol" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", {
      name: "providerEditor.removeUnlistedModels",
    }),
  ).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "common.save" }));
  await waitFor(() =>
    expect(routingUpstreamsApi.save).toHaveBeenCalledWith(
      expect.objectContaining({
        id: "cc-imported",
        source: expect.objectContaining({
          mode: "picked",
          models: [expect.objectContaining({ model: "gpt-5.6-luna" })],
          catalog: [
            expect.objectContaining({ model: "gpt-5.6-luna" }),
            expect.objectContaining({ model: "gpt-6-sol" }),
          ],
        }),
      }),
    ),
  );
});

it("warns immediately on open when a saved provider has selected models outside its vendor catalog", async () => {
  vi.mocked(routingUpstreamsApi.list).mockResolvedValue([
    {
      schemaVersion: 1,
      id: "stale-saved",
      revision: 2,
      name: "Saved relay",
      hasApiKey: true,
      enabled: true,
      source: {
        kind: "api",
        baseUrl: "https://relay.example/v1",
        apiFormat: "openai_responses",
        mode: "picked",
        models: [{ model: "gpt-5.6-luna" }, { model: "gpt-5.6-sol" }],
        catalog: [{ model: "gpt-5.6-luna" }, { model: "gpt-6-sol" }],
        groupsOnly: false,
      },
    },
  ]);

  mount();
  fireEvent.click(
    await screen.findByRole("button", { name: "common.edit Saved relay" }),
  );

  expect(
    await screen.findByRole("button", {
      name: "providerEditor.removeUnlistedModels",
    }),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: "gpt-5.6-sol" })).toHaveAttribute(
    "data-unlisted",
    "true",
  );
});
