import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { MANAGED_APP_IDS } from "@/config/appConfig";
import { proxyApi } from "@/lib/api/proxy";
import { compareAgentNames } from "./historyDisplay";

export function useInstalledHistoryAgents() {
  const { t, i18n } = useTranslation();
  return useQuery({
    queryKey: ["agent-installations", "history"],
    queryFn: proxyApi.getHistoryAgentInstallations,
    retry: false,
    select: (installed) =>
      [
        ...MANAGED_APP_IDS.filter((id) => id !== "glm" && id !== "bosagent"),
        "omp" as const,
      ]
        .filter((id) => installed[id] === true)
        .map((id) => (id === "grokbuild" ? ("grok" as const) : id))
        .sort((a, b) => compareAgentNames(t, i18n.language, a, b)),
  });
}
