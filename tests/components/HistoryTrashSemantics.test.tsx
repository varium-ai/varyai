import { render, screen, fireEvent, within } from "@testing-library/react";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { expect, it, vi } from "vitest";
import { HistoryTrashView } from "@/components/sessions/HistoryTrash";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import ja from "@/i18n/locales/ja.json";
import zhTW from "@/i18n/locales/zh-TW.json";

it.each(
  (
    [
      ["en", en],
      ["zh", zh],
      ["ja", ja],
      ["zh-TW", zhTW],
    ] as const
  ).flatMap(([lng, locale]) =>
    (
      [
        "openclaw",
        "claude-desktop",
        "opencode",
        "hermes",
        "workbuddy",
        "workbuddy-ai",
        "qoder",
        "zcode",
      ] as const
    ).map((agent) => [lng, locale, agent] as const),
  ),
)(
  "uses clear-record confirmation for retained native history in %s (%s, %s)",
  async (lng, locale, agent) => {
    const i18n = createInstance();
    await i18n.init({ lng, resources: { [lng]: { translation: locale } } });
    const onPurge = vi.fn();
    const entry = {
      kind: "native" as const,
      reference: { agent, key: "synthetic" },
      title: "Synthetic retained conversation",
      project: null,
      deletedAt: 1,
      cleanupEffect: "varyOnly" as const,
    };
    render(
      <I18nextProvider i18n={i18n}>
        <HistoryTrashView
          entries={[entry]}
          busy={false}
          loading={false}
          error={null}
          onBack={vi.fn()}
          onRestore={vi.fn()}
          onPurge={onPurge}
          onRetry={vi.fn()}
        />
      </I18nextProvider>,
    );
    fireEvent.click(
      screen.getByRole("button", {
        name: locale.sessionHistory.cleanup.clearVary,
      }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(dialog).not.toHaveTextContent(/其中/);
    expect(dialog).not.toHaveTextContent(
      i18n.t("sessionHistory.cleanup.purgeConfirm", { count: 1 }),
    );
    expect(dialog).toHaveTextContent(
      i18n.t("sessionHistory.cleanup.clearVaryConfirm", { count: 1 }),
    );
    expect(dialog).toHaveTextContent(
      i18n.t("sessionHistory.cleanup.varyOnlyPurge", { count: 1 }),
    );
    expect(onPurge).not.toHaveBeenCalled();
    fireEvent.click(
      within(dialog).getByRole("button", {
        name: locale.sessionHistory.cleanup.clearVary,
      }),
    );
    expect(onPurge).toHaveBeenCalledWith([entry]);
  },
);

it.each([
  ["en", en],
  ["zh", zh],
  ["ja", ja],
  ["zh-TW", zhTW],
] as const)(
  "counts only native deletion targets in mixed confirmation in %s",
  async (lng, locale) => {
    const i18n = createInstance();
    await i18n.init({ lng, resources: { [lng]: { translation: locale } } });
    const entries = [
      {
        kind: "native" as const,
        reference: { agent: "pi" as const, key: "recycled" },
        title: "Synthetic recycled",
        project: null,
        deletedAt: 1,
        cleanupEffect: "nativeRecycle" as const,
      },
      {
        kind: "native" as const,
        reference: { agent: "zcode" as const, key: "retained" },
        title: "Synthetic retained",
        project: null,
        deletedAt: 2,
        cleanupEffect: "varyOnly" as const,
      },
      {
        kind: "gateway" as const,
        reference: { agent: "pi" as const, key: "gateway", updated: 1 },
        deletedAt: 3,
      },
    ];
    entries.push(
      {
        ...entries[0],
        reference: { agent: "pi", key: "recycled-two" },
      } as (typeof entries)[number],
      {
        ...entries[1],
        reference: { agent: "zcode", key: "retained-two" },
      } as (typeof entries)[number],
      {
        ...entries[1],
        reference: { agent: "zcode", key: "retained-three" },
      } as (typeof entries)[number],
    );
    const onPurge = vi.fn();
    render(
      <I18nextProvider i18n={i18n}>
        <HistoryTrashView
          entries={entries}
          busy={false}
          loading={false}
          error={null}
          onBack={vi.fn()}
          onRestore={vi.fn()}
          onPurge={onPurge}
          onRetry={vi.fn()}
        />
      </I18nextProvider>,
    );
    fireEvent.click(
      screen.getByRole("button", {
        name: locale.sessionHistory.cleanup.emptyBin,
      }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(dialog).not.toHaveTextContent(/其中/);
    expect(dialog).toHaveTextContent(
      i18n.t("sessionHistory.cleanup.purgeConfirm", { count: 2 }),
    );
    expect(dialog).not.toHaveTextContent(
      i18n.t("sessionHistory.cleanup.purgeConfirm", { count: 6 }),
    );
    expect(dialog).toHaveTextContent(
      i18n.t("sessionHistory.cleanup.varyOnlyPurge", { count: 3 }),
    );
    expect(dialog).toHaveTextContent(
      i18n.t("sessionHistory.cleanup.gatewaySelection", { count: 1 }),
    );
    expect(onPurge).not.toHaveBeenCalled();
    fireEvent.click(
      within(dialog).getByRole("button", {
        name: locale.sessionHistory.cleanup.purge,
      }),
    );
    expect(onPurge).toHaveBeenCalledWith(entries);
  },
);

it.each([
  ["en", en],
  ["zh", zh],
  ["ja", ja],
  ["zh-TW", zhTW],
] as const)(
  "uses clear-record confirmation for gateway-only selection in %s",
  async (lng, locale) => {
    const i18n = createInstance();
    await i18n.init({ lng, resources: { [lng]: { translation: locale } } });
    const entry = {
      kind: "gateway" as const,
      reference: { agent: "pi" as const, key: "gateway", updated: 1 },
      deletedAt: 1,
    };
    const onPurge = vi.fn();
    render(
      <I18nextProvider i18n={i18n}>
        <HistoryTrashView
          entries={[entry]}
          busy={false}
          loading={false}
          error={null}
          onBack={vi.fn()}
          onRestore={vi.fn()}
          onPurge={onPurge}
          onRetry={vi.fn()}
        />
      </I18nextProvider>,
    );
    fireEvent.click(
      screen.getByRole("button", {
        name: locale.sessionHistory.cleanup.clearVary,
      }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent(
      i18n.t("sessionHistory.cleanup.clearVaryConfirm", { count: 1 }),
    );
    expect(dialog).not.toHaveTextContent(
      i18n.t("sessionHistory.cleanup.purgeConfirm", { count: 1 }),
    );
    expect(dialog).toHaveTextContent(
      i18n.t("sessionHistory.cleanup.gatewaySelection", { count: 1 }),
    );
    fireEvent.click(
      within(dialog).getByRole("button", {
        name: locale.sessionHistory.cleanup.clearVary,
      }),
    );
    expect(onPurge).toHaveBeenCalledWith([entry]);
  },
);
