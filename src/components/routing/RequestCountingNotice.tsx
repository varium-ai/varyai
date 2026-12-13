import { useTranslation } from "react-i18next";

export function RequestCountingNotice({
  scope = "gateway",
}: {
  scope?: "gateway" | "usage";
}) {
  const { t } = useTranslation();
  return (
    <div
      className="text-xs leading-relaxed text-muted-foreground"
      aria-label={t("requestCounting.title")}
    >
      <p>{t(`requestCounting.${scope}Hint`)}</p>
      {scope === "gateway" && (
        <>
          <p>{t("requestCounting.todayHint")}</p>
          <p>{t("requestCounting.upstreamHint")}</p>
        </>
      )}
    </div>
  );
}
