import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import {
  afterAll,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { RequestLogTable } from "@/components/usage/RequestLogTable";
import { getFreshInputTokens, type UsageRangeSelection } from "@/types/usage";
import i18n from "i18next";
import en from "@/i18n/locales/en.json";

const useRequestLogsMock = vi.hoisted(() => vi.fn());
const scrollIntoViewMock = vi.fn();

beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
    configurable: true,
    value: scrollIntoViewMock,
  });
});
afterAll(() => {
  Reflect.deleteProperty(HTMLElement.prototype, "scrollIntoView");
});

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (...args: Parameters<typeof i18n.t>) => i18n.t(...args),
    i18n: {
      resolvedLanguage: "en",
      language: "en",
    },
  }),
}));

vi.mock("@/lib/query/usage", () => ({
  useRequestLogs: (args: unknown) => useRequestLogsMock(args),
}));

vi.mock("@/components/ui/button", () => ({
  Button: ({ children, ...props }: any) => (
    <button {...props}>{children}</button>
  ),
}));

vi.mock("@/components/ui/input", () => ({
  Input: (props: any) => <input {...props} />,
}));

vi.mock("@/components/ui/select", () => ({
  Select: ({ value, onValueChange, children }: any) => (
    <div data-testid="mock-select" data-value={value}>
      <select
        aria-label="mock-status-select"
        value={value}
        onChange={(e) => onValueChange?.(e.target.value)}
      >
        {children}
      </select>
    </div>
  ),
  SelectTrigger: () => null,
  SelectValue: () => null,
  SelectContent: ({ children }: any) => <>{children}</>,
  SelectItem: ({ value, children }: any) => (
    <option value={value}>{children}</option>
  ),
}));

vi.mock("@/components/ui/table", () => ({
  Table: ({ children }: any) => <table>{children}</table>,
  TableBody: ({ children }: any) => <tbody>{children}</tbody>,
  TableCell: ({ children, ...props }: any) => <td {...props}>{children}</td>,
  TableHead: ({ children, ...props }: any) => <th {...props}>{children}</th>,
  TableHeader: ({ children }: any) => <thead>{children}</thead>,
  TableRow: ({ children }: any) => <tr>{children}</tr>,
}));

