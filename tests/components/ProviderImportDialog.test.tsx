import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import i18n from "i18next";
import { toast } from "sonner";
import { ProviderImportDialog } from "@/components/providers/ProviderImportDialog";
import { providerImportApi } from "@/lib/api/providerImport";
import { open as chooseFile } from "@tauri-apps/plugin-dialog";

vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

vi.mock("sonner", () => ({
  toast: { error: vi.fn(), success: vi.fn(), info: vi.fn(), warning: vi.fn() },
}));
vi.mock("@/lib/api/providerImport", () => ({
  providerImportApi: { preview: vi.fn(), import: vi.fn() },
}));
const sources = ["cc-switch", "claude-code", "codex", "opencode", "magpie"].map(
  (id, at) => ({
    id,
    name: ["CC Switch", "Claude Code", "Codex", "OpenCode", "Magpie"][at],
    path: `~/.fixture/${id}`,
    found: true,
    items: at
      ? []
      : [
          {
            reference: "new",
            fingerprint: "digest-new",
            name: "New relay",
            from: "Codex",
            host: "relay.example",
            modelCount: 2,
            status: "new",
            enabled: true,
          },
          {
            reference: "same",
            fingerprint: "digest-same",
            name: "Existing relay",
            host: "old.example",
            modelCount: 1,
            status: "same",
            existing: "Saved relay",
            enabled: true,
          },
          {
            reference: "key",
            fingerprint: "digest-key",
            name: "Another key",
            host: "relay.example",
            modelCount: 2,
            status: "vendor",
            existing: "Vendor",
            enabled: true,
          },
          {
            reference: "oauth",
            fingerprint: "digest-oauth",
            name: "Official account",
            host: "",
            modelCount: 0,
            status: "new",
            skip: "subscription",
            enabled: true,
          },
        ],
  }),
);
beforeEach(() => {
  vi.clearAllMocks();
  i18n.addResource(
    "zh",
    "translation",
    "providerImport.selected",
    "Selected {{count}}",
  );
  vi.mocked(providerImportApi.preview).mockResolvedValue(sources as never);
  vi.mocked(providerImportApi.import).mockResolvedValue({
    added: 2,
    skipped: 0,
  });
});
function mount(onImported = vi.fn()) {
  return render(
    <ProviderImportDialog open onClose={vi.fn()} onImported={onImported} />,
  );
}
it("selects a CC Switch database independently and confirms against the same file", async () => {
  vi.mocked(chooseFile).mockResolvedValue("/synthetic/cc-switch.db");
  mount();
  fireEvent.click(await screen.findByRole("tab", { name: /CC Switch/ }));
  fireEvent.click(
    screen.getByRole("button", { name: "providerImport.chooseFile" }),
  );
  await waitFor(() =>
    expect(providerImportApi.preview).toHaveBeenLastCalledWith(
      undefined,
      "/synthetic/cc-switch.db",
    ),
  );
  expect(screen.getByRole("tab", { name: /CC Switch/ })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  fireEvent.click(screen.getByRole("button", { name: "providerFlow.import" }));
  await waitFor(() =>
    expect(providerImportApi.import).toHaveBeenCalledWith(
      expect.any(Array),
      undefined,
      "/synthetic/cc-switch.db",
    ),
  );
  expect(chooseFile).toHaveBeenCalledWith(
    expect.objectContaining({
      filters: [
        { name: "CC Switch (.db / config.json)", extensions: ["db", "json"] },
      ],
    }),
  );
});
it("keeps Magpie JSON selection separate from the chosen CC Switch database", async () => {
  vi.mocked(chooseFile)
    .mockResolvedValueOnce("/synthetic/cc-switch.db")
    .mockResolvedValueOnce("/synthetic/providers.json");
  mount();
  fireEvent.click(await screen.findByRole("tab", { name: /CC Switch/ }));
  fireEvent.click(
    screen.getByRole("button", { name: "providerImport.chooseFile" }),
  );
  await waitFor(() =>
    expect(providerImportApi.preview).toHaveBeenLastCalledWith(
      undefined,
      "/synthetic/cc-switch.db",
    ),
  );
  fireEvent.click(screen.getByRole("tab", { name: /Magpie/ }));
  fireEvent.click(
    screen.getByRole("button", { name: "providerImport.chooseFile" }),
  );
  await waitFor(() =>
    expect(providerImportApi.preview).toHaveBeenLastCalledWith(
      "/synthetic/providers.json",
      "/synthetic/cc-switch.db",
    ),
  );
  expect(screen.getByRole("tab", { name: /Magpie/ })).toHaveAttribute(
    "aria-selected",
    "true",
  );
});
it("cancels CC Switch file selection without changing the source or reloading", async () => {
  vi.mocked(chooseFile).mockResolvedValue(null);
  mount();
  fireEvent.click(await screen.findByRole("tab", { name: /CC Switch/ }));
  fireEvent.click(
    screen.getByRole("button", { name: "providerImport.chooseFile" }),
  );
  await waitFor(() => expect(chooseFile).toHaveBeenCalledOnce());
  expect(providerImportApi.preview).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("tab", { name: /CC Switch/ })).toHaveAttribute(
    "aria-selected",
    "true",
  );
});
it("warns about missing or unchecked CC Switch models before import", async () => {
  const next = structuredClone(sources);
  Object.assign(next[0].items[0], { missingCatalogModels: 1 });
  vi.mocked(providerImportApi.preview).mockResolvedValue(next as never);
  mount();
  fireEvent.click(await screen.findByRole("tab", { name: /CC Switch/ }));
  expect(screen.getByText("providerImport.catalogMisses")).toBeVisible();
  expect(screen.getByText("providerImport.catalogUnchecked")).toBeVisible();
});
it("places Magpie first and opens it even when another source has selected providers", async () => {
  mount();
  const tablist = await screen.findByRole("tablist");
  const tabs = within(tablist).getAllByRole("tab");
  expect(tabs.map((tab) => tab.id)).toEqual([
    "import-tab-magpie",
    "import-tab-cc-switch",
    "import-tab-claude-code",
    "import-tab-codex",
    "import-tab-opencode",
  ]);
  expect(tabs[0]).toHaveAccessibleName(/Magpie/);
  expect(tabs[0]).toHaveAttribute("aria-selected", "true");
  expect(screen.getByRole("tabpanel")).toHaveAttribute(
    "aria-labelledby",
    "import-tab-magpie",
  );
  const emptyTitle = screen.getByRole("heading", {
    level: 2,
    name: "providerImport.empty",
  });
  const emptyState = emptyTitle.closest(".search-empty-state");
  expect(emptyState).not.toBeNull();
  expect(emptyTitle.closest('[role="status"]')).not.toBeNull();
  expect(emptyState?.querySelector('img[alt=""]')).not.toBeNull();
  expect(screen.getByText("Selected 0")).toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "providerFlow.import" }),
  ).toBeDisabled();
});
it("uses an outlined secondary cancel while keeping the import action disabled", async () => {
  mount();
  await screen.findByRole("tab", { name: /Magpie/ });
  expect(screen.getByRole("button", { name: "common.cancel" })).toHaveAttribute(
    "data-variant",
    "secondary",
  );
  expect(
    screen.getByRole("button", { name: "providerFlow.import" }),
  ).toBeDisabled();
});

