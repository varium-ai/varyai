import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { NativeHistoryBrowser } from "./NativeHistoryBrowser";
import { useState } from "react";
import { historyAccessApi, type HistoryAgent } from "@/lib/api/sessions";

const accessKey = ["session-history-access"] as const;

export function HistoryAccessPage() {
  const { t } = useTranslation();
  const client = useQueryClient();
  const [permissionsOpen, setPermissionsOpen] = useState<boolean | null>(null);
  const access = useQuery({
    queryKey: accessKey,
    queryFn: historyAccessApi.list,
    gcTime: 0,
    retry: false,
  });
  const change = useMutation({
    onMutate: async () => {
      for (const key of ["native-history", "native-history-detail"]) {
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
    <section className="space-y-5 p-6">
      <header className="flex items-center justify-between gap-2">
        <h1 className="vary-page-title">{t("workspaceNav.sessions")}</h1>
        <Button
          variant="outline"
          size="sm"
          aria-expanded={
            permissionsOpen ?? !access.data?.some((s) => s.granted)
          }
          onClick={() =>
            setPermissionsOpen(
              !(permissionsOpen ?? !access.data?.some((s) => s.granted)),
            )
          }
        >
          {t("sessionHistory.permissions")}
        </Button>
      </header>
      {!change.isPending && !access.isError && access.data && (
        <NativeHistoryBrowser
          key={access.data.map((s) => `${s.scope}:${s.granted}`).join(";")}
          stores={access.data}
        />
      )}
      {(permissionsOpen ?? !access.data?.some((s) => s.granted)) && (
        <div className="max-w-3xl space-y-3">
          <h2 className="text-sm font-semibold">
            {t("sessionHistory.permissions")}
          </h2>
          <p className="text-sm text-muted-foreground">
            {t("sessionHistory.explanation")}
          </p>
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
              const label = store.agent === "codex" ? "Codex" : "Claude Code";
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
      )}
    </section>
  );
}
