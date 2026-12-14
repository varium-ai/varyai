// @vitest-environment jsdom
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import postcss from "postcss";
import zh from "@/i18n/locales/zh.json";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import tailwindcss from "tailwindcss";
import { toast } from "sonner";
import { resolveUsageRange } from "@/lib/usageRange";
import { SecurityCenterPage } from "@/components/security/SecurityCenterPage";
import { APP_IDS } from "@/config/appConfig";
import type { SecurityEvent } from "@/types/securityEvents";
import type { ToolRiskRuleSeed } from "@/types/toolRisk";
import type { RuleMatchResult, SecurityRuleItem } from "@/types/security";

const extraRules = vi.hoisted(() => ({ items: [] as SecurityRuleItem[] }));
vi.mock("@/components/sessions/useInstalledHistoryAgents", () => ({
  useInstalledHistoryAgents: () => ({ data: [], isError: false }),
}));
const updateBuiltinAction = vi.hoisted(() => vi.fn());
const testRuleMatch = vi.hoisted(() => vi.fn());

const toolRiskFlow = vi.hoisted(() => ({
  useRealPanel: false,
  events: [] as SecurityEvent[],
  seeds: [] as Array<ToolRiskRuleSeed | null | undefined>,
  saveRule: vi.fn().mockResolvedValue("custom-from-event"),
}));

const auditRows = vi.hoisted(() => ({
  items: [] as Array<Record<string, unknown>>,
  filters: [] as Array<Record<string, unknown>>,
  queries: [] as Array<{
    filter: Record<string, unknown>;
    page: number;
    pageSize: number;
  }>,
  total: undefined as number | undefined,
  toolCallsTotal: 2,
  isLoading: false,
  isError: false,
  redactedLoading: false,
  refetchByAction: {
    block: vi.fn(),
    redact: vi.fn(),
    audit: vi.fn(),
    toolCount: vi.fn(),
  } as Record<string, ReturnType<typeof vi.fn>>,
}));

const updateCustomAction = vi.hoisted(() => vi.fn());
const saveRule = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
const deleteRule = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { language: "en" },
  }),
}));

vi.mock("@/components/security/SecurityAuditToggle", () => ({
  SecurityAuditToggle: () => null,
}));

vi.mock("@/hooks/useSecurityAudit", () => ({
  useSecurityRules: () => ({
    rules: [
      {
        id: "rule-1",
        name: "Internal token",
        category: "custom",
        ruleType: "regex",
        pattern: "INTERNAL_[0-9]+",
        riskLevel: "HIGH",
        action: "redact",
        enabled: true,
        isBuiltin: false,
        description: "Internal token rule",
      },
      {
        id: "builtin-token",
        name: "Built-in token",
        category: "api_token",
        riskLevel: "HIGH",
        action: "block",
        enabled: true,
        isBuiltin: true,
      },
      ...extraRules.items,
    ],
    isLoading: false,
    toggleRule: vi.fn(),
    saveRule,
    deleteRule,
    updateBuiltinAction,
    updateCustomAction,
    isSaving: false,
  }),
  useSecurityAuditLogs: (
    filter: { action?: string },
    page: number,
    pageSize: number,
  ) => {
    auditRows.queries.push({ filter, page, pageSize });
    auditRows.filters.push(filter);
    const totalByAction: Record<string, number> = {
      block: 4,
      redact: 3,
      audit: 2,
      allow: 1,
    };
    const total = filter.action
      ? (totalByAction[filter.action] ?? 0)
      : (auditRows.total ?? 1);
    return {
      logsResult: {
        items: auditRows.items,
        total,
        page: 1,
        pageSize: 20,
      },
      isError: auditRows.isError,
      isLoading:
        auditRows.isLoading ||
        (filter.action === "redact" && auditRows.redactedLoading),
      refetch: auditRows.refetchByAction[filter.action ?? ""] ?? vi.fn(),
      clearLogs: vi.fn(),
      isClearing: false,
    };
  },
}));

vi.mock("@/hooks/useSecurityEvents", () => ({
  useSecurityEvents: (
    filter: Record<string, unknown>,
    page: number,
    pageSize: number,
  ) => {
    auditRows.queries.push({ filter, page, pageSize });
    auditRows.filters.push(filter);
    if (filter.view === "tool_calls" && pageSize === 1) {
      return {
        eventsResult: {
          items: [],
          total: auditRows.toolCallsTotal,
          page,
          pageSize,
        },
        isLoading: auditRows.isLoading,
        isError: auditRows.isError,
        refetch: auditRows.refetchByAction.toolCount,
        clearEvents: vi.fn(),
        isClearing: false,
      };
    }
    return {
      eventsResult: {
        items: [
          ...toolRiskFlow.events,
          ...auditRows.items.map((record) => ({
            key: `dlp:${record.id}`,
            eventType: "dlp",
            timestamp: record.timestamp,
            lastSeenAt: record.lastSeenAt ?? record.timestamp,
            triggerCount: record.triggerCount ?? 1,
            appType: record.appType,
            sessionId: record.sessionId ?? null,
            riskLevel: record.riskLevel,
            result:
              record.actionTaken === "block"
                ? "blocked"
                : record.actionTaken === "redact"
                  ? "redacted"
                  : "warning",
            record,
          })),
        ],
        total: auditRows.total ?? 1,
        page,
        pageSize,
      },
      isLoading: auditRows.isLoading,
      isError: auditRows.isError,
      refetch: auditRows.refetchByAction.audit,
      clearEvents: vi.fn(),
      isClearing: false,
    };
  },
  useSecurityEventsSummary: (filter: Record<string, unknown>) => {
    auditRows.queries.push({ filter, page: 1, pageSize: 0 });
    return {
      data: {
        total: auditRows.total ?? 10,
        dlpCount: 8,
        toolRiskCount: 2,
        redacted: 3,
        warnings: 2,
        protectiveBlocked: 4,
        other: 1,
      },
      isLoading: auditRows.redactedLoading,
      isError: auditRows.isError,
      refetch: auditRows.refetchByAction.redact,
    };
  },
  useSecurityEventsLiveRefresh: () => ({
    hasUpdates: false,
    resetUpdates: vi.fn(),
  }),
}));
vi.mock("@/components/security/ToolRiskRulesPanel", async (importOriginal) => {
  const { ToolRiskRulesPanel: RealToolRiskRulesPanel } =
    await importOriginal<
      typeof import("@/components/security/ToolRiskRulesPanel")
    >();
  return {
    ToolRiskRulesPanel: (props: {
      pendingRuleSeed?: ToolRiskRuleSeed | null;
      onRuleSeedConsumed?: () => void;
    }) => {
      if (toolRiskFlow.useRealPanel) {
        toolRiskFlow.seeds.push(props.pendingRuleSeed);
        return <RealToolRiskRulesPanel {...props} />;
      }
      return (
        <div>
          {props.pendingRuleSeed ? (
            <button onClick={props.onRuleSeedConsumed}>consume-seed</button>
          ) : null}
        </div>
      );
    },
  };
});

