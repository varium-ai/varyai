import { fireEvent, render, screen, within } from "@testing-library/react";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { describe, expect, it } from "vitest";
import { APP_IDS } from "@/config/appConfig";
import { recordedTokenMetrics } from "@/components/sessions/HistoryTokenUsage";
import { HistorySource } from "@/components/sessions/HistorySource";
import type { HistoryMetrics, HistoryRow } from "@/lib/api/sessions";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import ja from "@/i18n/locales/ja.json";
import zhTW from "@/i18n/locales/zh-TW.json";

const resources = { en, zh, ja, "zh-TW": zhTW };
const example: HistoryMetrics = {
  inputTokens: 16,
  cacheReadTokens: 12800,
  cacheCreationTokens: 0,
  outputTokens: 18,
  cacheHitRate: 12800 / 12816,
};

async function mount(metrics?: HistoryMetrics, language = "en") {
  const i18n = createInstance();
  await i18n.init({
    lng: language,
    resources: Object.fromEntries(
      Object.entries(resources).map(([locale, translation]) => [
        locale,
        { translation },
      ]),
    ),
  });
  return {
    i18n,
    ...render(
      <I18nextProvider i18n={i18n}>
        <HistorySource route={{ model: "Synthetic model", metrics }} />
      </I18nextProvider>,
    ),
  };
}

