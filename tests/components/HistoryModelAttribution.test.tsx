import { fireEvent, render, screen } from "@testing-library/react";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { describe, expect, it } from "vitest";
import { HistorySource } from "@/components/sessions/HistorySource";
import {
  historyCardModel,
  historyModel,
} from "@/components/sessions/historyDisplay";
import type { HistoryRow } from "@/lib/api/sessions";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";

describe("history model attribution", () => {
  it("labels every model contributing to a session total without assigning the latest provider to all", async () => {
    const i18n = createInstance();
    await i18n.init({ lng: "en", resources: { en: { translation: en } } });
    const row = {
      model: "Fixture B",
      provider: "Supplier B",
      models: ["Fixture A · Supplier A", "Fixture B · Supplier B"],
      costUsd: "0.375",
    } as HistoryRow;
    render(
      <I18nextProvider i18n={i18n}>
        <HistorySource row={row} />
      </I18nextProvider>,
    );
    expect(screen.getByText(/Fixture A · Supplier A/)).toBeVisible();
    expect(screen.getByText(/Fixture B · Supplier B/)).toBeVisible();
    expect(historyModel(row).label).not.toContain("Supplier A · Supplier B");
    expect(row.costUsd).toBe("0.375");
  });

  it("keeps single-model labels and legacy rows compatible", () => {
    expect(historyModel({ model: "Fixture", provider: "Supplier" }).label).toBe(
      "Fixture · Supplier",
    );
    expect(
      historyModel(undefined, {
        model: "Gateway",
        provider: "Gateway supplier",
      }).label,
    ).toBe("Gateway · Gateway supplier");
  });

  it("does not attach an unrelated route provider to a recorded single model", () => {
    expect(
      historyModel(
        { models: ["Fixture A · Supplier A"] },
        { model: "Fixture B", provider: "Supplier B" },
      ),
    ).toEqual({ label: "Fixture A · Supplier A", provider: "Supplier A" });
  });

  it("keeps the recorded supplier on a single-model list", () => {
    expect(
      historyModel({
        model: "Fixture A",
        models: ["Fixture A · Supplier A"],
      }),
    ).toEqual({ label: "Fixture A · Supplier A", provider: "Supplier A" });
  });

  it("summarizes multi-model cards concisely and opens per-model cost breakdown on click in zh and en", async () => {
    for (const [
      lng,
      resources,
      expectedCard,
      expectedUnpriced,
      expectedStatus,
    ] of [
      ["zh", zh, "DeepSeek-V4.1-Flash 等 2 个模型", "未定价", "部分计价"],
      ["en", en, "DeepSeek-V4.1-Flash (+1 more)", "Unpriced", "Partial"],
    ] as const) {
      const i18n = createInstance();
      await i18n.init({
        lng,
        resources: { [lng]: { translation: resources } },
      });

      const row = {
        model: "DeepSeek-V4.1-Flash",
        models: ["DeepSeek-V4.1-Flash", "GPT-6.2 Sol"],
        costUsd: "26.56396",
        costStatus: "partial",
        modelCosts: [
          {
            model: "GPT-6.2 Sol",
            costUsd: "26.56396",
            costStatus: "complete",
          },
          {
            model: "DeepSeek-V4.1-Flash",
          },
        ],
      } as HistoryRow;

      expect(historyCardModel(i18n.t, row)).toEqual({
        text: expectedCard,
        title: "DeepSeek-V4.1-Flash / GPT-6.2 Sol",
        provider: "",
        modelCount: 2,
      });

      // Gateway-only observations with multiple models also use the multi-model summary.
      expect(
        historyCardModel(i18n.t, undefined, {
          model: "DeepSeek-V4.1-Flash",
          models: ["DeepSeek-V4.1-Flash", "GPT-6.2 Sol"],
        }).text,
      ).toBe(expectedCard);

      const { unmount } = render(
        <I18nextProvider i18n={i18n}>
          <HistorySource row={row} />
        </I18nextProvider>,
      );

      const trigger = screen.getByRole("button", {
        name: resources.sessionHistory.costBreakdownLabel,
      });
      expect(trigger).toHaveAttribute("data-cost-status", "partial");
      fireEvent.click(trigger);

      expect(screen.getAllByText("$26.56396").length).toBeGreaterThan(0);
      expect(screen.getAllByText(expectedUnpriced).length).toBeGreaterThan(0);
      expect(screen.getAllByText(expectedStatus).length).toBeGreaterThan(0);
      unmount();
    }
  });
});