vi.mock("@/hooks/useToolRisk", () => ({
  useToolRiskSettings: () => ({
    settings: { enabled: true, policyVersion: 1 },
    isLoading: false,
    updateSettings: vi.fn(),
    isUpdating: false,
  }),
  useToolRiskRules: () => ({
    rules: [],
    isLoading: false,
    toggleRule: vi.fn(),
    resetBuiltinRule: vi.fn(),
    saveRule: toolRiskFlow.saveRule,
    deleteRule: vi.fn(),
    isSaving: false,
  }),
  useToolRiskSandbox: () => ({
    test: vi.fn(),
    result: undefined,
    isTesting: false,
    reset: vi.fn(),
  }),
  useToolRiskCommandLists: () => ({
    entries: [],
    isLoading: false,
    isError: false,
    saveEntry: vi.fn(),
    deleteEntry: vi.fn(),
    isSaving: false,
    isDeleting: false,
  }),
}));

vi.mock("@/lib/api", () => ({
  securityApi: {
    testRuleMatch,
  },
}));

describe("SecurityCenterPage", () => {
  it("mounts the unified event panel without removing the existing rule editor", () => {
    render(<SecurityCenterPage />);
    expect(
      screen.getByRole("tabpanel", { name: "security.tabRecords" }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: "security.tabRules" }));
    expect(screen.getByText("security.ruleHeading")).toBeInTheDocument();
  });
  it("shows refresh progress until requests finish without a success toast", async () => {
    let finish!: () => void;
    auditRows.refetchByAction.audit.mockReturnValueOnce(
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
    );
    render(<SecurityCenterPage />);
    const refresh = screen.getByRole("button", {
      name: "security.refreshLogs",
    });
    fireEvent.click(refresh);
    expect(refresh).toBeDisabled();
    expect(refresh.querySelector("svg")).toHaveClass("animate-spin");
    await act(async () => finish());
    await waitFor(() => expect(refresh).not.toBeDisabled());
    expect(toast.success).not.toHaveBeenCalled();
  });
  it("reports a failed refresh and allows retrying", async () => {
    auditRows.refetchByAction.audit.mockResolvedValueOnce({ isError: true });
    render(<SecurityCenterPage />);
    const refresh = screen.getByRole("button", {
      name: "security.refreshLogs",
    });
    fireEvent.click(refresh);
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("security.refreshFailed"),
    );
    expect(refresh).not.toBeDisabled();
  });
  it.each([
    ["empty", "security.noFilteredRecords"],
    ["loading", "security.loadingLogs"],
    ["error", "securityEvents.queryError"],
  ])(
    "centers the %s state within the visible table panel",
    async (state, key) => {
      auditRows.isLoading = state === "loading";
      auditRows.isError = state === "error";
      render(<SecurityCenterPage />);

      const table = screen.getByRole("table");
      const scroller = table.parentElement!;
      const message = screen.getByText(key);
      // A centered cell in the 1552px table drifts right in narrower windows.
      expect(scroller).not.toContainElement(message);
      expect(scroller.parentElement).toContainElement(message);
      expect(table.querySelector("tbody")).toBeEmptyDOMElement();

      const status = message.closest('[role="status"]')!;
      const sheet = document.createElement("style");
      sheet.textContent = (
        await postcss([
          tailwindcss({
            content: [{ raw: document.body.innerHTML, extension: "html" }],
            corePlugins: { preflight: false },
          }),
        ]).process("@tailwind utilities;", { from: undefined })
      ).css;
      document.head.appendChild(sheet);
      try {
        expect(getComputedStyle(status).display).toBe("flex");
        expect(getComputedStyle(status).alignItems).toBe("center");
        expect(getComputedStyle(status).justifyContent).toBe("center");
        expect(getComputedStyle(status).textAlign).toBe("center");
      } finally {
        sheet.remove();
      }
    },
  );

  it("shows the five event overview columns without panning an empty table", () => {
    render(<SecurityCenterPage />);
    const table = screen.getByRole("table");
    expect(
      within(table)
        .getAllByRole("columnheader")
        .map((header) => header.textContent),
    ).toEqual([
      "security.firstSeenAt",
      "security.aiService",
      "security.recordType",
      "security.riskLevel",
      "security.recordResult",
    ]);
  });

  it("shows interception tabs and today's security counts", () => {
    render(<SecurityCenterPage />);

    const indicator = screen.getByTestId("security-tabs-indicator");
    expect(indicator).toHaveStyle({ transform: "translateX(0%)" });
    expect(
      screen.getByRole("tab", { name: /security\.tabRecords/ }),
    ).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("securityStats.warnings")).toBeInTheDocument();
    expect(screen.getByText("4")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("tab", { name: /security\.tabRules/ }));

    expect(
      screen.getByRole("tab", { name: /security\.tabRules/ }),
    ).toHaveAttribute("aria-selected", "true");
    expect(indicator).toHaveStyle({ transform: "translateX(100%)" });
    expect(screen.getByText("security.ruleHeading")).toBeInTheDocument();
    expect(screen.getByText("security.addRule")).toBeInTheDocument();
  });

  it("shows protection, redaction and warning totals in the Statistics order", () => {
    auditRows.total = 0;
    render(<SecurityCenterPage />);
    const labels = ["protectiveBlocked", "redacted", "warnings"];
    const cards = labels.map(
      (label) => screen.getByText(`securityStats.${label}`).parentElement!,
    );
    expect(cards.map((card) => card.querySelector("dd")?.textContent)).toEqual([
      "4",
      "3",
      "2",
    ]);
    expect(Array.from(cards[0].parentElement!.children)).toEqual(cards);
    expect(screen.queryByText("securityStats.blocked")).not.toBeInTheDocument();
    const summary = screen.getByTestId("security-events-summary-dlp");
    for (const card of cards) expect(card).not.toContainElement(summary);
  });

  it("includes redaction totals when refreshing and waiting for statistics", () => {
    auditRows.redactedLoading = true;
    const { rerender } = render(<SecurityCenterPage />);
    expect(
      screen.getByText("securityStats.redacted").parentElement,
    ).toHaveTextContent("…");
    auditRows.redactedLoading = false;
    rerender(<SecurityCenterPage />);
    expect(
      screen.getByText("securityStats.redacted").parentElement,
    ).toHaveTextContent("3");
    fireEvent.click(
      screen.getByRole("button", { name: "security.refreshLogs" }),
    );
    expect(auditRows.refetchByAction.audit).toHaveBeenCalledOnce();
    expect(auditRows.refetchByAction.redact).toHaveBeenCalledOnce();
    expect(auditRows.refetchByAction.toolCount).toHaveBeenCalledOnce();
  });

  it("explains the refresh button on hover", () => {
    render(<SecurityCenterPage />);
    expect(
      screen.getByRole("button", { name: "security.refreshLogs" }),
    ).toHaveAttribute("title", "security.refreshLogs");
  });

  it("shows a true source split instead of a first-page sensitive-type sample", () => {
    auditRows.total = 150;
    auditRows.toolCallsTotal = 142;
    render(<SecurityCenterPage />);
    expect(
      screen.getByTestId("security-events-summary-total"),
    ).toHaveTextContent("150");
    expect(screen.getByTestId("security-events-summary-dlp")).toHaveTextContent(
      "8",
    );
    expect(
      screen.getByTestId("security-events-summary-tool-risk"),
    ).toHaveTextContent("142");
    expect(screen.queryByText("securityStats.sensitiveTypesSample")).toBeNull();
  });

  it.each([
    ["zh", zh],
    ["en", en],
    ["ja", ja],
    ["zh-TW", zhTW],
  ] as const)(
    "uses the same protective block wording in %s results and stats",
    (_, locale) => {
      expect(locale.security.resultBlocked).toBe(
        locale.securityStats.protectiveBlocked,
      );
    },
  );

  it("keeps blocked outcomes searchable through the result filter", () => {
    render(<SecurityCenterPage />);
    fireEvent.click(
      screen.getByRole("combobox", { name: "security.allActions" }),
    );
    fireEvent.click(
      screen.getByRole("option", { name: /security.resultBlocked/ }),
    );
    expect(
      auditRows.queries.filter((query) => query.pageSize === 20).at(-1)?.filter
        .result,
    ).toBe("blocked");
  });

  it("does not render the removed global policy controls", () => {
    render(<SecurityCenterPage />);

    fireEvent.click(screen.getByRole("tab", { name: /security\.tabRules/ }));

    expect(
      screen.queryByText("security.globalDefaultAction"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText("security.blockCriticalTitle"),
    ).not.toBeInTheDocument();
  });

  it("labels the redact rule action explicitly", () => {
    render(<SecurityCenterPage />);

    fireEvent.click(screen.getByRole("tab", { name: /security\.tabRules/ }));

    expect(
      screen.getAllByRole("button", { name: "security.ruleActionRedact" }),
    ).toHaveLength(2);
  });

  it("keeps the toolbar and results in one card, with actions outside the filter grid", () => {
    render(<SecurityCenterPage />);
    const fields = screen.getByRole("combobox", {
      name: "securityEvents.source",
    });
    const grid = fields.closest(".sc-filters");
    const toolbar = fields.closest(".sc-record-controls");
    expect(grid).not.toBeNull();
    expect(toolbar).not.toBeNull();
    expect(toolbar?.parentElement).toContainElement(screen.getByRole("table"));
    for (const name of [
      "security.resetFilters",
      "security.refreshLogs",
      "securityEvents.clearFiltered",
    ]) {
      const button = screen.getByRole("button", { name });
      expect(grid).not.toContainElement(button);
      expect(toolbar).toContainElement(button);
    }
  });

  it("keeps both filter focus borders consistent in the wrapping field grid", () => {
    render(<SecurityCenterPage />);
    fireEvent.click(
      screen.getByRole("combobox", { name: "securityEvents.source" }),
    );
    fireEvent.click(screen.getByRole("option", { name: "securityEvents.dlp" }));
    const session = screen.getByRole("textbox", {
      name: "security.sessionFilter",
    });
    const search = screen.getByPlaceholderText("security.searchPlaceholder");
    for (const input of [session, search]) {
      expect(input).toHaveClass(
        "h-[var(--filter-height)]",
        "rounded-md",
        "focus:border-primary",
        "focus:ring-0",
      );
      expect(input).not.toHaveClass("focus:ring-2", "focus-visible:ring-0");
    }
    const grid = session.closest(".sc-filters");
    expect(grid).toContainElement(search);
    expect(grid?.parentElement).not.toHaveClass("overflow-x-auto");
  });

  it("shows and updates action buttons for custom rules", () => {
    render(<SecurityCenterPage />);

    fireEvent.click(screen.getByRole("tab", { name: /security\.tabRules/ }));

    const customRuleRow = screen.getByTestId("security-rule-rule-1");
    expect(
      within(customRuleRow).queryByRole("button", {
        name: "security.ruleActionBlock",
      }),
    ).not.toBeInTheDocument();
    expect(
      within(customRuleRow)
        .getAllByRole("button")
        .slice(0, 4)
        .map((button) => button.textContent),
    ).toEqual([
      "security.ruleActionRedact",
      "security.ruleActionRedactRestore",
      "security.ruleActionAlert",
      "security.ruleActionAllow",
    ]);
    expect(
      within(customRuleRow).getByRole("button", {
        name: "security.ruleActionAlert",
      }),
    ).toBeInTheDocument();
    expect(
      within(customRuleRow).getByRole("button", {
        name: "security.ruleActionRedact",
      }),
    ).toBeInTheDocument();
    expect(
      within(customRuleRow).getByRole("button", {
        name: "security.ruleActionAllow",
      }),
    ).toBeInTheDocument();

    fireEvent.click(
      within(customRuleRow).getByRole("button", {
        name: "security.ruleActionAlert",
      }),
    );
    expect(updateCustomAction).toHaveBeenCalledWith("rule-1", "audit");
  });

  it("shows hide and send as selected for a legacy blocking rule", () => {
    render(<SecurityCenterPage />);
    fireEvent.click(screen.getByRole("tab", { name: /security\.tabRules/ }));
    const row = screen.getByTestId("security-rule-builtin-token");
    expect(
      within(row).queryByRole("button", { name: "security.ruleActionBlock" }),
    ).not.toBeInTheDocument();
    expect(
      within(row).getByRole("button", { name: "security.ruleActionRedact" }),
    ).toHaveAttribute("aria-pressed", "true");
  });

  it("offers hide and send first and no block option in the rule editor", () => {
    render(<SecurityCenterPage />);
    fireEvent.click(screen.getByRole("tab", { name: /security\.tabRules/ }));
    fireEvent.click(screen.getByRole("button", { name: "security.addRule" }));
    const actionField = screen.getByText(
      "security.dialogAction",
    ).parentElement!;
    fireEvent.click(within(actionField).getByRole("combobox"));
    expect(
      screen.getAllByRole("option").map((option) => option.textContent),
    ).toEqual([
      "security.dialogActionRedact",
      "security.dialogActionRedactRestore",
      "security.dialogActionAudit",
      "security.dialogActionAllow",
    ]);
  });

  it.each([...APP_IDS, "omp"])(
    "defaults a new custom rule to no action and saves it for %s",
    async (activeApp) => {
      saveRule.mockClear();
      render(<SecurityCenterPage activeApp={activeApp} />);
      fireEvent.click(screen.getByRole("tab", { name: "security.tabRules" }));
      fireEvent.click(screen.getByRole("button", { name: "security.addRule" }));
      const dialog = screen.getByRole("dialog");
      const actionField = within(dialog).getByText(
        "security.dialogAction",
      ).parentElement!;
      expect(within(actionField).getByRole("combobox")).toHaveTextContent(
        "security.dialogActionAllow",
      );
      fireEvent.change(
        within(dialog).getByPlaceholderText(
          "security.dialogRuleNamePlaceholder",
        ),
        { target: { value: "Synthetic custom rule" } },
      );
      fireEvent.change(
        within(dialog).getByPlaceholderText(
          "security.dialogKeywordPlaceholder",
        ),
        { target: { value: "SYNTHETIC_RULE_VALUE" } },
      );
      fireEvent.click(
        within(dialog).getByRole("button", { name: "security.saveRule" }),
      );
      expect(saveRule).toHaveBeenCalledWith(
        expect.objectContaining({ id: "", action: "allow", enabled: true }),
      );
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    },
  );

  it("resets a cancelled action choice to no action when adding another rule", () => {
    render(<SecurityCenterPage />);
    fireEvent.click(screen.getByRole("tab", { name: "security.tabRules" }));
    fireEvent.click(screen.getByRole("button", { name: "security.addRule" }));
    const actionField = screen.getByText(
      "security.dialogAction",
    ).parentElement!;
    fireEvent.click(within(actionField).getByRole("combobox"));
    fireEvent.click(
      screen.getByRole("option", { name: "security.dialogActionRedact" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    fireEvent.click(screen.getByRole("button", { name: "security.addRule" }));
    expect(
      within(
        screen.getByText("security.dialogAction").parentElement!,
      ).getByRole("combobox"),
    ).toHaveTextContent("security.dialogActionAllow");
  });

  it("requires confirmation before deleting a custom rule", () => {
    deleteRule.mockClear();
    render(<SecurityCenterPage />);

    fireEvent.click(screen.getByRole("tab", { name: /security\.tabRules/ }));
    fireEvent.click(
      within(screen.getByTestId("security-rule-rule-1")).getByRole("button", {
        name: "common.delete",
      }),
    );

    expect(deleteRule).not.toHaveBeenCalled();
    expect(
      screen.getByText("security.deleteRuleConfirmTitle"),
    ).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "security.deleteRuleConfirm" }),
    );
    expect(deleteRule).toHaveBeenCalledWith("rule-1");
  });

  it("opens existing custom rules in the editor and preserves their id", () => {
    render(<SecurityCenterPage />);

    fireEvent.click(screen.getByRole("tab", { name: /security\.tabRules/ }));
    fireEvent.click(
      within(screen.getByTestId("security-rule-rule-1")).getByRole("button", {
        name: "common.edit",
      }),
    );

    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.getByDisplayValue("Internal token")).toBeInTheDocument();
    expect(screen.getByDisplayValue("INTERNAL_[0-9]+")).toBeInTheDocument();
    expect(screen.getByText("security.dialogEditTitle")).toBeInTheDocument();

    fireEvent.change(screen.getByDisplayValue("Internal token"), {
      target: { value: "Updated token" },
    });
    fireEvent.click(screen.getByRole("button", { name: "security.saveRule" }));

    expect(saveRule).toHaveBeenCalledWith(
      expect.objectContaining({
        id: "rule-1",
        name: "Updated token",
        ruleType: "regex",
        pattern: "INTERNAL_[0-9]+",
        action: "redact",
      }),
    );
  });

  it("keeps the add-rule form inset inside a bounded dialog", () => {
    render(<SecurityCenterPage />);

    fireEvent.click(screen.getByRole("tab", { name: "security.tabRules" }));
    fireEvent.click(screen.getByRole("button", { name: "security.addRule" }));

    expect(screen.getByRole("dialog")).toHaveClass("overflow-hidden", "z-[60]");
    expect(screen.getByTestId("security-rule-form")).toHaveClass(
      "px-6",
      "py-5",
      "overflow-y-auto",
    );
  });
});