it("explains basic Magpie import and lets providers with advanced source settings import", async () => {
  const next = structuredClone(sources);
  next[4].items = [{ ...next[0].items[0], name: "Magpie relay" }] as never;
  vi.mocked(providerImportApi.preview).mockResolvedValue(next as never);
  mount();
  expect(await screen.findByText("providerImport.magpieScope")).toBeVisible();
  expect(screen.getByRole("checkbox", { name: "Magpie relay" })).toBeChecked();
  fireEvent.click(screen.getByRole("button", { name: "providerFlow.import" }));
  await waitFor(() =>
    expect(providerImportApi.import).toHaveBeenCalledExactlyOnceWith([
      {
        source: "magpie",
        reference: "new",
        fingerprint: "digest-new",
        mode: "add",
      },
    ]),
  );
  await waitFor(() => expect(toast.success).toHaveBeenCalledTimes(1));
  fireEvent.click(screen.getByRole("tab", { name: /CC Switch/ }));
  expect(
    screen.queryByText("providerImport.magpieScope"),
  ).not.toBeInTheDocument();
});
it("uses the same source order in onboarding while selecting an importable source", async () => {
  render(
    <ProviderImportDialog
      open
      embedded
      onClose={vi.fn()}
      onImported={vi.fn()}
    />,
  );
  const tablist = await screen.findByRole("tablist");
  expect(
    within(tablist)
      .getAllByRole("tab")
      .map((tab) => tab.id),
  ).toEqual([
    "import-tab-magpie",
    "import-tab-cc-switch",
    "import-tab-claude-code",
    "import-tab-codex",
    "import-tab-opencode",
  ]);
  expect(
    within(tablist).getByRole("tab", { name: /CC Switch/ }),
  ).toHaveAttribute("aria-selected", "true");
  expect(screen.getByRole("checkbox", { name: "New relay" })).toBeChecked();
});
it("moves between source tabs in their displayed order with the keyboard", async () => {
  mount();
  const tablist = await screen.findByRole("tablist");
  const magpie = within(tablist).getByRole("tab", { name: /Magpie/ });
  const ccSwitch = within(tablist).getByRole("tab", { name: /CC Switch/ });
  const openCode = within(tablist).getByRole("tab", { name: /OpenCode/ });
  fireEvent.keyDown(magpie, { key: "ArrowRight" });
  expect(ccSwitch).toHaveAttribute("aria-selected", "true");
  expect(ccSwitch).toHaveFocus();
  expect(screen.getByText("Selected 2")).toBeInTheDocument();
  fireEvent.keyDown(ccSwitch, { key: "Home" });
  expect(magpie).toHaveFocus();
  expect(screen.getByText("Selected 0")).toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "providerFlow.import" }),
  ).toBeDisabled();
  fireEvent.keyDown(magpie, { key: "ArrowLeft" });
  expect(openCode).toHaveAttribute("aria-selected", "true");
  expect(openCode).toHaveFocus();
});
it("shows five sources, discovery counts and disabled duplicate/subscription rows", async () => {
  mount();
  const tabs = await screen.findByRole("tablist");
  expect(within(tabs).getAllByRole("tab")).toHaveLength(5);
  expect(within(tabs).getByRole("tab", { name: /Magpie/ })).toBeInTheDocument();
  fireEvent.click(within(tabs).getByRole("tab", { name: /CC Switch/ }));
  expect(screen.getByRole("checkbox", { name: "New relay" })).toBeChecked();
  expect(
    screen.getByRole("checkbox", { name: "Existing relay" }),
  ).toBeDisabled();
  expect(
    screen.getByRole("checkbox", { name: "Official account" }),
  ).toBeDisabled();
  expect(screen.getByText("providerImport.readOnly")).toBeInTheDocument();
  fireEvent.click(within(tabs).getByRole("tab", { name: /Magpie/ }));
  const emptyTitle = screen.getByRole("heading", {
    level: 2,
    name: "providerImport.empty",
  });
  const emptyState = emptyTitle.closest(".search-empty-state");
  expect(emptyState).not.toBeNull();
  expect(emptyTitle.closest('[role="status"]')).not.toBeNull();
  expect(emptyState?.querySelector('img[alt=""]')).not.toBeNull();
  fireEvent.click(within(tabs).getByRole("tab", { name: /CC Switch/ }));
  expect(screen.getByRole("checkbox", { name: "New relay" })).toBeChecked();
});
it("selects only importable rows and sends references with fresh-source fingerprints, never keys", async () => {
  const done = vi.fn();
  mount(done);
  const tabs = await screen.findByRole("tablist");
  fireEvent.click(within(tabs).getByRole("tab", { name: /CC Switch/ }));
  const all = await screen.findByRole("checkbox", {
    name: "providerEditor.selectAll",
  });
  fireEvent.click(all);
  expect(
    screen.getByRole("button", { name: "providerFlow.import" }),
  ).toBeDisabled();
  fireEvent.click(screen.getByRole("checkbox", { name: "Another key" }));
  fireEvent.click(screen.getByRole("radio", { name: "providerImport.asNew" }));
  fireEvent.click(screen.getByRole("button", { name: "providerFlow.import" }));
  await waitFor(() =>
    expect(providerImportApi.import).toHaveBeenCalledExactlyOnceWith([
      {
        source: "cc-switch",
        reference: "key",
        fingerprint: "digest-key",
        mode: "add",
      },
    ]),
  );
  expect(done).toHaveBeenCalled();
});
it("keeps the modal open and reports only a safe toast message on source changes", async () => {
  vi.mocked(providerImportApi.import).mockRejectedValue(
    "providerImport.conflict synthetic-private",
  );
  const done = vi.fn();
  mount(done);
  const tabs = await screen.findByRole("tablist");
  fireEvent.click(within(tabs).getByRole("tab", { name: /CC Switch/ }));
  fireEvent.click(screen.getByRole("button", { name: "providerFlow.import" }));
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith(
      "providerImport.failed",
      expect.objectContaining({
        id: "provider-error-importProviders",
        description: undefined,
      }),
    ),
  );
  expect(JSON.stringify(vi.mocked(toast.error).mock.calls)).not.toContain(
    "synthetic-private",
  );
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  expect(done).not.toHaveBeenCalled();
  expect(screen.getByRole("dialog")).toBeVisible();
  expect(screen.getByRole("checkbox", { name: "New relay" })).toBeChecked();
  expect(
    screen.getByRole("button", { name: "providerFlow.import" }),
  ).toBeEnabled();
  expect(toast.success).not.toHaveBeenCalled();
});

