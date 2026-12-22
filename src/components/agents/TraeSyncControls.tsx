import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { AppDialog } from "@/components/ui/app-dialog";
import {
  agentConnectionsApi,
  type TraeForeignModel,
} from "@/lib/api/agentConnections";

interface TraeSyncControlsProps {
  app: string;
  appName: string;
  desktopStopped: boolean;
  foreignConflict: boolean;
  enabled: boolean;
  onChanged?: () => void;
}

export function TraeSyncControls({
  app,
  appName,
  desktopStopped,
  foreignConflict,
  enabled,
  onChanged,
}: TraeSyncControlsProps) {
  const { t } = useTranslation();
  const [foreignModels, setForeignModels] = useState<TraeForeignModel[]>([]);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [removing, setRemoving] = useState(false);
  const [removeError, setRemoveError] = useState(false);

  // Automatically check for unowned loopback entries once connected or on conflict.
  useEffect(() => {
    if ((!enabled && !foreignConflict) || desktopStopped) {
      setForeignModels([]);
      setSelected(new Set());
      return;
    }
    let active = true;
    agentConnectionsApi
      .listTraeForeignModels(app)
      .then((rows) => {
        if (!active) return;
        setForeignModels(rows);
        setSelected(new Set(rows.map((row) => row.id)));
      })
      .catch(() => {
        // Ignore transient offline/unready states silently; do not block the page.
      });
    return () => {
      active = false;
    };
  }, [app, enabled, foreignConflict, desktopStopped]);

  const allSelected =
    foreignModels.length > 0 && selected.size === foreignModels.length;
  const toggleAll = () => {
    setSelected(
      allSelected ? new Set() : new Set(foreignModels.map((row) => row.id)),
    );
  };

  const toggleSelection = (id: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const confirmRemove = async () => {
    const ids = [...selected];
    if (!ids.length) return;
    setRemoving(true);
    setRemoveError(false);
    try {
      await agentConnectionsApi.removeTraeForeignModels(app, ids);
      const remaining = await agentConnectionsApi.listTraeForeignModels(app);
      setForeignModels(remaining);
      setSelected(new Set(remaining.map((row) => row.id)));
      setDialogOpen(false);
      onChanged?.();
    } catch {
      setRemoveError(true);
    } finally {
      setRemoving(false);
    }
  };

  if (!foreignConflict && foreignModels.length === 0) {
    return null;
  }

  return (
    <div className="w-full">
      <div className="flex w-full flex-wrap items-center justify-between gap-2 rounded-md border border-amber-500/30 bg-amber-500/5 px-3 py-2 text-xs">
        <div className="flex min-w-0 flex-1 items-start gap-2">
          <AlertTriangle
            size={14}
            className="mt-0.5 shrink-0 text-amber-600 dark:text-amber-400"
            aria-hidden="true"
          />
          <span className="min-w-0 break-words text-muted-foreground">
            {foreignModels.length > 0
              ? t("agentConnections.traeForeignModelsNotice", {
                  count: foreignModels.length,
                  app: appName,
                })
              : t("agentConnections.traeForeignConflictNotice", {
                  app: appName,
                })}
          </span>
        </div>
        {foreignModels.length > 0 && (
          <Button
            variant="outline"
            size="sm"
            className="h-7 shrink-0 px-2.5 text-xs"
            onClick={() => {
              setRemoveError(false);
              setDialogOpen(true);
            }}
          >
            <Trash2 size={12} className="mr-1" aria-hidden="true" />
            {t("agentConnections.traeForeignModelsReview")}
          </Button>
        )}
      </div>

      <AppDialog
        open={dialogOpen}
        pending={removing}
        closeLabel={t("common.close")}
        onOpenChange={(open) => {
          if (!open && !removing) setDialogOpen(false);
        }}
        title={t("agentConnections.traeForeignModelsDialogTitle", {
          app: appName,
        })}
        description={t("agentConnections.traeForeignModelsDialogHint", {
          app: appName,
        })}
        footer={
          <>
            <Button
              variant="outline"
              disabled={removing}
              onClick={() => setDialogOpen(false)}
            >
              {t("common.cancel")}
            </Button>
            <Button
              variant="destructive"
              disabled={removing || selected.size === 0}
              onClick={() => void confirmRemove()}
            >
              {t("agentConnections.traeForeignModelsRemove", {
                count: selected.size,
              })}
            </Button>
          </>
        }
      >
        <div className="flex items-center justify-between border-b pb-2 text-xs">
          <label className="flex cursor-pointer items-center gap-2 font-medium">
            <input
              type="checkbox"
              checked={allSelected}
              ref={(el) => {
                if (el) {
                  el.indeterminate = selected.size > 0 && !allSelected;
                }
              }}
              disabled={removing || foreignModels.length === 0}
              onChange={toggleAll}
            />
            <span>{t("agentConnections.traeForeignModelsSelectAll")}</span>
          </label>
          <span className="text-muted-foreground">
            {selected.size} / {foreignModels.length}
          </span>
        </div>
        <div className="max-h-64 space-y-2 overflow-y-auto py-1">
          {foreignModels.map((model) => (
            <label
              key={model.id}
              className="flex cursor-pointer items-start gap-2 rounded-md border px-2.5 py-2 text-xs"
            >
              <input
                type="checkbox"
                className="mt-0.5"
                checked={selected.has(model.id)}
                disabled={removing}
                onChange={() => toggleSelection(model.id)}
              />
              <span className="min-w-0 space-y-0.5">
                <span className="block truncate font-medium">
                  {model.displayName || model.name || model.id}
                </span>
                <span className="block truncate text-muted-foreground">
                  {model.name || model.id}
                </span>
                {model.baseUrl && (
                  <span className="block truncate text-[11px] text-muted-foreground">
                    {model.baseUrl}
                  </span>
                )}
              </span>
            </label>
          ))}
          {removeError && (
            <p className="text-xs text-destructive">
              {t("agentConnections.failed")}
            </p>
          )}
        </div>
      </AppDialog>
    </div>
  );
}