afterEach(() => {
  extraRules.items = [];
  updateBuiltinAction.mockClear();
  toolRiskFlow.useRealPanel = false;
  toolRiskFlow.events = [];
  toolRiskFlow.seeds = [];
  toolRiskFlow.saveRule.mockClear();
  auditRows.items = [];
  auditRows.filters = [];
  auditRows.queries = [];
  auditRows.total = undefined;
  auditRows.toolCallsTotal = 2;
  auditRows.isLoading = false;
  auditRows.isError = false;
  auditRows.redactedLoading = false;
  Object.values(auditRows.refetchByAction).forEach((refetch) =>
    refetch.mockClear(),
  );
  vi.restoreAllMocks();
});

it("keeps allow selected for the generic sk rule and permits explicit hiding actions", () => {
  extraRules.items = [
    {
      id: "catalog:generic-sk-key-notice",
      name: "Generic key",
      category: "api_token",
      riskLevel: "MEDIUM",
      action: "allow",
      enabled: true,
      isBuiltin: true,
    },
  ];
  render(<SecurityCenterPage />);
  fireEvent.click(screen.getByRole("tab", { name: /security\.tabRules/ }));
  const row = screen.getByTestId("security-rule-catalog:generic-sk-key-notice");
  expect(
    within(row).getByRole("button", { name: "security.ruleActionAllow" }),
  ).toHaveAttribute("aria-pressed", "true");
  expect(
    within(row).getByRole("button", { name: "security.ruleActionRedact" }),
  ).toBeEnabled();
  expect(
    within(row).getByRole("button", {
      name: "security.ruleActionRedactRestore",
    }),
  ).toBeEnabled();
  expect(
    within(row).queryByRole("button", { name: "security.ruleActionBlock" }),
  ).not.toBeInTheDocument();
  fireEvent.click(
    within(row).getByRole("button", { name: "security.ruleActionAlert" }),
  );
  expect(updateBuiltinAction).toHaveBeenCalledWith(
    "catalog:generic-sk-key-notice",
    "audit",
  );
  for (const [name, action] of [
    ["security.ruleActionRedact", "redact"],
    ["security.ruleActionRedactRestore", "redact_restore"],
  ]) {
    fireEvent.click(within(row).getByRole("button", { name }));
    expect(updateBuiltinAction).toHaveBeenCalledWith(
      "catalog:generic-sk-key-notice",
      action,
    );
  }
});

