import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, Play } from "lucide-react";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover";
import { getTerminalOptions } from "@/components/settings/TerminalSettings";
import { basename } from "./historyDisplay";

export type ResumeAction =
  | "terminal"
  | "original"
  | "copy"
  | "handoffCopy"
  | "handoffTerminal";

interface Props {
  agent: string;
  other: string;
  targetHome?: string | null;
  project: string | null;
  command: string;
  terminals: string[];
  terminal: string;
  desktopAvailable: boolean;
  disabled: boolean;
  canSwitch: boolean;
  canResume: boolean;
  onTerminalChange: (id: string) => void;
  onAction: (action: ResumeAction) => void;
  onInspect: () => void;
}

function ActionItem({
  number,
  title,
  hint,
  onClick,
  disabled,
  badge,
  control,
  expanded,
  children,
}: {
  number: number;
  title: string;
  hint: string;
  onClick: () => void;
  disabled: boolean;
  badge?: string;
  control?: ReactNode;
  expanded?: boolean;
  children?: ReactNode;
}) {
  return (
    <li className="history-resume-card">
      <div className="history-resume-row">
        <h4 className="history-resume-terminal-title">
          <button
            type="button"
            disabled={disabled}
            onClick={onClick}
            aria-label={title}
            aria-expanded={expanded}
            className="history-item-button"
          >
            {number}. {title}
          </button>
          {badge && <span className="history-resume-tag">{badge}</span>}
        </h4>
        {control}
      </div>
      <p>{hint}</p>
      {children}
    </li>
  );
}

export function HistoryResumePopover({
  agent,
  other,
  targetHome,
  project,
  command,
  terminals,
  terminal,
  desktopAvailable,
  disabled,
  canSwitch,
  canResume,
  onTerminalChange,
  onAction,
  onInspect,
}: Props) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [handoff, setHandoff] = useState(false);
  function run(action: ResumeAction) {
    setHandoff(false);
    setOpen(false);
    onAction(action);
  }
  const options = getTerminalOptions();
  return (
    <Popover
      open={open && !disabled}
      onOpenChange={(value) => {
        setOpen(value);
        if (value) onInspect();
        else setHandoff(false);
      }}
    >
      <PopoverTrigger asChild>
        <button className="history-primary" disabled={disabled}>
          <Play size={13} fill="currentColor" />
          {t("sessionHistory.continue")}
          <ChevronDown size={12} />
        </button>
      </PopoverTrigger>
      <PopoverContent
        align="end"
        side="bottom"
        sideOffset={6}
        collisionPadding={12}
        className="history-resume-panel"
        aria-label={t("sessionHistory.methods.title")}
      >
        <header>
          <h3>{t("sessionHistory.methods.title")}</h3>
          <p>
            {agent}
            {project && ` · ${basename(project)}`}
            {canResume && ` · ${t("sessionHistory.methods.recognized")}`}
          </p>
        </header>
        <ol className="history-resume-items">
          <ActionItem
            number={1}
            title={t("sessionHistory.methods.terminal")}
            disabled={!terminal || !canResume}
            onClick={() => run("terminal")}
            badge={
              terminal && canResume
                ? t("sessionHistory.methods.recommended")
                : undefined
            }
            hint={
              !terminal
                ? t("sessionHistory.methods.noTerminal")
                : project
                  ? t("sessionHistory.methods.openProject", { project })
                  : t("sessionHistory.projectMissing")
            }
            control={
              terminals.length > 0 && (
                <select
                  aria-label={t("settings.terminal.title")}
                  value={terminal}
                  disabled={!canResume}
                  onChange={(e) => onTerminalChange(e.target.value)}
                >
                  {terminals.map((id) => {
                    const label = options.find(
                      (option) => option.value === id,
                    )?.labelKey;
                    return (
                      <option key={id} value={id}>
                        {id === "warp"
                          ? "Warp"
                          : label
                            ? t(label)
                            : id === "system"
                              ? t("sessionHistory.methods.system")
                              : id}
                      </option>
                    );
                  })}
                </select>
              )
            }
          />
          <ActionItem
            number={2}
            title={t(
              desktopAvailable
                ? "sessionHistory.methods.originalApp"
                : "sessionHistory.methods.originalCli",
              { agent },
            )}
            hint={t(
              desktopAvailable
                ? "sessionHistory.methods.appHint"
                : "sessionHistory.methods.cliHint",
              { agent },
            )}
            disabled={!desktopAvailable && (!terminal || !canResume)}
            onClick={() => run("original")}
          />
          <ActionItem
            number={3}
            title={t("sessionHistory.methods.copy")}
            hint={t("sessionHistory.methods.copyHint")}
            disabled={!canResume}
            onClick={() => run("copy")}
          >
            <code>{command}</code>
          </ActionItem>
          <ActionItem
            number={4}
            title={t("sessionHistory.switchAgent", { agent: other })}
            hint={t("sessionHistory.methods.switchHint", { agent: other })}
            disabled={!canSwitch}
            expanded={handoff && canSwitch}
            onClick={() => setHandoff(!handoff)}
          >
            {handoff && canSwitch && (
              <div className="history-handoff-actions">
                <p>
                  {t("sessionHistory.disclosure", {
                    agent: other,
                    home: targetHome,
                  })}
                </p>
                <button
                  type="button"
                  className="history-control"
                  onClick={() => run("handoffCopy")}
                >
                  {t("sessionHistory.methods.convertCopy")}
                </button>
                {terminal && (
                  <button
                    type="button"
                    className="history-primary"
                    onClick={() => run("handoffTerminal")}
                  >
                    {t("sessionHistory.methods.convertOpen")}
                  </button>
                )}
              </div>
            )}
          </ActionItem>
          <li className="history-resume-card history-resume-fallback">
            <div className="history-resume-row">
              <h4>5. {t("sessionHistory.methods.fallback")}</h4>
              <span className="history-resume-label">
                {t("sessionHistory.methods.manual")}
              </span>
            </div>
            <p>{t("sessionHistory.methods.fallbackHint")}</p>
          </li>
        </ol>
      </PopoverContent>
    </Popover>
  );
}