it("reports an all-skipped import and keeps the chooser open", async () => {
  vi.mocked(providerImportApi.import).mockResolvedValue({
    added: 0,
    skipped: 2,
  });
  const done = vi.fn();
  mount(done);
  fireEvent.click(await screen.findByRole("tab", { name: /CC Switch/ }));
  fireEvent.click(screen.getByRole("button", { name: "providerFlow.import" }));
  await waitFor(() =>
    expect(toast.info).toHaveBeenCalledWith(
      "providerImport.noChanges",
      expect.objectContaining({ description: "providerImport.result" }),
    ),
  );
  expect(screen.getByRole("dialog")).toBeVisible();
  expect(done).not.toHaveBeenCalled();
  expect(toast.success).not.toHaveBeenCalled();
});

it("shows specific toast descriptions for recognized import error codes", async () => {
  const done = vi.fn();
  mount(done);
  const tabs = await screen.findByRole("tablist");
  fireEvent.click(within(tabs).getByRole("tab", { name: /CC Switch/ }));

  vi.mocked(providerImportApi.import).mockRejectedValueOnce(
    "routingUpstreams.nameExists",
  );
  fireEvent.click(screen.getByRole("button", { name: "providerFlow.import" }));
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith(
      "providerImport.failed",
      expect.objectContaining({
        id: "provider-error-importProviders",
        description: "providerImport.nameExists",
      }),
    ),
  );

  vi.mocked(providerImportApi.import).mockRejectedValueOnce(
    "providerImport.conflict",
  );
  fireEvent.click(screen.getByRole("button", { name: "providerFlow.import" }));
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith(
      "providerImport.failed",
      expect.objectContaining({
        id: "provider-error-importProviders",
        description: "providerImport.conflict",
      }),
    ),
  );
  expect(done).not.toHaveBeenCalled();
});