it("keeps the two password rule descriptions distinct and readable in full", () => {
  extraRules.items = ["password-field", "password-assignment"].map((id) => ({
    id: `catalog:${id}`,
    name: id,
    category: "password",
    riskLevel: "HIGH",
    action: "allow",
    enabled: true,
    isBuiltin: true,
  }));
  render(<SecurityCenterPage />);
  fireEvent.click(screen.getByRole("tab", { name: /security\.tabRules/ }));
  for (const id of ["password-field", "password-assignment"]) {
    const description = screen.getByText(
      `security.builtinRules.catalog_${id}.description`,
    );
    expect(description).not.toHaveClass("truncate");
    expect(description).toHaveAttribute(
      "title",
      `security.builtinRules.catalog_${id}.description`,
    );
  }
  for (const locale of [en, zh, ja, zhTW]) {
    const rules = locale.security.builtinRules;
    expect(rules["catalog_password-field"].description).not.toBe(
      rules["catalog_password-assignment"].description,
    );
  }
});

it("shows persisted aggregation counts and first/last hit times in the list and detail", () => {
  auditRows.items = [
    {
      id: 900,
      timestamp: 1000,
      lastSeenAt: 8000,
      triggerCount: 7,
      appType: "claude",
      providerId: "",
      ruleId: "custom-token",
      ruleName: "Repeated token",
      ruleCategory: "custom",
      riskLevel: "HIGH",
      actionTaken: "audit",
      matchedSnippetMasked: "***",
    },
  ];
  render(<SecurityCenterPage />);
  expect(screen.getByText("security.firstSeenAt")).toBeInTheDocument();
  expect(screen.getByText("security.lastSeenAt")).toBeInTheDocument();
  expect(screen.getByText("7")).toBeInTheDocument();
  fireEvent.click(screen.getByText("Repeated token"));
  const detail = screen.getByRole("dialog");
  expect(
    within(detail).getByText("security.auditSnippetHint"),
  ).toBeInTheDocument();
  expect(within(detail).getByText("security.triggerCount")).toBeInTheDocument();
  expect(within(detail).getByText("7")).toBeInTheDocument();
  expect(
    within(detail).getByText(new Date(8000).toLocaleString("en")),
  ).toBeInTheDocument();
});

