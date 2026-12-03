import { LayoutGrid } from "lucide-react";
import { useTranslation } from "react-i18next";
import ompLogo from "@/assets/agents/oh-my-pi.svg";
import { APP_ICON_MAP } from "@/config/appConfig";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { HistoryAgent } from "@/lib/api/sessions";
import { agentName } from "./historyDisplay";

export function HistoryAgentFilter({
  agents,
  disabled,
  value,
  onChange,
}: {
  agents: HistoryAgent[];
  disabled: boolean;
  value: HistoryAgent | null;
  onChange: (agent: HistoryAgent | null) => void;
}) {
  const { t } = useTranslation();
  return (
    <Select
      disabled={disabled}
      value={value ?? "all"}
      onValueChange={(id) =>
        onChange(agents.find((agent) => agent === id) ?? null)
      }
    >
      <SelectTrigger
        className="mt-1.5"
        aria-label={t("sessionHistory.filterAgents")}
      >
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {[null, ...agents].map((agent) => {
          const label = agent
            ? agentName(t, agent)
            : t("sessionHistory.allAgents");
          const icon = !agent ? (
            <LayoutGrid size={14} />
          ) : agent === "omp" ? (
            <img src={ompLogo} width={14} height={14} alt="" />
          ) : (
            APP_ICON_MAP[agent === "grok" ? "grokbuild" : agent].icon
          );
          return (
            <SelectItem
              key={agent ?? "all"}
              value={agent ?? "all"}
              textValue={label}
            >
              <span className="history-agent-label inline-flex max-w-full items-center gap-2 align-middle">
                <span aria-hidden="true" className="inline-flex shrink-0">
                  {icon}
                </span>
                <span className="truncate">{label}</span>
              </span>
            </SelectItem>
          );
        })}
      </SelectContent>
    </Select>
  );
}