it("offers a saved imported Codex subscription in the same picker and submits only its reference", async () => {
  const next = structuredClone(sources);
  next[4].items = [
    {
      reference: "login/0/saved",
      fingerprint: "opaque-account",
      name: "Codex saved account",
      from: "Codex · ChatGPT Plus",
      host: "",
      modelCount: 8,
      status: "new",
      enabled: true,
      subscription: true,
    },
  ] as never;
  vi.mocked(providerImportApi.preview).mockResolvedValue(next as never);
  mount();
  const tabs = await screen.findByRole("tablist");
  fireEvent.click(within(tabs).getByRole("tab", { name: /Magpie/ }));
  expect(
    screen.getByRole("checkbox", { name: "Codex saved account" }),
  ).toBeChecked();
  expect(screen.getByText("providerImport.subscriptionWarning")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "providerFlow.import" }));
  await waitFor(() =>
    expect(providerImportApi.import).toHaveBeenCalledExactlyOnceWith([
      {
        source: "magpie",
        reference: "login/0/saved",
        fingerprint: "opaque-account",
        mode: "add",
      },
    ]),
  );
});

it("selects a visible Antigravity subscription alongside API providers and keeps already-added rows disabled", async () => {
  const next = structuredClone(sources);
  next[4].items = [
    {
      ...next[0].items[0],
      reference: "api",
      name: "API fixture",
      modelCount: 21,
    },
    { ...next[0].items[1], name: "Saved API fixture" },
    {
      ...next[0].items[1],
      reference: "codex",
      name: "Codex",
      subscription: true,
    },
    {
      ...next[0].items[0],
      reference: "login/0/google",
      name: "Antigravity",
      modelCount: 12,
      host: "",
      subscription: true,
    },
  ] as never;
  vi.mocked(providerImportApi.preview).mockResolvedValue(next as never);
  mount();
  expect(
    await screen.findByRole("checkbox", { name: "Antigravity" }),
  ).toBeChecked();
  expect(screen.getByRole("checkbox", { name: "Codex" })).toBeDisabled();
  expect(screen.getByText("Selected 2")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("checkbox", { name: "API fixture" }));
  fireEvent.click(screen.getByRole("button", { name: "providerFlow.import" }));
  await waitFor(() =>
    expect(providerImportApi.import).toHaveBeenCalledExactlyOnceWith([
      {
        source: "magpie",
        reference: "login/0/google",
        fingerprint: "digest-new",
        mode: "add",
      },
    ]),
  );
});

