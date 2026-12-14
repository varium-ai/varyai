import { useTranslation } from "react-i18next";
import { HistoryHighlight } from "./HistoryHighlight";

export function HistoryRuntimeEvent({
  role,
  text,
  term,
}: {
  role: "error" | "system";
  text: string;
  term?: string;
}) {
  const { t } = useTranslation();
  return (
    <div
      role="note"
      className="my-2 rounded-md border border-border px-3 py-2 text-sm"
    >
      <strong className={role === "error" ? "text-destructive" : undefined}>
        {t(role === "error" ? "common.error" : "sessionManager.roleSystem")}
      </strong>
      <pre className="mt-1 whitespace-pre-wrap break-words font-inherit">
        <HistoryHighlight text={text} term={term} />
      </pre>
    </div>
  );
}