describe("RequestLogTable", () => {
  it("shows the stream cause and initial HTTP status for failed usage rows", () => {
    const data = [
      [400, "stream:context_length_exceeded:http=200"],
      [500, "stream:dlp_restore_failed:http=200"],
      [502, "routing_upstream_stream_failed (502)"],
      [502, "stream:synthetic-private:http=200"],
    ].map(([statusCode, errorMessage], index) => ({
      requestId: String(index),
      appType: "codex",
      model: "synthetic",
      statusCode,
      errorMessage,
      inputTokens: 0,
      outputTokens: 0,
      cacheReadTokens: 0,
      cacheCreationTokens: 0,
      totalCostUsd: "0",
      latencyMs: 10,
      createdAt: 1000,
    }));
    useRequestLogsMock.mockReturnValue({ data: { data, total: data.length } });
    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        refreshIntervalMs={0}
      />,
    );
    expect(screen.getByText("Context limit exceeded")).toBeInTheDocument();
    expect(screen.getByText("DLP restoration failed")).toBeInTheDocument();
    expect(screen.getAllByText("HTTP 200")).toHaveLength(2);
    expect(screen.queryByTitle(/synthetic-private/)).toBeNull();
    expect(
      screen.getByTitle("routing_upstream_stream_failed (502)"),
    ).toBeInTheDocument();
  });
  beforeEach(() => {
    scrollIntoViewMock.mockClear();
    i18n.addResourceBundle(
      "en",
      "translation",
      { common: en.common, usage: en.usage, routingPage: en.routingPage },
      true,
      true,
    );
    void i18n.changeLanguage("en");
    useRequestLogsMock.mockReset();
    useRequestLogsMock.mockImplementation(
      ({ page = 0, pageSize = 20 }: { page?: number; pageSize?: number }) => ({
        data: {
          data: [],
          total: 120,
          page,
          pageSize,
        },
        isLoading: false,
      }),
    );
  });

  it("shows the classifier's verdict on its own usage row", () => {
    const decisions = [
      ["matched", "easy", "Easy task"],
      ["matched", "hard", "Hard task"],
      ["matched", undefined, "Intent matched"],
      ["no_match", undefined, en.routingPage.classificationBadge.no_match],
      ["timeout", undefined, en.routingPage.classificationBadge.timeout],
      ["invalid_output", undefined, en.routingPage.classificationBadge.failed],
      ["unknown", undefined, "Result not recorded"],
    ] as const;
    const data = [...decisions, [undefined, undefined, "proxy"]].map(
      ([classificationOutcome, classificationResult], index) => ({
        requestId: String(index),
        providerId: "provider",
        appType: "codex",
        model: "shared-model",
        classificationOutcome,
        classificationResult,
        inputTokens: 10,
        outputTokens: 2,
        cacheReadTokens: 0,
        cacheCreationTokens: 0,
        totalCostUsd: "0.01",
        latencyMs: 100,
        statusCode: classificationOutcome === "timeout" ? 504 : 200,
        createdAt: 1000,
      }),
    );
    useRequestLogsMock.mockReturnValue({ data: { data, total: data.length } });
    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        refreshIntervalMs={0}
      />,
    );
    const rows = screen.getAllByRole("row").slice(1);
    expect(rows).toHaveLength(data.length);
    for (const [index, [, , label]] of decisions.entries()) {
      expect(rows[index]).toHaveTextContent("Intent classification");
      expect(rows[index]).toHaveTextContent(label);
      expect(rows[index]).toHaveTextContent("shared-model");
    }
    expect(rows.at(-1)).toHaveTextContent("proxy");
    expect(rows.at(-1)).not.toHaveTextContent("Intent classification");
  });

  it("uses readable names for billing/request/response fields and unknown historical aliases", () => {
    const known = `model-${"a".repeat(64)}`;
    const unknown = `model-${"b".repeat(64)}`;
    useRequestLogsMock.mockReturnValue({
      data: {
        data: [
          {
            requestId: "synthetic-record",
            appType: "opencode",
            providerId: "_opencode_session",
            model: `vary-provider/${unknown}`,
            requestModel: `vary-provider/${known}`,
            pricingModel: known,
            inputTokens: 10,
            outputTokens: 5,
            cacheReadTokens: 0,
            cacheCreationTokens: 0,
            totalCostUsd: "0.5",
            latencyMs: 100,
            statusCode: 200,
            createdAt: 1000,
          },
        ],
        total: 1,
      },
      isLoading: false,
    });
    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        refreshIntervalMs={0}
        modelNames={{ [known]: "Synthetic Model · Synthetic supplier" }}
      />,
    );

    const headings = screen.getAllByRole("columnheader");
    const cells = screen.getAllByRole("cell");
    for (const column of [3, 4, 5, 6]) {
      expect(headings[column]).toHaveClass("text-right");
      expect(cells[column]).toHaveClass("text-right");
    }
    for (const column of [0, 1, 2, 7, 8]) {
      expect(headings[column]).toHaveClass("text-left");
      expect(cells[column]).toHaveClass("text-left");
    }
    expect(
      screen.getByText("Synthetic Model · Synthetic supplier"),
    ).toBeVisible();
    expect(
      screen.getByText(
        "Synthetic Model · Synthetic supplier → Unknown historical model · bbbbbbbbbbbb",
      ),
    ).toBeVisible();
    expect(
      screen.queryByText(`vary-provider/${known}`),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText(`vary-provider/${unknown}`),
    ).not.toBeInTheDocument();
  });

  it("uses the plain Codex source name without changing a saved provider's name", () => {
    useRequestLogsMock.mockReturnValue({
      data: {
        data: ["_codex_session", "saved"].map((providerId) => ({
          requestId: providerId,
          providerId,
          providerName: "Codex (Session)",
          appType: "codex",
          model: "synthetic-model",
          inputTokens: 10,
          outputTokens: 5,
          cacheReadTokens: 0,
          cacheCreationTokens: 0,
          totalCostUsd: "0.5",
          latencyMs: 100,
          statusCode: 200,
          createdAt: 1000,
        })),
        total: 2,
      },
      isLoading: false,
    });
    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        refreshIntervalMs={0}
      />,
    );
    expect(screen.getByText("Codex")).toBeVisible();
    expect(screen.queryByText("Provider unattributed")).not.toBeInTheDocument();
    expect(screen.getByText("Codex (Session)")).toBeVisible();
    expect(
      screen.getByRole("columnheader", { name: "Provider / source" }),
    ).toBeVisible();
  });

  it("anchors the shorter last page in view instead of retaining the old bottom scroll position", () => {
    useRequestLogsMock.mockImplementation(({ page, pageSize }) => ({
      data: { data: [], total: 48, page, pageSize },
      isLoading: false,
    }));
    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        refreshIntervalMs={0}
      />,
    );
    expect(scrollIntoViewMock).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "3" }));
    expect(scrollIntoViewMock).toHaveBeenCalledWith({ block: "start" });
    expect(useRequestLogsMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ page: 2 }),
    );
  });

  it("shows the actual pricing model and retains distinct request and response identifiers", () => {
    useRequestLogsMock.mockReturnValue({
      data: {
        data: [
          {
            requestId: "synthetic",
            providerId: "supplier",
            providerName: "Synthetic",
            model: "response-model",
            pricingModel: "billing-model",
            requestModel: "configured-model",
            inputTokens: 10,
            outputTokens: 5,
            cacheReadTokens: 0,
            cacheCreationTokens: 0,
            totalCostUsd: "0.5",
            latencyMs: 100,
            statusCode: 200,
            createdAt: 1000,
          },
        ],
        total: 1,
      },
      isLoading: false,
    });
    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        refreshIntervalMs={0}
      />,
    );
    expect(screen.getByText("billing-model")).toBeVisible();
    expect(screen.getByText(/configured-model/)).toBeVisible();
    expect(screen.getByText(/response-model/)).toBeVisible();
  });
  it("resets pagination when the dashboard range changes", async () => {
    const initialRange: UsageRangeSelection = { preset: "today" };
    const nextRange: UsageRangeSelection = {
      preset: "custom",
      customStartDate: 1_710_000_000,
      customEndDate: 1_710_086_400,
    };

    const { rerender } = render(
      <RequestLogTable
        range={initialRange}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "2" }));

    await waitFor(() => {
      expect(useRequestLogsMock).toHaveBeenLastCalledWith(
        expect.objectContaining({
          page: 1,
          range: initialRange,
        }),
      );
    });

    rerender(
      <RequestLogTable
        range={nextRange}
        rangeLabel="Custom"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    await waitFor(() => {
      expect(useRequestLogsMock).toHaveBeenLastCalledWith(
        expect.objectContaining({
          page: 0,
          range: nextRange,
        }),
      );
    });
  });

  it("resets pagination when the dashboard app filter changes", async () => {
    const range: UsageRangeSelection = { preset: "today" };
    const { rerender } = render(
      <RequestLogTable
        range={range}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "2" }));

    await waitFor(() => {
      expect(useRequestLogsMock).toHaveBeenLastCalledWith(
        expect.objectContaining({
          page: 1,
          range,
        }),
      );
    });

    rerender(
      <RequestLogTable
        range={range}
        rangeLabel="Today"
        appType="claude"
        refreshIntervalMs={0}
      />,
    );

    await waitFor(() => {
      expect(useRequestLogsMock).toHaveBeenLastCalledWith(
        expect.objectContaining({
          page: 0,
          range,
        }),
      );
    });
  });

  it("exposes sanitized errorMessage on failed status badges and subtracts cacheCreationTokens for cache-inclusive apps", () => {
    expect(
      getFreshInputTokens({
        appType: "codex",
        inputTokens: 170,
        cacheReadTokens: 100,
        cacheCreationTokens: 20,
      }),
    ).toBe(50);
    expect(
      getFreshInputTokens({
        appType: "claude",
        inputTokens: 50,
        cacheReadTokens: 100,
        cacheCreationTokens: 20,
      }),
    ).toBe(50);

    useRequestLogsMock.mockReturnValue({
      data: {
        data: [
          {
            requestId: "failed-1",
            appType: "codex",
            providerId: "_routing",
            providerName: "VaryAI Routing",
            model: "gpt-5.6-luna",
            requestModel: "vary-auto/group-1",
            costMultiplier: "1.0",
            inputTokens: 0,
            outputTokens: 0,
            cacheReadTokens: 0,
            cacheCreationTokens: 0,
            inputCostUsd: "0",
            outputCostUsd: "0",
            cacheReadCostUsd: "0",
            cacheCreationCostUsd: "0",
            totalCostUsd: "0",
            isStreaming: true,
            latencyMs: 120,
            statusCode: 401,
            errorMessage: "routing_upstream_rejected (upstream 401)",
            createdAt: 1000,
          },
        ],
        total: 1,
        page: 0,
        pageSize: 20,
      },
      isLoading: false,
    });

    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    const badge = screen.getByText("401");
    expect(badge).toHaveAttribute(
      "title",
      "routing_upstream_rejected (upstream 401)",
    );
  });

  it("filters request logs by all, success, and failed outcomes", () => {
    render(
      <RequestLogTable
        range={{ preset: "today" }}
        rangeLabel="Today"
        appType="all"
        refreshIntervalMs={0}
      />,
    );

    const select = screen.getByLabelText(
      "mock-status-select",
    ) as HTMLSelectElement;
    const options = Array.from(select.options).map((option) => ({
      value: option.value,
      label: option.textContent,
    }));
    expect(options).toEqual([
      { value: "all", label: en.common.all },
      { value: "success", label: en.usage.statusFilter.success },
      { value: "failed", label: en.usage.statusFilter.failed },
    ]);

    expect(useRequestLogsMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        filters: expect.objectContaining({ statusOutcome: undefined }),
      }),
    );

    fireEvent.change(select, { target: { value: "success" } });
    expect(useRequestLogsMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        filters: expect.objectContaining({ statusOutcome: "success" }),
      }),
    );

    fireEvent.change(select, { target: { value: "failed" } });
    expect(useRequestLogsMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        filters: expect.objectContaining({ statusOutcome: "failed" }),
      }),
    );

    fireEvent.change(select, { target: { value: "all" } });
    expect(useRequestLogsMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        filters: expect.objectContaining({ statusOutcome: undefined }),
      }),
    );
  });
});