it("counts and imports only the active source while preserving choices across tabs", async () => {
  const next = structuredClone(sources);
  next[2].items = [
    {
      ...next[0].items[0],
      name: "Codex relay",
      fingerprint: "digest-codex",
    },
  ];
  vi.mocked(providerImportApi.preview).mockResolvedValue(next as never);
  mount();
  const tabs = await screen.findByRole("tablist");
  const ccSwitch = within(tabs).getByRole("tab", { name: /CC Switch/ });
  const codex = within(tabs).getByRole("tab", { name: /Codex/ });
  const submit = screen.getByRole("button", { name: "providerFlow.import" });

  fireEvent.click(ccSwitch);
  expect(screen.getByText("Selected 2")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("checkbox", { name: "New relay" }));
  fireEvent.click(screen.getByRole("radio", { name: "providerImport.asNew" }));
  expect(screen.getByText("Selected 1")).toBeInTheDocument();

  fireEvent.click(codex);
  expect(screen.getByText("Selected 1")).toBeInTheDocument();
  fireEvent.click(
    screen.getByRole("checkbox", { name: "providerEditor.selectAll" }),
  );
  expect(screen.getByText("Selected 0")).toBeInTheDocument();
  expect(submit).toBeDisabled();
  fireEvent.click(submit);
  expect(providerImportApi.import).not.toHaveBeenCalled();

  fireEvent.click(ccSwitch);
  expect(screen.getByRole("checkbox", { name: "New relay" })).not.toBeChecked();
  expect(screen.getByRole("checkbox", { name: "Another key" })).toBeChecked();
  expect(
    screen.getByRole("radio", { name: "providerImport.asNew" }),
  ).toHaveAttribute("aria-checked", "true");
  expect(screen.getByText("Selected 1")).toBeInTheDocument();

  fireEvent.click(codex);
  expect(
    screen.getByRole("checkbox", { name: "Codex relay" }),
  ).not.toBeChecked();
  fireEvent.click(screen.getByRole("checkbox", { name: "Codex relay" }));
  fireEvent.click(submit);
  await waitFor(() =>
    expect(providerImportApi.import).toHaveBeenCalledExactlyOnceWith([
      {
        source: "codex",
        reference: "new",
        fingerprint: "digest-codex",
        mode: "add",
      },
    ]),
  );
});

