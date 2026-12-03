import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { agentName } from "./historyDisplay";
import { NativeHistoryBrowser } from "./NativeHistoryBrowser";
import { useState } from "react";
import { AppDialog } from "@/components/ui/app-dialog";
import "./native-history.css";
import { historyAccessApi, type HistoryAgent } from "@/lib/api/sessions";

const accessKey = ["session-history-access"] as const;

export function HistoryAccessPage() {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [permissionsOpen, setPermissionsOpen] = useState(false);
  const access = useQuery({
    queryKey: accessKey,
    queryFn: historyAccessApi.list,
    gcTime: 0,
    retry: false,
  });
  const change = useMutation({
    onMutate: async () => {
      for (const key of [
        "native-history",
        "native-history-detail",
        "native-history-trash",
        "native-history-command",
      ]) {
        await client.cancelQueries({ queryKey: [key] });
        client.removeQueries({ queryKey: [key] });
      }
    },
    mutationFn: ({
      agent,
      scope,
    }: {
      agent: HistoryAgent;
      scope: string | null;
    }) => historyAccessApi.set(agent, scope),
    onSettled: () => client.invalidateQueries({ queryKey: accessKey }),
  });

  return (
    <section className="history-workspace">
      <NativeHistoryBrowser
        key={`${change.isPending}:${access.isError}:${access.data?.map((s) => `${s.agent}:${s.scope}:${s.granted}`).join(";")}`}
        stores={change.isPending || access.isError ? [] : (access.data ?? [])}
        onPermissions={() => setPermissionsOpen(true)}
        accessStatus={
          access.isError
            ? "error"
            : access.isPending || change.isPending
              ? "loading"
              : "ready"
        }
      />
      <AppDialog
        open={permissionsOpen}
        onOpenChange={setPermissionsOpen}
        title={t("sessionHistory.permissions")}
        description={t("sessionHistory.explanation")}
        size="md"
        pending={change.isPending}
      >
        <div className="space-y-3">
          {access.isPending && <p role="status">{t("common.loading")}</p>}
          {(access.isError || change.isError) && (
            <div role="alert" className="flex items-center gap-3 text-sm">
              {t("sessionHistory.error")}
              <Button
                variant="outline"
                onClick={() => {
                  change.reset();
                  void access.refetch();
                }}
              >
                {t("common.retry")}
              </Button>
            </div>
          )}
          {!access.isError &&
            access.data?.map((store) => {
              const label = agentName(t, store.agent);
              return (
                <div
                  key={store.agent}
                  role="group"
                  aria-label={label}
                  className="flex items-center justify-between gap-4 rounded-md border border-border bg-card px-4 py-3"
                >
                  <div className="min-w-0 space-y-1">
                    <h3 className="text-sm font-medium">{label}</h3>
                    <p className="break-all text-xs text-muted-foreground">
                      {store.home ?? t("sessionHistory.unavailable")}
                    </p>
                    {store.hasSavedGrant && !store.granted && (
                      <p className="text-xs text-muted-foreground">
                        {t("sessionHistory.previous")}
                      </p>
                    )}
                  </div>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={
                      change.isPending || (!store.scope && !store.hasSavedGrant)
                    }
                    onClick={() => {
                      setPermissionsOpen(true);
                      change.mutate({
                        agent: store.agent,
                        scope: store.hasSavedGrant ? null : store.scope,
                      });
                    }}
                  >
                    {t(
                      store.hasSavedGrant
                        ? "sessionHistory.revoke"
                        : "sessionHistory.allow",
                    )}
                  </Button>
                </div>
              );
            })}
        </div>
      </AppDialog>
    </section>
  );
}
