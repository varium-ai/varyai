import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Switch } from "@/components/ui/switch";
import { Button } from "@/components/ui/button";
import { useInstalledHistoryAgents } from "./useInstalledHistoryAgents";
import { agentName } from "./historyDisplay";
import { NativeHistoryBrowser } from "./NativeHistoryBrowser";
import { useState } from "react";
import { AppDialog } from "@/components/ui/app-dialog";
import "./native-history.css";
import {
  historyAccessApi,
  nativeHistoryApi,
  type HistoryAccess,
  type HistoryAgent,
} from "@/lib/api/sessions";

const accessKey = ["session-history-access"] as const;

function DetectedCount({ store }: { store: HistoryAccess }) {
  const { t } = useTranslation();
  // Observe the existing list query without starting a second scan.
  const page = useQuery({
    queryKey: ["native-history", store.agent, store.scope, 0],
    queryFn: () => nativeHistoryApi.list(store.agent, 0),
    enabled: false,
  });
  if (page.isError) return <>{t("sessionHistory.readFailed")}</>;
  if (!page.data) return <>{t("common.loading")}</>;
  const count = page.data.rows.length;
  return (
    <>
      {t("sessionHistory.localAccess.detected", {
        number:
          page.data.partial || page.data.next !== null ? `${count}+` : count,
      })}
    </>
  );
}

type PermissionChange =
  | { agent: HistoryAgent; scope: string | null }
  | { mode: "on" | "off" | "restore" };

export function HistoryAccessPage() {
  const { t } = useTranslation();
  const installations = useInstalledHistoryAgents();
  const client = useQueryClient();
  const [permissionAgent, setPermissionAgent] = useState<HistoryAgent>();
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
    mutationFn: (input: PermissionChange) =>
      "mode" in input
        ? historyAccessApi.setGlobal(input.mode)
        : historyAccessApi.set(input.agent, input.scope),
    onSettled: () => client.invalidateQueries({ queryKey: accessKey }),
  });

  const enabled = access.data?.[0]?.globalEnabled ?? true;
  const permissionStores = (installations.data ?? []).flatMap((id) => {
    const store = access.data?.find((s) => s.agent === id);
    return store && (!permissionAgent || permissionAgent === id) ? [store] : [];
  });
  const locked = !access.data?.length || access.isError || change.isPending;
  return (
    <section className="history-workspace">
      <NativeHistoryBrowser
        scopeKey={`${change.isPending}:${access.isError}:${access.data?.map((s) => `${s.agent}:${s.scope}:${s.granted}`).join(";")}`}
        stores={change.isPending || access.isError ? [] : (access.data ?? [])}
        onPermissions={(agent) => {
          setPermissionAgent(agent);
          setPermissionsOpen(true);
        }}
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
        title={t("sessionHistory.localAccess.title")}
        description={t("sessionHistory.explanation")}
        size="lg"
        footer={
          <>
            <span className="mr-auto text-xs text-muted-foreground">
              {t("sessionHistory.localAccess.footer")}
            </span>
            <Button
              variant="outline"
              disabled={locked}
              onClick={() => change.mutate({ mode: "restore" })}
            >
              {t("sessionHistory.localAccess.restore")}
            </Button>
            <Button
              disabled={change.isPending}
              onClick={() => setPermissionsOpen(false)}
            >
              {t("common.done")}
            </Button>
          </>
        }
        pending={change.isPending}
      >
        <div className="space-y-3">
          {(access.isPending || installations.isPending) && (
            <p role="status">{t("common.loading")}</p>
          )}
          {(access.isError || installations.isError || change.isError) && (
            <div role="alert" className="flex items-center gap-3 text-sm">
              {t("sessionHistory.error")}
              <Button
                variant="outline"
                onClick={() => {
                  change.reset();
                  void access.refetch();
                  if (installations.isError) void installations.refetch();
                }}
              >
                {t("common.retry")}
              </Button>
            </div>
          )}
          {!access.isError && access.data && (
            <>
              <div className="flex items-center justify-between gap-4 rounded-lg border border-brand/60 bg-brand/10 p-4">
                <div>
                  <h3 className="text-sm font-semibold">
                    {t("sessionHistory.localAccess.master")}
                  </h3>
                  <p className="mt-1 text-xs text-muted-foreground">
                    {t("sessionHistory.localAccess.pauseHint")}
                  </p>
                </div>
                <Switch
                  aria-label={t("sessionHistory.localAccess.master")}
                  checked={enabled}
                  disabled={locked}
                  onCheckedChange={(on) =>
                    change.mutate({ mode: on ? "on" : "off" })
                  }
                />
              </div>
              <div className="max-h-[42vh] space-y-2 overflow-y-auto">
                {permissionStores.map((store) => {
                  const label = agentName(t, store.agent);
                  const stale =
                    enabled && store.hasSavedGrant && !store.granted;
                  return (
                    <div
                      key={store.agent}
                      role="group"
                      aria-label={label}
                      title={store.home ?? undefined}
                      data-reading-off={
                        enabled && store.scope && !store.granted
                          ? true
                          : undefined
                      }
                      className="group data-[reading-off=true]:bg-muted flex items-center gap-3 rounded-lg border border-border bg-muted/50 px-3 py-3"
                    >
                      <span
                        aria-hidden="true"
                        className="grid size-8 shrink-0 place-items-center rounded-md border border-border bg-card text-sm font-medium text-brand"
                      >
                        {store.agent === "codex" ? "X" : label.charAt(0)}
                      </span>
                      <div className="min-w-0 flex-1">
                        <h3 className="text-sm font-medium">{label}</h3>
                        <p className="mt-0.5 text-xs text-muted-foreground group-data-[reading-off=true]:text-amber-700 dark:group-data-[reading-off=true]:text-amber-400">
                          {store.granted ? (
                            <DetectedCount store={store} />
                          ) : (
                            t(
                              !enabled
                                ? "sessionHistory.localAccess.paused"
                                : !store.scope
                                  ? "sessionHistory.unavailable"
                                  : stale
                                    ? "sessionHistory.previous"
                                    : "sessionHistory.localAccess.off",
                            )
                          )}
                        </p>
                        {(permissionAgent || stale) && store.home && (
                          <p className="mt-1 break-all text-xs text-muted-foreground">
                            {store.home}
                          </p>
                        )}
                      </div>
                      {stale && (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={locked}
                          onClick={() =>
                            change.mutate({ agent: store.agent, scope: null })
                          }
                        >
                          {t("sessionHistory.revoke")}
                        </Button>
                      )}
                      <Switch
                        aria-label={label}
                        checked={store.granted}
                        disabled={locked || !enabled || !store.scope}
                        onCheckedChange={(on) => {
                          change.mutate(
                            {
                              agent: store.agent,
                              scope: on ? store.scope : null,
                            },
                            {
                              onSuccess: () => {
                                if (on && permissionAgent)
                                  setPermissionsOpen(false);
                              },
                            },
                          );
                        }}
                      />
                    </div>
                  );
                })}
              </div>
              <p className="rounded-md bg-muted px-3 py-2 text-xs text-muted-foreground">
                {t("sessionHistory.localAccess.privacy")}
              </p>
            </>
          )}
        </div>
      </AppDialog>
    </section>
  );
}