it("renders unified empty state for missing and unreadable sources", async () => {
  const next = structuredClone(sources);
  next[4].found = false;
  (next[1] as { error?: string }).error = "bad";
  vi.mocked(providerImportApi.preview).mockResolvedValue(next as never);
  mount();

  const missingHeading = await screen.findByRole("heading", {
    level: 2,
    name: "providerImport.missing",
  });
  expect(missingHeading.closest(".search-empty-state")).not.toBeNull();

  const tabs = screen.getByRole("tablist");
  fireEvent.click(within(tabs).getByRole("tab", { name: /Claude Code/ }));
  const failedHeading = screen.getByRole("heading", {
    level: 2,
    name: "providerImport.sourceFailed",
  });
  expect(failedHeading.closest(".search-empty-state")).not.toBeNull();
});

it("warns when CC Switch import auto-filters models absent from the vendor catalog", async () => {
  i18n.addResource(
    "zh",
    "translation",
    "providerImport.resultFiltered",
    "Imported {{added}}, skipped {{skipped}}, filtered {{count}}: {{models}}",
  );
  vi.mocked(providerImportApi.import).mockResolvedValue({
    added: 1,
    skipped: 0,
    filteredModels: [
      { provider: "Imported provider", models: ["gpt-5.6-sol"] },
    ],
  });
  const done = vi.fn();
  const close = vi.fn();
  render(<ProviderImportDialog open onClose={close} onImported={done} />);
  const tabs = await screen.findByRole("tablist");
  fireEvent.click(within(tabs).getByRole("tab", { name: /CC Switch/ }));
  fireEvent.click(screen.getByRole("button", { name: "providerFlow.import" }));

  await waitFor(() =>
    expect(toast.warning).toHaveBeenCalledWith(
      "providerImport.successWithFiltered",
      expect.objectContaining({
        id: "provider-error-importProviders",
        description: "Imported 1, skipped 0, filtered 1: gpt-5.6-sol",
        closeButton: true,
      }),
    ),
  );
  expect(toast.success).not.toHaveBeenCalled();
  expect(done).toHaveBeenCalled();
  expect(close).toHaveBeenCalled();
});

it("counts discovered providers separately from selectable and already-added entries", async () => {
  mount();
  const tab = await screen.findByRole("tab", { name: /CC Switch/ });
  expect(within(tab).getByText("4")).toBeVisible();
  fireEvent.click(tab);
  expect(screen.getByText("providerImport.sourceSummary")).toBeVisible();
  expect(screen.getByText("providerImport.ccSwitchScope")).toBeVisible();
  expect(
    screen.getByRole("checkbox", { name: "Existing relay" }),
  ).toBeDisabled();
});
it("explains detected gateway configurations without allowing them to be imported", async () => {
  const next = structuredClone(sources);
  Object.assign(next[2], { detectedCount: 2, excludedGatewayCount: 2 });
  vi.mocked(providerImportApi.preview).mockResolvedValue(next as never);
  mount();
  const tab = await screen.findByRole("tab", { name: /Codex/ });
  expect(within(tab).getByText("2")).toBeVisible();
  fireEvent.click(tab);
  expect(screen.getByText("providerImport.gatewayExcluded")).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: "providerImport.empty" }),
  ).toBeNull();
  expect(
    screen.getByRole("button", { name: "providerFlow.import" }),
  ).toBeDisabled();
});

