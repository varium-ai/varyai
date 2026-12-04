import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, Play } from "lucide-react";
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
  targetPicker?: ReactNode;
  confirmationKey?: string;
  targetCliAvailable?: boolean;
  targetHome?: string | null;
  project: string | null;
  command: string;
  copied?: boolean;
  copyPending?: boolean;
  copyError?: string;
  terminals: string[];
  terminal: string;
  desktopAvailable: boolean;
  disabled: boolean;
  switchUnavailable?: string;
  partial?: boolean;
  canResume: boolean;
  onTerminalChange: (id: string) => void;
  onAction: (action: ResumeAction, allowPartial?: boolean) => void;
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
  children,
}: {
  number: number;
  title: string;
  hint: string;
  onClick: () => void;
  disabled: boolean;
  badge?: string;
  control?: ReactNode;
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
  targetPicker,
  confirmationKey = other,
  targetCliAvailable = true,
  targetHome,
  project,
  command,
  copied,
  copyPending,
  copyError,
  terminals,
  terminal,
  desktopAvailable,
  disabled,
  switchUnavailable,
  partial = false,
  canResume,
  onTerminalChange,
  onAction,
  onInspect,
}: Props) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [handoff, setHandoff] = useState<string | null>(null);
  const [partialConsent, setPartialConsent] = useState(false);
  function run(action: ResumeAction) {
    setHandoff(null);
    setOpen(false);
    if (
      partial &&
      partialConsent &&
      (action === "handoffTerminal" || action === "handoffCopy")
    )
      onAction(action, true);
    else onAction(action);
  }
  const options = getTerminalOptions();
  function terminalLabel(id: string) {
    const option = options.find((o) => o.value === id);
    if (option) return t(option.labelKey);
    return id === "warp"
      ? "Warp"
      : id === "system"
        ? t("sessionHistory.methods.system")
        : id;
  }
  const confirming = handoff === confirmationKey;
  return (
    <Popover
      open={open && !disabled}
      onOpenChange={(value) => {
        setOpen(value);
        if (value) onInspect();
        else setHandoff(null);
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
        {confirming ? (
          <section className="history-handoff-actions">
            <h3>
              {other
                ? t("sessionHistory.switchAgent", { agent: other })
                : t("sessionHistory.switchOther")}
            </h3>
            {switchUnavailable ? (
              <p role="status">{switchUnavailable}</p>
            ) : (
              <>
                <p>
                  {t("sessionHistory.disclosure", {
                    agent: other,
                    home: targetHome,
                  })}
                </p>
                {partial && (
                  <label className="history-partial-consent">
                    <input
                      type="checkbox"
                      checked={partialConsent}
                      onChange={(event) =>
                        setPartialConsent(event.target.checked)
                      }
                    />
                    {t("sessionHistory.partialCopyConsent")}
                  </label>
                )}
                {!targetCliAvailable && (
                  <p>{t("sessionHistory.targetCopyOnly")}</p>
                )}
                {terminal && targetCliAvailable && (
                  <button
                    type="button"
                    className="history-primary"
                    disabled={partial && !partialConsent}
                    onClick={() => run("handoffTerminal")}
                  >
                    {t("sessionHistory.methods.convertOpen", {
                      agent: other,
                      terminal: terminalLabel(terminal),
                    })}
                  </button>
                )}
                <button
                  type="button"
                  className="history-control history-copy-command"
                  disabled={partial && !partialConsent}
                  onClick={() => run("handoffCopy")}
                >
                  {t("sessionHistory.methods.convertCopy")}
                </button>
              </>
            )}
            <button
              autoFocus
              type="button"
              className="history-control"
              onClick={() => setHandoff(null)}
            >
              {t("common.back")}
            </button>
          </section>
        ) : (
          <>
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
                      {terminals.map((id) => (
                        <option key={id} value={id}>
                          {terminalLabel(id)}
                        </option>
                      ))}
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
              <li className="history-resume-card">
                <div className="history-resume-row">
                  <h4>3. {t("sessionHistory.methods.copy")}</h4>
                  <button
                    type="button"
                    className="history-control history-copy-command"
                    disabled={!canResume || copyPending}
                    data-copied={copied}
                    aria-live="polite"
                    onClick={() => onAction("copy")}
                  >
                    {copied && <Check size={14} aria-hidden />}
                    {t(
                      copied
                        ? "sessionHistory.copied"
                        : "sessionHistory.copyCommand",
                    )}
                  </button>
                </div>
                <code>{command}</code>
                <p>{t("sessionHistory.methods.copyHint")}</p>
                {copyError && (
                  <p role="alert" className="history-notice" data-tone="error">
                    {copyError}
                  </p>
                )}
              </li>
              <ActionItem
                number={4}
                control={targetPicker}
                title={
                  other
                    ? t("sessionHistory.switchAgent", { agent: other })
                    : t("sessionHistory.switchOther")
                }
                hint={
                  switchUnavailable ?? t("sessionHistory.methods.switchHint")
                }
                disabled={false}
                onClick={() => {
                  setPartialConsent(false);
                  setHandoff(confirmationKey);
                }}
              />
            </ol>
          </>
        )}
      </PopoverContent>
    </Popover>
  );
}
