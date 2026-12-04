import { useTranslation } from "react-i18next";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { HistoryAgent } from "@/lib/api/sessions";
import { HistoryAgentIcon } from "./HistoryAgentIcon";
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
          return (
            <SelectItem
              key={agent ?? "all"}
              value={agent ?? "all"}
              textValue={label}
            >
              <span className="history-agent-label inline-flex max-w-full items-center gap-2 align-middle">
                <HistoryAgentIcon agent={agent} />
                <span className="truncate">{label}</span>
              </span>
            </SelectItem>
          );
        })}
      </SelectContent>
    </Select>
  );
}
