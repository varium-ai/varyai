import { LayoutGrid } from "lucide-react";
import ompLogo from "@/assets/agents/oh-my-pi.svg";
import { APP_ICON_MAP } from "@/config/appConfig";
import type { HistoryAgent } from "@/lib/api/sessions";

export function HistoryAgentIcon({
  agent,
  title,
}: {
  agent: HistoryAgent | null;
  title?: string;
}) {
  const logo = !agent ? (
    <LayoutGrid size={14} />
  ) : agent === "omp" ? (
    <img src={ompLogo} width={14} height={14} alt="" />
  ) : (
    APP_ICON_MAP[agent === "grok" ? "grokbuild" : agent].icon
  );
  return (
    <span
      className="history-agent-icon inline-flex shrink-0 items-center justify-center"
      aria-hidden="true"
      title={title}
    >
      {logo}
    </span>
  );
}
