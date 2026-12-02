import { useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Copy, Download, FileDown, X } from "lucide-react";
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
  "sessionHistory.incomplete",
  "sessionHistory.duplicate",
  menu + "empty",
  menu + "mdRequired",
]);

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
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  const active = useRef(false);
  useLayoutEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  async function run(save: boolean) {
    if (pending) return;
    setPending(true);
    setError("");
    setStatus("");
    const args = { reference, revision, includeTools: tools };
    try {
      if (save) {
        const saved = await invoke<boolean>(
          "save_native_history_markdown",
          args,
        );
        if (active.current && saved) setStatus(menu + "saved");
      } else {
        const text = await invoke<string>("native_history_markdown", args);
        if (!active.current) return;
        await copyText(text);
        if (active.current) setStatus(menu + "copied");
      }
    } catch (cause) {
      if (active.current)
        setError(
          typeof cause === "string" && errors.has(cause)
            ? cause
            : menu + "failed",
        );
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
      title={t(menu + "title")}
      description={t(menu + "description")}
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={pending}
            onClick={() => void run(false)}
          >
            <Copy size={14} aria-hidden />
            {t(menu + "copy")}
          </Button>
          <Button
            type="button"
            size="sm"
            disabled={pending}
            onClick={() => void run(true)}
          >
            <Download size={14} aria-hidden />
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
      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          checked={tools}
          disabled={pending}
          onChange={(e) => {
            setTools(e.target.checked);
            setStatus("");
            setError("");
          }}
        />
        {t(menu + "tools")}
      </label>
      {error && (
        <p className="mt-3 text-sm text-destructive" role="alert">
          {t(error)}
        </p>
      )}
      {status && (
        <p className="mt-3 text-sm text-muted-foreground" role="status">
          {t(status)}
        </p>
      )}
    </AppDialog>
  );
}