it.each(["magpie", "cc-switch", "claude-code", "codex", "opencode"])(
  "refreshes %s imports to disable saved configurations and permits reimport after removal",
  async (id) => {
    let imported = false;
    const source = {
      id,
      name: id,
      path: "~/synthetic/providers.json",
      found: true,
      items: [
        {
          reference: "fixture",
          fingerprint: "synthetic-digest",
          name: "Synthetic relay",
          host: "fixture.example",
          modelCount: 1,
          enabled: true,
          status: "new" as const,
        },
      ],
    };
    vi.mocked(providerImportApi.preview).mockImplementation(async () => [
      {
        ...source,
        items: source.items.map((item) => ({
          ...item,
          status: imported ? ("same" as const) : ("new" as const),
        })),
      },
    ]);
    vi.mocked(providerImportApi.import).mockImplementation(async () => {
      imported = true;
      return { added: 1, skipped: 0 };
    });
    const props = { embedded: true, onClose: vi.fn(), onImported: vi.fn() };
    const view = render(<ProviderImportDialog {...props} open />);
    const box = await screen.findByRole("checkbox", {
      name: "Synthetic relay",
    });
    expect(box).toBeEnabled();
    fireEvent.click(
      screen.getByRole("button", { name: "providerFlow.import" }),
    );
    await waitFor(() =>
      expect(
        screen.getByRole("checkbox", { name: "Synthetic relay" }),
      ).toBeDisabled(),
    );
    expect(
      screen.getByRole("button", { name: "providerFlow.import" }),
    ).toBeDisabled();
    expect(providerImportApi.import).toHaveBeenCalledTimes(1);
    imported = false;
    view.rerender(<ProviderImportDialog {...props} open={false} />);
    view.rerender(<ProviderImportDialog {...props} open />);
    expect(
      await screen.findByRole("checkbox", { name: "Synthetic relay" }),
    ).toBeEnabled();
    fireEvent.click(
      screen.getByRole("button", { name: "providerFlow.import" }),
    );
    await waitFor(() =>
      expect(providerImportApi.import).toHaveBeenCalledTimes(2),
    );
  },
);

it("distinguishes incomplete Magpie API providers from a file with no providers", async () => {
  let incomplete = true;
  vi.mocked(providerImportApi.preview).mockImplementation(async () => [
    {
      id: "magpie",
      name: "Magpie",
      path: "~/synthetic/providers.json",
      found: true,
      detectedCount: incomplete ? 1 : 0,
      items: incomplete
        ? [
            {
              reference: "incomplete",
              fingerprint: "fixture",
              name: "Incomplete relay",
              host: "",
              modelCount: 1,
              enabled: true,
              status: "new",
              skip: "missingUrl",
            },
          ]
        : [],
    },
  ]);
  const props = { onClose: vi.fn(), onImported: vi.fn() };
  const view = render(<ProviderImportDialog {...props} open />);
  expect(
    await screen.findByRole("checkbox", { name: "Incomplete relay" }),
  ).toBeDisabled();
  expect(screen.getByText("providerImport.reasons.missingUrl")).toBeVisible();
  expect(screen.queryByText("providerImport.empty")).toBeNull();
  expect(
    screen.getByRole("button", { name: "providerFlow.import" }),
  ).toBeDisabled();
  expect(providerImportApi.import).not.toHaveBeenCalled();
  incomplete = false;
  view.rerender(<ProviderImportDialog {...props} open={false} />);
  view.rerender(<ProviderImportDialog {...props} open />);
  expect(await screen.findByText("providerImport.empty")).toBeVisible();
  expect(screen.queryByText("providerImport.reasons.missingUrl")).toBeNull();
});
