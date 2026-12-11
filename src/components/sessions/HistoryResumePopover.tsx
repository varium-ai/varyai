import { CopyButton } from "@/components/ui/copy-button";
import { useEffect, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, LoaderCircle, Play } from "lucide-react";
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
  onAction: (action: ResumeAction) => void | Promise<unknown>;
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
  const [pending, setPending] = useState<ResumeAction | null>(null);
  const [handoffCopied, setHandoffCopied] = useState(0);
  useEffect(() => {
    setHandoffCopied(0);
  }, [confirmationKey, command]);
  useEffect(() => {
    if (!handoffCopied) return;
    const timer = setTimeout(() => setHandoffCopied(0), 2000);
    return () => clearTimeout(timer);
  }, [handoffCopied]);
  async function run(action: ResumeAction) {
    if (disabled || pending) return;
    if (action === "handoffTerminal" || action === "handoffCopy") {
      setPending(action);
      try {
        await onAction(action);
      } catch {
        // The mutation reports the creation error. Keep the confirmation open for retry.
        return;
      } finally {
        setPending(null);
      }
    } else {
      onAction(action);
    }
    setHandoff(null);
    setOpen(false);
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
  const confirming = pending !== null || handoff === confirmationKey;
  return (
    <Popover
      open={open && (!disabled || pending !== null)}
      onOpenChange={(value) => {
        if (pending) return;
        setOpen(value);
        if (value) onInspect();
        else setHandoff(null);
      }}
    >
      <PopoverTrigger asChild>
        <button className="history-primary" disabled={disabled}>
          {handoffCopied ? (
            <Check size={14} className="text-[var(--success)]" aria-hidden />
          ) : (
            <Play size={13} fill="currentColor" />
          )}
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
                {partial && <p>{t("sessionHistory.partialCopyNotice")}</p>}
                {!targetCliAvailable && (
                  <p>{t("sessionHistory.targetCopyOnly")}</p>
                )}
                {terminal && targetCliAvailable && (
                  <button
                    type="button"
                    className="history-primary"
                    disabled={pending !== null}
                    aria-busy={pending === "handoffTerminal"}
                    onClick={() => run("handoffTerminal")}
                  >
                    {pending === "handoffTerminal" && (
                      <LoaderCircle
                        size={14}
                        className="motion-safe:animate-spin"
                        aria-hidden
                      />
                    )}
                    {t("sessionHistory.methods.convertOpen", {
                      agent: other,
                      terminal: terminalLabel(terminal),
                    })}
                  </button>
                )}
                <CopyButton
                  className="history-control history-copy-command"
                  copyKey={confirmationKey}
                  disabled={pending !== null}
                  onCopy={async () => {
                    setPending("handoffCopy");
                    try {
                      await onAction("handoffCopy");
                      setHandoffCopied((sequence) => sequence + 1);
                      setHandoff(null);
                      setOpen(false);
                    } finally {
                      setPending(null);
                    }
                  }}
                >
                  {t("sessionHistory.methods.convertCopy")}
                </CopyButton>
              </>
            )}
            <button
              autoFocus
              type="button"
              className="history-control"
              disabled={pending !== null}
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
                    onClick={() => {
                      void Promise.resolve(onAction("copy")).catch(() => {});
                    }}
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
                onClick={() => setHandoff(confirmationKey)}
              />
            </ol>
          </>
        )}
      </PopoverContent>
    </Popover>
  );
}