it("shows session IDs and unknown sessions and filters by exact session ID", () => {
  const row = {
    id: 900,
    timestamp: 1000,
    appType: "claude",
    providerId: "",
    ruleId: "r",
    ruleName: "Session token",
    ruleCategory: "custom",
    riskLevel: "HIGH",
    actionTaken: "audit",
    matchedSnippetMasked: "***",
  };
  auditRows.items = [
    { ...row, sessionId: "session-a" },
    { ...row, id: 901, ruleName: "Unknown token", sessionId: null },
  ];
  render(<SecurityCenterPage />);
  expect(screen.getByText("session-a")).toBeInTheDocument();
  expect(screen.getByText("security.sessionUnknown")).toBeInTheDocument();
  fireEvent.click(screen.getByText("Session token"));
  expect(
    within(screen.getByRole("dialog")).getByText("session-a"),
  ).toBeInTheDocument();
  fireEvent.click(within(screen.getByRole("dialog")).getByText("common.done"));
  fireEvent.click(
    screen.getByRole("combobox", { name: "securityEvents.source" }),
  );
  fireEvent.click(screen.getByRole("option", { name: "securityEvents.dlp" }));
  fireEvent.change(
    screen.getByRole("textbox", { name: "security.sessionFilter" }),
    { target: { value: "session-a" } },
  );
  expect(
    auditRows.filters.some((filter) => filter.sessionId === "session-a"),
  ).toBe(true);
  fireEvent.click(screen.getByText("security.resetFilters"));
  expect(
    screen.queryByRole("textbox", { name: "security.sessionFilter" }),
  ).toBeNull();
});

it("keeps audit details and the backdrop above navigation with a scrollable body", async () => {
  auditRows.items = [
    {
      id: 900,
      timestamp: 1000,
      appType: "codex",
      providerId: "",
      ruleId: "r",
      ruleName: "Detail token",
      ruleCategory: "custom",
      riskLevel: "HIGH",
      actionTaken: "audit",
      matchedSnippetMasked: "***",
      sessionId: "session-a",
    },
  ];
  // Reproduce the app navigation's stacking layer, rather than testing class names.
  render(
    <>
      <header className="fixed z-[60]">Navigation</header>
      <SecurityCenterPage />
    </>,
  );
  fireEvent.click(screen.getByText("Detail token"));
  const dialog = screen.getByRole("dialog");
  const backdrop = dialog.previousElementSibling as HTMLElement;
  const body =
    within(dialog).getByText("security.sessionId").parentElement!
      .parentElement!;
  const sheet = document.createElement("style");
  sheet.textContent = (
    await postcss([
      tailwindcss({
        content: [{ raw: document.body.innerHTML, extension: "html" }],
        corePlugins: { preflight: false },
      }),
    ]).process("@tailwind utilities;", { from: undefined })
  ).css;
  document.head.appendChild(sheet);
  try {
    const navigationLayer = Number(
      getComputedStyle(screen.getByText("Navigation")).zIndex,
    );
    expect(Number(getComputedStyle(dialog).zIndex)).toBeGreaterThan(
      navigationLayer,
    );
    expect(Number(getComputedStyle(backdrop).zIndex)).toBeGreaterThan(
      navigationLayer,
    );
    expect(getComputedStyle(body).overflowY).toBe("auto");
    fireEvent.click(within(dialog).getByText("common.done"));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  } finally {
    sheet.remove();
  }
});

it("keeps audit headers on one line with reserved column widths and bounded long content", async () => {
  const sessionId = `codex_${"a".repeat(200)}`;
  const ruleName = "A very long detection rule name ".repeat(8);
  auditRows.items = [
    {
      id: 902,
      timestamp: 1000,
      lastSeenAt: 8000,
      triggerCount: 12345,
      appType: "codex",
      ruleId: "long-rule",
      ruleName,
      ruleCategory: "custom",
      riskLevel: "HIGH",
      actionTaken: "audit",
      matchedSnippetMasked: "***",
      sessionId,
    },
  ];
  render(<SecurityCenterPage />);
  const table = screen.getByRole("table");
  const sheet = document.createElement("style");
  sheet.textContent = (
    await postcss([
      tailwindcss({
        content: [{ raw: document.body.innerHTML, extension: "html" }],
        corePlugins: { preflight: false },
      }),
    ]).process("@tailwind utilities;", { from: undefined })
  ).css;
  document.head.appendChild(sheet);
  const pixels = (value: string) =>
    parseFloat(value) * (value.endsWith("rem") ? 16 : 1);
  try {
    expect(getComputedStyle(table).tableLayout).toBe("fixed");
    for (const header of within(table).getAllByRole("columnheader")) {
      expect(getComputedStyle(header).whiteSpace).toBe("nowrap");
    }
    const widths = Array.from(table.querySelectorAll("col"), (col) =>
      pixels(getComputedStyle(col).width),
    );
    expect(widths).toHaveLength(11);
    const headers = within(table)
      .getAllByRole("columnheader")
      .map((header) => header.textContent);
    expect(headers.slice(0, 5)).toEqual([
      "security.firstSeenAt",
      "security.aiService",
      "security.recordType",
      "security.riskLevel",
      "security.recordResult",
    ]);
    for (const key of ["security.firstSeenAt", "security.lastSeenAt"]) {
      expect(widths[headers.indexOf(key)]).toBeGreaterThanOrEqual(176);
    }
    expect(
      widths.slice(0, 6).reduce((sum, width) => sum + width, 0),
    ).toBeLessThanOrEqual(860);
    expect(
      widths[headers.indexOf("security.sessionId")],
    ).toBeGreaterThanOrEqual(150);
    expect(
      widths[headers.indexOf("security.triggerCount")],
    ).toBeGreaterThanOrEqual(112);
    expect(widths.slice(0, -1).every((width) => width >= 96)).toBe(true);
    expect(pixels(getComputedStyle(table).minWidth)).toBeGreaterThanOrEqual(
      widths.reduce((sum, width) => sum + width, 0),
    );
    expect(getComputedStyle(table.parentElement!).overflowX).toBe("auto");
    for (const text of [sessionId, ruleName]) {
      const content = within(table).getByTitle(text, {
        normalizer: (value) => value,
      });
      expect(content.textContent).toBe(text);
      expect(content).toHaveAttribute("title", text);
      expect(getComputedStyle(content).overflow).toBe("hidden");
      expect(getComputedStyle(content).textOverflow).toBe("ellipsis");
    }
  } finally {
    sheet.remove();
  }
});

