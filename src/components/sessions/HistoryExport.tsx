import { CopyButton } from "@/components/ui/copy-button";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { FileDown, X } from "lucide-react";
import { toast } from "sonner";
import { invoke } from "@tauri-apps/api/core";
import { AppDialog } from "@/components/ui/app-dialog";
import { Button } from "@/components/ui/button";
import type { HistoryRow } from "@/lib/api/sessions";
import { copyText } from "@/lib/clipboard";

interface Props {
  row: HistoryRow;
  revision: string;
  disabled: boolean;
}

const menu = "sessionHistory.exportMenu.";
const errors = new Set([
  "sessionHistory.changed",
  "sessionHistory.denied",
  "sessionHistory.duplicate",
  menu + "empty",
  menu + "mdRequired",
  menu + "incomplete",
  menu + "unsupported",
  menu + "tooLarge",
  menu + "redactionFailed",
]);

function exportError(cause: unknown) {
  if (cause === "sessionHistory.incomplete") return menu + "incomplete";
  return typeof cause === "string" && errors.has(cause)
    ? cause
    : menu + "failed";
}

export function HistoryExport({ row, revision, disabled }: Props) {
  const [open, setOpen] = useState(false);
  const { t } = useTranslation();
  const trigger = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    setOpen(false);
  }, [row.reference.key, row.reference.agent, revision, disabled]);
  return (
    <>
      <button
        type="button"
        className="history-control"
        disabled={disabled}
        ref={trigger}
        aria-haspopup="dialog"
        aria-expanded={open && !disabled}
        onClick={() => setOpen(true)}
      >
        <FileDown size={14} aria-hidden />
        {t(menu + "title")}
      </button>
      {open && !disabled && (
        <ExportDialog
          key={JSON.stringify([
            row.reference.agent,
            row.reference.key,
            revision,
          ])}
          reference={row.reference}
          revision={revision}
          close={() => {
            setOpen(false);
            trigger.current?.focus();
          }}
        />
      )}
    </>
  );
}

function ExportDialog({
  reference,
  revision,
  close,
}: {
  reference: HistoryRow["reference"];
  revision: string;
  close: () => void;
}) {
  const { t } = useTranslation();
  const [tools, setTools] = useState(false);
  const [pending, setPending] = useState(false);
  const [count, setCount] = useState<number | null>(null);
  const [previewError, setPreviewError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const group = useId();
  const { agent, key } = reference;
  useEffect(() => {
    let current = true;
    invoke<number>("preview_native_history_markdown", {
      reference: { agent, key },
      revision,
      includeTools: tools,
    }).then(
      (masked) => {
        if (current) setCount(masked);
      },
      (cause: unknown) => {
        if (current) setPreviewError(exportError(cause));
      },
    );
    return () => {
      current = false;
    };
  }, [agent, key, revision, tools, attempt]);
  const active = useRef(false);
  useLayoutEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  async function run(save: boolean) {
    if (pending || count === null) return;
    setPending(true);
    const args = { reference, revision, includeTools: tools };
    try {
      if (save) {
        const saved = await invoke<boolean>(
          "save_native_history_markdown",
          args,
        );
        if (active.current && saved) toast.success(t(menu + "saved"));
      } else {
        const text = await invoke<string>("native_history_markdown", args);
        if (!active.current) return;
        await copyText(text);
        if (active.current) toast.success(t(menu + "copied"));
      }
    } catch (cause) {
      if (active.current) toast.error(t(exportError(cause)));
      if (!save) throw cause;
    } finally {
      if (active.current) setPending(false);
    }
  }
  return (
    <AppDialog
      open
      onOpenChange={(next) => {
        if (!next) close();
      }}
      pending={pending}
      title={t(menu + "dialogTitle")}
      size="md"
      className="[&>.vary-dialog-header]:px-6 [&>.vary-dialog-body]:px-6 [&>.vary-dialog-body]:pb-1 [&>.vary-dialog-footer]:px-6 [&>.vary-dialog-footer>button]:h-9"
      style={{ maxWidth: "min(486px, calc(100vw - 24px))" }}
      footer={
        <>
          <Button
            asChild
            type="button"
            variant="outline"
            size="sm"
            disabled={pending || count === null}
          >
            <CopyButton
              copyKey={tools}
              onCopy={() => run(false)}
              disabled={pending || count === null}
            >
              {t(menu + "copy")}
            </CopyButton>
          </Button>
          <Button
            type="button"
            size="sm"
            disabled={pending || count === null}
            onClick={() => void run(true)}
          >
            {t(menu + "save")}
          </Button>
        </>
      }
    >
      <Button
        type="button"
        variant="ghost"
        size="icon"
        className="absolute right-3 top-3"
        aria-label={t("common.close")}
        disabled={pending}
        onClick={close}
      >
        <X aria-hidden />
      </Button>
      <fieldset
        disabled={pending}
        className="grid gap-3"
        aria-label={t(menu + "dialogTitle")}
      >
        {(["qa", "full"] as const).map((scope) => {
          const full = scope === "full";
          const selected = tools === full;
          const id = group + scope;
          return (
            <label
              key={scope}
              className={`grid cursor-pointer gap-2 rounded-lg border px-4 py-3 has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-ring ${selected ? "border-primary bg-accent ring-1 ring-inset ring-primary" : "border-border bg-background"}`}
            >
              <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
                <input
                  type="radio"
                  name={group}
                  checked={selected}
                  aria-labelledby={id}
                  aria-describedby={id + "-description"}
                  className="h-3.5 w-3.5 shrink-0 appearance-none rounded-full border border-current checked:border-primary checked:bg-primary forced-colors:appearance-auto"
                  onChange={() => {
                    setTools(full);
                    setCount(null);
                    setPreviewError("");
                  }}
                />
                <span
                  id={id}
                  className={`text-sm font-semibold ${selected ? "text-[hsl(var(--link-foreground))]" : "text-foreground"}`}
                >
                  {t(menu + scope)}
                </span>
                {!full && (
                  <span className="rounded-md bg-[hsl(var(--primary-fill))] px-2 py-1 text-xs font-medium text-white">
                    {t(menu + "recommended")}
                  </span>
                )}
              </span>
              <span
                id={id + "-description"}
                className="text-xs leading-relaxed text-muted-foreground"
              >
                {t(menu + scope + "Description")}
              </span>
              {selected && !previewError && (
                <span
                  role="status"
                  className={`w-fit rounded-md px-2 py-1 text-xs ${count === null ? "text-muted-foreground" : "bg-[var(--success-surface)] text-[var(--success)]"}`}
                >
                  {count === null
                    ? t(menu + "checking")
                    : count === 0
                      ? t(menu + "noMatches")
                      : t(menu + "masked", { count })}
                </span>
              )}
            </label>
          );
        })}
      </fieldset>
      {previewError && (
        <div className="mt-3 flex items-center gap-2">
          <p className="text-sm text-destructive" role="alert">
            {t(previewError)}
          </p>
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => {
              setPreviewError("");
              setAttempt((value) => value + 1);
            }}
          >
            {t("common.retry")}
          </Button>
        </div>
      )}
    </AppDialog>
  );
}
