import type { TFunction } from "i18next";
import { getAppLabel } from "@/config/appConfig";
import type {
  HistoryAgent,
  HistoryRef,
  HistoryRow,
  HistoryRoute,
} from "@/lib/api/sessions";

export function agentName(t: TFunction, agent: HistoryAgent) {
  if (agent === "omp") return "oh-my-pi";
  if (agent === "claude") return "Claude Code";
  const app = agent === "grok" ? "grokbuild" : agent;
  return t(`apps.${app}`, { defaultValue: getAppLabel(app) });
}

export function historyModelList(
  row?: Pick<HistoryRow, "model" | "provider" | "models">,
  route?: HistoryRoute | null,
) {
  const rowModels = row?.models?.filter(Boolean) ?? [];
  const routeModels = route?.models?.filter(Boolean) ?? [];
  return [...new Set(rowModels.length > 0 ? rowModels : routeModels)];
}

export function historyModel(
  row?: Pick<HistoryRow, "model" | "provider" | "models">,
  route?: HistoryRoute | null,
) {
  const models = historyModelList(row, route);
  if (models.length > 1) {
    return { label: models.join(" / "), provider: "" };
  }
  const name = models[0] || row?.model || route?.model || "";
  const recordedProvider =
    row?.provider ||
    ((!name || name === route?.model) && route?.provider) ||
    "";
  const delimiter = " · ";
  const suffix = name.lastIndexOf(delimiter);
  const provider =
    (suffix > 0 ? name.slice(suffix + delimiter.length) : "") ||
    recordedProvider;
  const label =
    name && provider && !name.endsWith(delimiter + provider)
      ? name + delimiter + provider
      : name;
  return { label, provider };
}

export function historyCardModel(
  t: TFunction,
  row?: Pick<HistoryRow, "model" | "provider" | "models">,
  route?: HistoryRoute | null,
) {
  const resolved = historyModel(row, route);
  const models = historyModelList(row, route);
  if (models.length > 1) {
    return {
      text: t("sessionHistory.multiModelSummary", {
        model: models[0],
        count: models.length,
        otherCount: models.length - 1,
      }),
      title: resolved.label,
      provider: "",
      modelCount: models.length,
    };
  }
  return {
    text: resolved.label,
    title: resolved.label,
    provider: resolved.provider,
    modelCount: resolved.label ? 1 : 0,
  };
}

export function compareAgentNames(
  t: TFunction,
  locale: string,
  a: HistoryAgent,
  b: HistoryAgent,
) {
  return agentName(t, a).localeCompare(agentName(t, b), locale, {
    sensitivity: "base",
    numeric: true,
  });
}

export function historyKey({ agent, key }: HistoryRef) {
  return `${agent}:${key}`;
}

export function historyTitle(t: TFunction, row: HistoryRow) {
  const title = row.title?.trim();
  return title &&
    !(
      title.toLowerCase() === row.nativeId.toLowerCase() &&
      /^[0-9a-f-]{16,}$/i.test(title)
    )
    ? title
    : t("sessionHistory.untitled");
}
export const basename = (path: string) =>
  path.split(/[\\/]/).filter(Boolean).at(-1) || path;
const historyErrors = new Set([
  "sessionHistory.bodyNativeDisconnected",
  "sessionHistory.changed",
  "sessionHistory.cliMissing",
  "sessionHistory.copyCommandFailed",
  "sessionHistory.denied",
  "sessionHistory.duplicate",
  "sessionHistory.doubaoAccountUnavailable",
  "sessionHistory.doubaoAccountMismatch",
  "sessionHistory.noReadableMessages",
  "sessionHistory.error",
  "sessionHistory.gatewayActive",
  "sessionHistory.incomplete",
  "sessionHistory.limit",
  "sessionHistory.openCodeBusy",
  "sessionHistory.openCodeLauncherUnsupported",
  "sessionHistory.openCodeModelRequired",
  "sessionHistory.openCodeVersionUnsupported",
  "sessionHistory.originalUnavailable",
  "sessionHistory.projectMissing",
  "sessionHistory.providerChanged",
  "sessionHistory.readOnly",
  "sessionHistory.nativeActive",
  "sessionHistory.nativeUnavailable",
  "sessionHistory.qoderNativeUnavailable",
  "sessionHistory.qoderLegacyTrash",
  "sessionHistory.workbuddyNativeUnavailable",
  "sessionHistory.workbuddyLegacyTrash",
  "sessionHistory.readFailed",
  "sessionHistory.terminalUnavailable",
]);
const bodyReasons = new Set([
  "sessionHistory.denied",
  "sessionHistory.readFailed",
  "sessionHistory.bodySourceMissing",
  "sessionHistory.bodyNoConversation",
  "sessionHistory.bodyNotRecorded",
  "sessionHistory.bodyNativeDisconnected",
  "sessionHistory.doubaoNoLocalTranscript",
]);
export function historyBodyReason(reason: unknown) {
  return typeof reason === "string" && bodyReasons.has(reason)
    ? reason
    : undefined;
}
export function historyError(error: unknown) {
  return typeof error === "string" && historyErrors.has(error)
    ? error
    : "sessionHistory.readFailed";
}