describe("security event date ranges", () => {
  const now = new Date(2026, 9, 13, 12, 0, 0).getTime();
  const openRange = () =>
    fireEvent.click(
      screen.getByRole("button", { name: "security.todayFilter" }),
    );

  it.each(["7d", "30d"] as const)(
    "applies %s to all stats and the event list, preserving filters and resetting pagination",
    (preset) => {
      vi.spyOn(Date, "now").mockReturnValue(now);
      auditRows.total = 50;
      render(<SecurityCenterPage />);
      fireEvent.click(
        screen.getByRole("combobox", { name: "securityEvents.source" }),
      );
      fireEvent.click(
        screen.getByRole("option", { name: "securityEvents.dlp" }),
      );
      fireEvent.change(
        screen.getByRole("textbox", { name: "security.sessionFilter" }),
        { target: { value: "session-a" } },
      );
      fireEvent.click(
        screen.getByRole("button", { name: "security.nextPage" }),
      );
      expect(
        auditRows.queries.filter((q) => q.pageSize === 20).at(-1)?.page,
      ).toBe(2);
      openRange();
      expect(
        screen.queryByRole("button", { name: "usage.preset14d" }),
      ).not.toBeInTheDocument();
      fireEvent.click(
        screen.getByRole("button", {
          name: preset === "7d" ? "security.last7Days" : "security.last30Days",
        }),
      );
      const startTimestamp =
        resolveUsageRange({ preset }, now).startDate * 1000;
      const queries = auditRows.queries.slice(-3);
      expect(queries).toHaveLength(3);
      for (const query of queries) {
        expect(query.filter.startTimestamp).toBe(startTimestamp);
        expect(query.filter.endTimestamp).toBeUndefined();
        expect(query.page).toBe(1);
      }
      expect(queries[0].filter.view).toBe("tool_calls");
      expect(queries[0].filter.sessionId).toBeUndefined();
      expect(queries[1].filter.sessionId).toBe("session-a");
      expect(queries[2].filter.sessionId).toBeUndefined();
      fireEvent.click(screen.getByText("security.resetFilters"));
      expect(
        screen.queryByRole("textbox", { name: "security.sessionFilter" }),
      ).toBeNull();
      expect(auditRows.queries.slice(-2)[0].filter.startTimestamp).toBe(
        startTimestamp,
      );
    },
  );

  it("applies both custom boundaries to all queries and can return to today", () => {
    vi.spyOn(Date, "now").mockReturnValue(now);
    render(<SecurityCenterPage />);
    openRange();
    fireEvent.change(screen.getByLabelText("usage.startDate"), {
      target: { value: "2026-10-01" },
    });
    fireEvent.change(screen.getByLabelText("usage.startTime"), {
      target: { value: "09:30" },
    });
    fireEvent.change(screen.getByLabelText("usage.endDate"), {
      target: { value: "2026-10-03" },
    });
    fireEvent.change(screen.getByLabelText("usage.endTime"), {
      target: { value: "18:45" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
    for (const query of auditRows.queries.slice(-2)) {
      expect(query.filter.startTimestamp).toBe(
        new Date(2026, 9, 1, 9, 30).getTime(),
      );
      expect(query.filter.endTimestamp).toBe(
        new Date(2026, 9, 3, 18, 45).getTime() + 999,
      );
    }
    fireEvent.click(
      screen.getByRole("button", { name: "security.customDateRange" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "security.todayFilter" }),
    );
    for (const query of auditRows.queries.slice(-2)) {
      expect(query.filter.startTimestamp).toBe(
        resolveUsageRange({ preset: "today" }, now).startDate * 1000,
      );
      expect(query.filter.endTimestamp).toBeUndefined();
    }
  });

  it("does not apply a cancelled custom draft", () => {
    vi.spyOn(Date, "now").mockReturnValue(now);
    render(<SecurityCenterPage />);
    openRange();
    fireEvent.change(screen.getByLabelText("usage.startDate"), {
      target: { value: "2026-10-01" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(
      screen.getByRole("button", { name: "security.todayFilter" }),
    ).toBeInTheDocument();
    for (const query of auditRows.queries.slice(-2)) {
      expect(query.filter.startTimestamp).toBe(
        resolveUsageRange({ preset: "today" }, now).startDate * 1000,
      );
    }
  });
});

it("keeps all tool calls in security events without an extra rules-page link", () => {
  toolRiskFlow.useRealPanel = true;
  render(<SecurityCenterPage />);
  fireEvent.click(screen.getByTestId("security-tab-tool-risk"));
  expect(
    screen.queryByRole("button", { name: "securityEvents.openToolCalls" }),
  ).toBeNull();
  fireEvent.click(screen.getByTestId("security-tab-records"));
  fireEvent.click(screen.getByText("securityEvents.toolCallsView"));
  expect(
    auditRows.queries.filter((q) => q.pageSize === 50).at(-1)?.filter,
  ).toMatchObject({ view: "tool_calls", eventType: "tool_risk" });
});

describe("real tool-event rule seed navigation", () => {
  const boundedSummary = "curl https://example.com <redacted>";
  const event: SecurityEvent = {
    key: "tool_risk:707",
    eventType: "tool_risk",
    timestamp: 1000,
    lastSeenAt: 1000,
    triggerCount: 1,
    appType: "codex",
    sessionId: null,
    riskLevel: "HIGH",
    result: "warning",
    record: {
      id: 707,
      timestamp: 1000,
      source: "model_response",
      stage: "proposed",
      clientCategory: "codex",
      operationCategory: "network_request",
      commandClass: "network_egress",
      commandSummary: boundedSummary,
      detectionScope: "in_scope",
      integrityStatus: "complete",
      verdict: "risky",
      riskCategory: "data_exfiltration",
      severity: "medium",
      reasonCode: "exfil_to_remote",
      policyVersion: 1,
      ruleIds: ["builtin-exfil"],
      suppressedCount: 0,
    },
  };

  it("opens the real top-level editor with only enum metadata, consumes the seed and does not reopen after remount", async () => {
    toolRiskFlow.useRealPanel = true;
    toolRiskFlow.events = [event];
    render(<SecurityCenterPage />);
    fireEvent.click(screen.getByText("toolRisk.category.data_exfiltration"));
    expect(screen.getByRole("dialog")).toHaveTextContent(boundedSummary);
    fireEvent.click(screen.getByText("toolRisk.createRuleFromEvent"));

    expect(screen.getByTestId("security-tab-tool-risk")).toHaveAttribute(
      "aria-selected",
      "true",
    );
    const editor = screen.getByRole("dialog");
    expect(within(editor).getByLabelText("toolRisk.fieldName")).toHaveValue(
      "toolRisk.eventRuleName",
    );
    expect(
      within(editor).getByRole("combobox", {
        name: "toolRisk.fieldCommandClass",
      }),
    ).toHaveTextContent("toolRisk.commandClass.network_egress");
    expect(editor).not.toHaveTextContent(boundedSummary);
    expect(editor.innerHTML).not.toContain("https://example.com");
    const seed = {
      operationCategory: "network_request",
      commandClass: "network_egress",
      riskCategory: "data_exfiltration",
      severity: "medium",
      reasonCode: "exfil_to_remote",
    };
    expect(toolRiskFlow.seeds.filter(Boolean)).toEqual([seed]);
    expect(toolRiskFlow.seeds.at(-1)).toBeNull();
    expect(toolRiskFlow.saveRule).not.toHaveBeenCalled();
    fireEvent.click(
      within(editor).getByRole("button", { name: "common.save" }),
    );
    await waitFor(() => expect(toolRiskFlow.saveRule).toHaveBeenCalledOnce());
    expect(toolRiskFlow.saveRule).toHaveBeenCalledWith({
      id: null,
      name: "toolRisk.eventRuleName",
      description: "",
      enabled: false,
      selector: { target: { kind: "operation", types: ["network_request"] } },
      conditions: [
        { field: "/command_class", op: "eq", value: "network_egress" },
      ],
      riskCategory: "data_exfiltration",
      severity: "medium",
      reasonCode: "exfil_to_remote",
      localReview: "off",
      expectedRevision: null,
    });
    expect(JSON.stringify(toolRiskFlow.saveRule.mock.calls)).not.toContain(
      boundedSummary,
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    fireEvent.click(screen.getByTestId("security-tab-records"));
    fireEvent.click(screen.getByTestId("security-tab-tool-risk"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(toolRiskFlow.seeds.at(-1)).toBeNull();
    expect(toolRiskFlow.saveRule).toHaveBeenCalledOnce();
  });

  it("drops arbitrary event metadata before opening the editor and leaves an explicit incomplete draft", () => {
    toolRiskFlow.useRealPanel = true;
    toolRiskFlow.events = [
      {
        ...event,
        record: {
          ...event.record,
          operationCategory: "future-operation-never-seed",
          commandClass: "future-class-never-seed" as never,
          riskCategory: "future-category-never-seed",
          severity: "future-severity-never-seed",
          reasonCode: "future-reason-never-seed",
        },
      } as SecurityEvent,
    ];
    render(<SecurityCenterPage />);
    fireEvent.click(screen.getByTestId("security-event-tool_risk:707"));
    fireEvent.click(screen.getByText("toolRisk.createRuleFromEvent"));
    expect(toolRiskFlow.seeds.filter(Boolean)).toEqual([{}]);
    expect(toolRiskFlow.seeds.at(-1)).toBeNull();
    const editor = screen.getByRole("dialog");
    expect(editor.innerHTML).not.toContain("never-seed");
    expect(editor.innerHTML).not.toContain(boundedSummary);
    expect(within(editor).getByTestId("tool-risk-save")).toBeDisabled();
    expect(toolRiskFlow.saveRule).not.toHaveBeenCalled();
  });
});

describe("redact_restore public rule controls", () => {
  it("selects restoration inline and explains scope and tool risks", () => {
    render(<SecurityCenterPage />);
    fireEvent.click(screen.getByRole("tab", { name: "security.tabRules" }));
    const row = screen.getByTestId("security-rule-rule-1");
    fireEvent.click(
      within(row).getByRole("button", {
        name: "security.ruleActionRedactRestore",
      }),
    );
    expect(updateCustomAction).toHaveBeenCalledWith("rule-1", "redact_restore");
    expect(screen.getByText("security.redactRestoreScope")).toBeInTheDocument();
    expect(screen.getByText("security.redactRestoreRisk")).toBeInTheDocument();
  });

  it("saves restoration from the editor without changing the default", () => {
    render(<SecurityCenterPage />);
    fireEvent.click(screen.getByRole("tab", { name: "security.tabRules" }));
    fireEvent.click(
      within(screen.getByTestId("security-rule-rule-1")).getByRole("button", {
        name: "common.edit",
      }),
    );
    const dialog = screen.getByRole("dialog");
    const field = within(dialog).getByText(
      "security.dialogAction",
    ).parentElement!;
    fireEvent.click(within(field).getByRole("combobox"));
    fireEvent.click(
      screen.getByRole("option", {
        name: "security.dialogActionRedactRestore",
      }),
    );
    expect(
      within(dialog).getByText("security.redactRestoreScope"),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByText("security.redactRestoreRisk"),
    ).toBeInTheDocument();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "security.saveRule" }),
    );
    expect(saveRule).toHaveBeenCalledWith(
      expect.objectContaining({ id: "rule-1", action: "redact_restore" }),
    );
  });

  it.each([
    ["en", en],
    ["zh", zh],
    ["ja", ja],
    ["zh-TW", zhTW],
  ] as const)("has explicit restoration copy in %s", (_, locale) => {
    const copy = locale.security;
    for (const key of [
      "ruleActionRedactRestore",
      "dialogActionRedactRestore",
      "resultRedactRestore",
      "redactRestoreScope",
      "redactRestoreRisk",
      "notifyRedactRestoreTitle",
      "notifyRedactRestoreBody",
    ] as const) {
      expect(copy[key]).toBeTruthy();
      expect(copy[key]).not.toBe(key);
    }
    expect(copy.redactRestoreScope).toContain("Codex");
    expect(copy.redactRestoreScope).toContain("HTTP");
    expect(copy.redactRestoreScope).toContain("ChatGPT");
    expect(copy.redactRestoreScope).toContain("[REDACTED]");
    expect(copy.redactRestoreRisk).toContain("JSON");
    expect(copy.redactRestoreRisk).toContain("SQL");
  });
});

describe("generic sk notice actions", () => {
  it("supports redaction and restoration like other built-in key rules", () => {
    extraRules.items = [
      {
        id: "catalog:generic-sk-key-notice",
        name: "Generic key",
        category: "api_token",
        riskLevel: "MEDIUM",
        action: "audit",
        enabled: true,
        isBuiltin: true,
      },
    ];
    render(<SecurityCenterPage />);
    fireEvent.click(screen.getByRole("tab", { name: "security.tabRules" }));
    const generic = screen.getByTestId(
      "security-rule-catalog:generic-sk-key-notice",
    );
    for (const action of [
      "security.ruleActionRedact",
      "security.ruleActionRedactRestore",
    ]) {
      const button = within(generic).getByRole("button", { name: action });
      expect(button).toBeEnabled();
      fireEvent.click(button);
    }
    expect(updateBuiltinAction).toHaveBeenCalledWith(
      "catalog:generic-sk-key-notice",
      "redact",
    );
    expect(updateBuiltinAction).toHaveBeenCalledWith(
      "catalog:generic-sk-key-notice",
      "redact_restore",
    );
    expect(
      within(generic).getByRole("button", { name: "security.ruleActionAlert" }),
    ).toBeEnabled();
    expect(
      within(generic).getByRole("button", { name: "security.ruleActionAllow" }),
    ).toBeEnabled();
    const builtin = screen.getByTestId("security-rule-builtin-token");
    expect(
      within(builtin).getByRole("button", {
        name: "security.ruleActionRedactRestore",
      }),
    ).toBeInTheDocument();
  });
});

describe("DLP rule sandbox", () => {
  const match: RuleMatchResult = {
    ruleId: "fixture-rule",
    ruleName: "Synthetic match",
    category: "custom",
    riskLevel: "HIGH",
    action: "redact",
    matchedSnippetMasked: "[REDACTED]",
    location: "text",
  };

  function openSandbox() {
    render(<SecurityCenterPage />);
    fireEvent.click(screen.getByRole("tab", { name: "security.tabRules" }));
    const textarea = screen.getByPlaceholderText("security.sandboxPlaceholder");
    const changeInput = (value: string) =>
      fireEvent.change(textarea, { target: { value } });
    const run = () =>
      fireEvent.click(screen.getByRole("button", { name: "security.runTest" }));
    return { changeInput, run };
  }

  afterEach(() => {
    testRuleMatch.mockReset();
    vi.mocked(toast.error).mockClear();
  });

  it.each([
    { results: [match], label: "security.matchedCount" },
    { results: [], label: "security.cleanPass" },
  ])(
    "clears $label after editing and prompts for a new run",
    async ({ results, label }) => {
      testRuleMatch.mockResolvedValueOnce(results).mockResolvedValueOnce([]);
      const { changeInput, run } = openSandbox();
      changeInput("First sample");
      run();
      expect(await screen.findByText(label)).toBeInTheDocument();

      changeInput("Second sample");
      expect(
        screen.queryByText("security.testResults"),
      ).not.toBeInTheDocument();
      expect(screen.getByRole("status")).toHaveTextContent(
        "security.sandboxRunAgain",
      );
      expect(testRuleMatch).toHaveBeenCalledTimes(1);

      run();
      expect(testRuleMatch).toHaveBeenLastCalledWith("Second sample");
      expect(await screen.findByText("security.cleanPass")).toBeInTheDocument();
      expect(
        screen.queryByText("security.sandboxRunAgain"),
      ).not.toBeInTheDocument();
    },
  );

  it.each(["", "Second sample", "First sample"])(
    "discards a pending result after editing to %j",
    async (next) => {
      let complete!: (results: RuleMatchResult[]) => void;
      testRuleMatch.mockReturnValueOnce(
        new Promise((resolve) => {
          complete = resolve;
        }),
      );
      const { changeInput, run } = openSandbox();
      changeInput("First sample");
      run();
      changeInput("Intermediate edit");
      changeInput(next);
      await act(async () => complete([match]));
      expect(
        screen.queryByText("security.testResults"),
      ).not.toBeInTheDocument();
      if (next) {
        expect(
          screen.getByText("security.sandboxRunAgain"),
        ).toBeInTheDocument();
      } else {
        expect(
          screen.getByRole("button", { name: "security.runTest" }),
        ).toBeDisabled();
        expect(
          screen.queryByText("security.sandboxRunAgain"),
        ).not.toBeInTheDocument();
      }
    },
  );

  it("ignores failures from a pending test after editing", async () => {
    let fail!: (error: Error) => void;
    testRuleMatch.mockReturnValueOnce(
      new Promise((_, reject) => {
        fail = reject;
      }),
    );
    const { changeInput, run } = openSandbox();
    changeInput("First sample");
    run();
    changeInput("Second sample");
    await act(async () => fail(new Error("Synthetic internal failure")));
    expect(toast.error).not.toHaveBeenCalled();
    expect(screen.getByText("security.sandboxRunAgain")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "security.runTest" }),
    ).toBeEnabled();
  });

  it("reports a current failure without showing raw error details or an earlier verdict", async () => {
    testRuleMatch
      .mockResolvedValueOnce([])
      .mockRejectedValueOnce(new Error("Synthetic internal failure"));
    const { changeInput, run } = openSandbox();
    changeInput("First sample");
    run();
    expect(await screen.findByText("security.cleanPass")).toBeInTheDocument();
    run();
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("security.sandboxRunFailed"),
    );
    expect(screen.queryByText("security.testResults")).not.toBeInTheDocument();
  });

  it("disables running sandbox test on empty or whitespace input and never shows cleanPass", () => {
    render(<SecurityCenterPage />);
    fireEvent.click(screen.getByRole("tab", { name: "security.tabRules" }));

    const runButton = screen.getByRole("button", { name: "security.runTest" });
    const textarea = screen.getByPlaceholderText("security.sandboxPlaceholder");

    expect(runButton).toBeDisabled();
    expect(screen.queryByText("security.cleanPass")).not.toBeInTheDocument();

    fireEvent.change(textarea, { target: { value: "   \n\t  " } });
    expect(runButton).toBeDisabled();
    expect(screen.queryByText("security.cleanPass")).not.toBeInTheDocument();

    fireEvent.change(textarea, { target: { value: "hello world" } });
    expect(runButton).toBeEnabled();

    fireEvent.change(textarea, { target: { value: "" } });
    expect(runButton).toBeDisabled();
    expect(screen.queryByText("security.cleanPass")).not.toBeInTheDocument();
  });
});