describe("history token presentation", () => {
  it.each(Object.keys(resources))(
    "explains recorded request scope in the token tooltip in %s",
    async (language) => {
      const { i18n } = await mount(example, language);
      fireEvent.focus(
        screen.getByRole("button", {
          name: i18n.t("sessionHistory.tokenUsage"),
        }),
      );
      const tip = await screen.findByRole("tooltip");
      expect(tip).toHaveTextContent(
        i18n.t("sessionHistory.accountingScopeHelp"),
      );
      expect(tip).toHaveTextContent(i18n.t("sessionHistory.scopeMainHelp"));
    },
  );

  it.each([...APP_IDS.filter((agent) => agent !== "glm"), "omp"])(
    "keeps scope help behind a question-mark tooltip for %s with cost-only history",
    async (agent) => {
      const { i18n } = await mount();
      render(
        <I18nextProvider i18n={i18n}>
          <HistorySource
            row={
              {
                reference: { agent, key: "fixture" },
                costUsd: "0.130576",
              } as HistoryRow
            }
          />
        </I18nextProvider>,
      );
      expect(
        screen.queryByText(i18n.t("sessionHistory.transcriptScopeHelp")),
      ).toBeNull();
      expect(
        screen.queryByText(i18n.t("sessionHistory.accountingScopeHelp")),
      ).toBeNull();
      fireEvent.focus(
        screen.getByRole("button", {
          name: i18n.t("sessionHistory.scopeHelp"),
        }),
      );
      const tooltip = await screen.findByRole("tooltip");
      expect(tooltip).toHaveTextContent(
        i18n.t("sessionHistory.transcriptScopeHelp"),
      );
      expect(tooltip).toHaveTextContent(
        i18n.t("sessionHistory.accountingScopeHelp"),
      );
    },
  );
  it.each(Object.keys(resources))(
    "opens and dismisses the scope help on keyboard focus in %s",
    async (language) => {
      const { i18n } = await mount(undefined, language);
      render(
        <I18nextProvider i18n={i18n}>
          <HistorySource
            row={
              { reference: { agent: "codex", key: "fixture" } } as HistoryRow
            }
          />
        </I18nextProvider>,
      );
      const trigger = screen.getByRole("button", {
        name: i18n.t("sessionHistory.scopeHelp"),
      });
      expect(trigger).toHaveAttribute("type", "button");
      expect(trigger.querySelector("svg")).toHaveAttribute(
        "aria-hidden",
        "true",
      );
      expect(screen.queryByRole("tooltip")).toBeNull();
      fireEvent.focus(trigger);
      const tooltip = await screen.findByRole("tooltip");
      expect(tooltip).toHaveTextContent(
        i18n.t("sessionHistory.transcriptScopeHelp"),
      );
      expect(tooltip).toHaveTextContent(
        i18n.t("sessionHistory.accountingScopeHelp"),
      );
      fireEvent.keyDown(trigger, { key: "Escape" });
      expect(screen.queryByRole("tooltip")).toBeNull();
    },
  );
  it("shows source-independent scope totals and partial costs without guessing unknown usage", async () => {
    await mount({
      ...example,
      usageBreakdown: [
        {
          kind: "main",
          inputTokens: 16,
          outputTokens: 18,
          cacheReadTokens: 12800,
          cacheCreationTokens: 0,
          costUsd: "0.1",
          requests: 1,
        },
        {
          kind: "subagent",
          inputTokens: 59676,
          outputTokens: 1020,
          cacheReadTokens: 10240,
          cacheCreationTokens: 0,
          costUsd: "0.130576",
          requests: 4,
        },
        {
          kind: "unclassified",
          inputTokens: 10,
          outputTokens: 2,
          cacheReadTokens: 0,
          cacheCreationTokens: 0,
          costUsd: null,
          requests: 1,
        },
      ],
    });
    fireEvent.focus(screen.getByRole("button", { name: "Token usage" }));
    const tip = await screen.findByRole("tooltip");
    expect(tip).toHaveTextContent("Main conversation");
    expect(tip).toHaveTextContent("Subagents");
    expect(tip).toHaveTextContent("Unclassified");
    expect(tip).toHaveTextContent("70,936");
    expect(tip).toHaveTextContent("0.130576");
  });
  it("shows total tokens before input, output and cache", async () => {
    await mount(
      {
        inputTokens: 5300000,
        outputTokens: 107000,
        cacheReadTokens: 72000000,
        cacheCreationTokens: 1000000,
      },
      "zh",
    );
    expect(screen.getByRole("button")).toHaveTextContent(
      "总 Token 78.4M · 输入 5.3M · 输出 107K · 缓存 73M",
    );
  });
  it.each(Object.keys(resources))(
    "explains the screenshot example without double counting in %s",
    async (language) => {
      const { i18n } = await mount(example, language);
      const format = (value: number) => value.toLocaleString(language);
      const formula = i18n.t("sessionHistory.inputTokenFormula");
      expect(screen.queryByText(formula)).toBeNull();
      const trigger = screen.getByRole("button", {
        name: i18n.t("sessionHistory.tokenUsage"),
      });
      fireEvent.focus(trigger);
      const tip = await screen.findByRole("tooltip");
      expect(tip).toHaveTextContent(formula);
      for (const [key, value] of [
        ["inputTokens", 16],
        ["cacheReadTokens", 12800],
        ["cacheWriteTokens", 0],
        ["totalInputTokens", 12816],
        ["outputTokens", 18],
        ["tokenCount", 12834],
      ] as const) {
        expect(
          within(tip).getByText(
            i18n.t(`sessionHistory.${key}`, { amount: format(value) }),
          ),
        ).toBeInTheDocument();
      }
      fireEvent.keyDown(trigger, { key: "Escape" });
      expect(screen.queryByRole("tooltip")).toBeNull();
      expect(screen.getByText(/99[.,]88/)).toBeVisible();
    },
  );

  it.each([...APP_IDS.filter((agent) => agent !== "glm"), "omp"])(
    "keeps normalized %s native metrics separate from gateway metrics",
    async () => {
      const gateway = { ...example, inputTokens: 500 };
      const original = structuredClone(example);
      expect(recordedTokenMetrics(example, gateway)).toBe(example);
      await mount(recordedTokenMetrics(example, gateway));
      expect(screen.getByText("Cache 12.8K")).toBeVisible();
      expect(example).toEqual(original);
    },
  );

  it("uses gateway fallback only when native counters are absent, including external oh-my-pi", async () => {
    expect(recordedTokenMetrics({ cacheHitRate: 0.5 }, example)).toBe(example);
    await mount(recordedTokenMetrics(undefined, example));
    expect(screen.getByText("Cache 12.8K")).toBeVisible();
    expect(recordedTokenMetrics({ inputTokens: 0 }, example)).toEqual({
      inputTokens: 0,
    });
  });

  it("includes cache writes exactly once in input and total tokens", async () => {
    await mount({ ...example, cacheCreationTokens: 100 });
    expect(screen.getByText("Cache 12.9K")).toBeVisible();
    expect(screen.getByText("Total 12.9K tokens")).toBeVisible();
  });

  it.each([undefined, null])(
    "does not treat a missing cache write counter (%s) as zero",
    async (cacheCreationTokens) => {
      await mount({ ...example, cacheCreationTokens });
      expect(screen.queryByText(/^Total input [\d,]+$/)).toBeNull();
      expect(screen.getByText("12.8K recorded tokens (partial)")).toBeVisible();
      fireEvent.focus(screen.getByRole("button", { name: "Token usage" }));
      expect(await screen.findByRole("tooltip")).not.toHaveTextContent(
        "Cache write 0",
      );
    },
  );

  it("keeps known input total when output is missing", async () => {
    await mount({ ...example, outputTokens: undefined });
    expect(screen.getByText("12.8K recorded tokens (partial)")).toBeVisible();
    fireEvent.focus(screen.getByRole("button"));
    expect(await screen.findByRole("tooltip")).toHaveTextContent(
      "Total input 12,816",
    );
  });

  it.each([
    undefined,
    {},
    { cacheHitRate: 0.5 },
    { inputTokens: -1 },
    { inputTokens: Number.NaN },
    { inputTokens: Number.POSITIVE_INFINITY },
    { inputTokens: 1.5 },
    { ...example, inputTokens: Number.MAX_SAFE_INTEGER },
  ])("hides absent or unsafe counters: %j", async (metrics) => {
    await mount(metrics);
    expect(screen.queryByRole("group", { name: "Token usage" })).toBeNull();
  });

  it("retains explicitly recorded zero counters", async () => {
    await mount({
      inputTokens: 0,
      outputTokens: 0,
      cacheReadTokens: 0,
      cacheCreationTokens: 0,
    });
    expect(screen.getByText("Cache 0")).toBeVisible();
    expect(screen.getByText("Total 0 tokens")).toBeVisible();
  });

  it.each([Number.NaN, Number.POSITIVE_INFINITY, -0.5, 1.5])(
    "does not display an invalid recorded hit rate %s",
    async (cacheHitRate) => {
      await mount({ ...example, cacheHitRate });
      expect(screen.queryByText(/Cache hit/)).toBeNull();
    },
  );

  it.each(Object.keys(resources))(
    "shows native total tokens with unknown breakdown in %s when breakdown is absent or all zero",
    async (language) => {
      for (const metrics of [
        { totalTokens: 740 },
        {
          totalTokens: 740,
          inputTokens: 0,
          outputTokens: 0,
          cacheReadTokens: 0,
          cacheCreationTokens: 0,
        },
      ]) {
        const { i18n, unmount } = await mount(metrics, language);
        const trigger = screen.getByRole("button", {
          name: i18n.t("sessionHistory.tokenUsage"),
        });
        expect(trigger).toHaveTextContent(
          i18n.t("sessionHistory.compactTotal", { amount: "740" }),
        );
        expect(trigger).not.toHaveTextContent(
          i18n.t("sessionHistory.compactCache", { amount: "0" }),
        );
        fireEvent.focus(trigger);
        const tip = await screen.findByRole("tooltip");
        expect(
          within(tip).getByText(
            i18n.t("sessionHistory.tokenCount", {
              amount: (740).toLocaleString(language),
            }),
          ),
        ).toBeInTheDocument();
        for (const key of [
          "inputTokensUnknown",
          "outputTokensUnknown",
          "cacheReadTokensUnknown",
          "cacheWriteTokensUnknown",
        ] as const) {
          expect(
            within(tip).getByText(i18n.t(`sessionHistory.${key}`)),
          ).toBeInTheDocument();
        }
        unmount();
      }
    },
  );

  it.each([9, 16, 291, 740])(
    "displays reported Codex total-only token count %s instead of hiding usage",
    async (totalTokens) => {
      await mount({ totalTokens }, "zh");
      expect(screen.getByRole("button")).toHaveTextContent(
        `总 Token ${totalTokens}`,
      );
    },
  );

  it("treats native totalTokens as recorded metrics in recordedTokenMetrics and rejects unsafe totalTokens", async () => {
    const totalOnly = { totalTokens: 740 };
    expect(recordedTokenMetrics(totalOnly, example)).toBe(totalOnly);
    for (const invalid of [
      { totalTokens: 0 },
      { totalTokens: -1 },
      { totalTokens: Number.NaN },
      { totalTokens: 1.5 },
    ]) {
      const { unmount } = await mount(invalid);
      expect(screen.queryByRole("group", { name: "Token usage" })).toBeNull();
      unmount();
    }
  });
});
