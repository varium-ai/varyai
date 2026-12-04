import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { securityApi } from "@/lib/api/security";
import { securityKeys } from "@/hooks/useSecurityAudit";
import { Switch } from "@/components/ui/switch";
export function GlobalSecurityToggle() {
  const { t } = useTranslation();
  const client = useQueryClient();
  const state = useQuery({
    queryKey: securityKeys.settings(),
    queryFn: securityApi.getSettings,
  });
  const [busy, setBusy] = useState(false);
  return (
    <div className="sc-audit-control">
      <label className="sc-audit-label">
        {t("homeAudit.label")}
        <Switch
          checked={state.data?.enabled ?? false}
          disabled={!state.data || state.isError || busy}
          onCheckedChange={(enabled) => {
            if (!state.data) return;
            setBusy(true);
            void securityApi
              .updateSettings({ ...state.data, enabled })
              .then(() =>
                client.invalidateQueries({ queryKey: securityKeys.settings() }),
              )
              .catch(() => toast.error(t("security.settingsUpdateFailed")))
              .finally(() => setBusy(false));
          }}
        />
      </label>
    </div>
  );
}
