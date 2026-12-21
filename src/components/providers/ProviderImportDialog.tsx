import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { Box, FolderOpen, Loader2 } from "lucide-react";
import { open as chooseFile } from "@tauri-apps/plugin-dialog";
import {
  providerImportApi,
  type FilteredImportModels,
  type ProviderImportItem,
  type ProviderImportPick,
  type ProviderImportSource,
} from "@/lib/api/providerImport";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SearchEmptyState } from "@/components/ui/search-empty-state";
import { ProviderImportSourceIcon } from "./ProviderImportSourceIcon";
import { showProviderError } from "./providerErrorToast";
import { reportFrontendDiagnostic } from "@/lib/frontendLogger";
import "./providers.css";

type Choice = { on: boolean; mode: "key" | "add"; name?: string };
const pickable = (item: ProviderImportItem) =>
  !item.skip && item.status !== "same";
const keyOf = (source: string, reference: string) =>
  JSON.stringify([source, reference]);
const MAX_FILTERED_MODEL_PREVIEW = 5;
function formatFilteredSummary(entries: FilteredImportModels[]): string {
  const formatList = (models: string[]) =>
    models.length > MAX_FILTERED_MODEL_PREVIEW
      ? `${models.slice(0, MAX_FILTERED_MODEL_PREVIEW).join(", ")}…`
      : models.join(", ");
  if (entries.length === 1) {
    return formatList(entries[0].models);
  }
  return entries
    .map((entry) => `${entry.provider} (${formatList(entry.models)})`)
    .join("; ");
}

export function ProviderImportDialog({
  open,
  onClose,
  onImported,
  onBusyChange,
  embedded = false,
}: {
  open: boolean;
  onClose: () => void;
  onImported: () => void | Promise<void>;
  onBusyChange?: (busy: boolean) => void;
  embedded?: boolean;
}) {
  const { t } = useTranslation();
  const [sources, setSources] = useState<ProviderImportSource[]>([]);
  const [tab, setTab] = useState("");
  const [choices, setChoices] = useState<Record<string, Choice>>({});
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [previewVersion, setPreviewVersion] = useState(0);
  const [sourcePath, setSourcePath] = useState<string>();
  const [ccSwitchPath, setCcSwitchPath] = useState<string>();
  const preferredTab = useRef<string>();
  const saving = useRef(false);
  const returnFocus = useRef<HTMLElement | null>(null);
  const allBox = useRef<HTMLInputElement>(null);
  const scroll = useRef<HTMLDivElement>(null);
  useEffect(() => {
    onBusyChange?.(busy);
    return () => onBusyChange?.(false);
  }, [busy, onBusyChange]);
  useEffect(() => {
    if (!open) return;
    let active = true;
    setLoading(true);
    setSources([]);
    setChoices({});
    const request = ccSwitchPath
      ? providerImportApi.preview(sourcePath, ccSwitchPath)
      : sourcePath
        ? providerImportApi.preview(sourcePath)
        : providerImportApi.preview();
    void request
      .then((next) => {
        if (!active) return;
        const ordered = [...next].sort(
          (a, b) => Number(b.id === "magpie") - Number(a.id === "magpie"),
        );
        const initial: Record<string, Choice> = {};
        for (const source of next)
          for (const item of source.items) {
            if (pickable(item))
              initial[keyOf(source.id, item.reference)] = {
                on: item.enabled && item.status !== "taken",
                mode: item.status === "vendor" ? "key" : "add",
              };
          }
        setSources(ordered);
        setChoices(initial);
        const summary = ordered
          .map(
            (source) =>
              `${source.id}:found=${source.found},err=${source.error ?? "none"},detected=${source.detectedCount ?? source.items.length},excluded=${source.excludedGatewayCount ?? 0},items=${source.items.length}`,
          )
          .join(" ");
        const hasIssue = ordered.some(
          (source) => Boolean(source.error) || !source.found,
        );
        reportFrontendDiagnostic(
          hasIssue ? "warn" : "info",
          "[ProviderImport] preview",
          summary,
        );
        setTab(
          preferredTab.current ??
            (embedded
              ? ordered.find((source) => source.items.some(pickable))
              : undefined
            )?.id ??
            ordered[0]?.id ??
            "",
        );
      })
      .catch((cause) => {
        reportFrontendDiagnostic(
          "warn",
          "[ProviderImport] preview rejected",
          cause instanceof Error ? cause.message : String(cause ?? ""),
        );
        if (active) showProviderError(t, "importProviders", cause);
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [open, sourcePath, ccSwitchPath, embedded, previewVersion]);
  const current = sources.find((s) => s.id === tab);
  const mine = current?.items.filter(pickable) ?? [];
  const selected = mine.filter((it) => choices[keyOf(tab, it.reference)]?.on);
  const count = selected.length;
  const discovered = (source: ProviderImportSource) =>
    source.detectedCount ?? source.items.length;
  const addedCount =
    current?.items.filter((item) => !item.skip && item.status === "same")
      .length ?? 0;
  const unavailableCount =
    current?.items.filter((item) => !!item.skip).length ?? 0;
  useEffect(() => {
    if (allBox.current)
      allBox.current.indeterminate = count > 0 && count < mine.length;
  }, [count, mine.length]);
  useEffect(() => {
    document
      .getElementById(`import-tab-${tab}`)
      ?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  }, [tab]);
  function update(id: string, patch: Partial<Choice>) {
    setChoices((previous) => ({
      ...previous,
      [id]: { ...previous[id], ...patch },
    }));
  }
  async function submit() {
    if (saving.current || !count) return;
    saving.current = true;
    setBusy(true);
    const picks: ProviderImportPick[] = selected.map((item) => {
      const choice = choices[keyOf(tab, item.reference)];
      return {
        source: tab,
        reference: item.reference,
        fingerprint: item.fingerprint,
        mode: choice.mode,
        ...(choice.name?.trim() ? { name: choice.name.trim() } : {}),
      };
    });
    try {
      const { added, skipped, filteredModels } = ccSwitchPath
        ? await providerImportApi.import(picks, sourcePath, ccSwitchPath)
        : sourcePath
          ? await providerImportApi.import(picks, sourcePath)
          : await providerImportApi.import(picks);
      const filtered =
        filteredModels?.filter((entry) => entry.models.length > 0) ?? [];
      const filteredCount = filtered.reduce(
        (sum, entry) => sum + entry.models.length,
        0,
      );
      const options = {
        id: "provider-error-importProviders",
        description:
          filteredCount > 0
            ? t("providerImport.resultFiltered", {
                added,
                skipped,
                count: filteredCount,
                models: formatFilteredSummary(filtered),
              })
            : t("providerImport.result", { added, skipped }),
        closeButton: true,
        ...(filteredCount > 0 ? { duration: 8000 } : {}),
      };
      if (added === 0) {
        preferredTab.current = tab;
        setPreviewVersion((version) => version + 1);
        toast.info(t("providerImport.noChanges"), options);
        return;
      }
      if (filteredCount > 0) {
        const notify = toast.warning ?? toast.success;
        notify(t("providerImport.successWithFiltered"), options);
      } else {
        toast.success(t("providerImport.success"), options);
      }
      try {
        await onImported();
      } catch (cause) {
        showProviderError(t, "loadProviders", cause);
      }
      if (!embedded) onClose();
      else {
        preferredTab.current = tab;
        setPreviewVersion((version) => version + 1);
      }
    } catch (cause) {
      reportFrontendDiagnostic(
        "warn",
        "[ProviderImport] import rejected",
        `source=${tab} count=${picks.length} err=${cause instanceof Error ? cause.message : String(cause ?? "")}`,
      );
      showProviderError(t, "importProviders", cause);
    } finally {
      saving.current = false;
      setBusy(false);
      onBusyChange?.(false);
    }
  }
  async function browse() {
    const source = tab;
    setBusy(true);
    try {
      const path = await chooseFile({
        multiple: false,
        filters: [
          {
            name:
              source === "cc-switch"
                ? "CC Switch (.db / config.json)"
                : "providers.json / logins.json",
            extensions: source === "cc-switch" ? ["db", "json"] : ["json"],
          },
        ],
      });
      if (typeof path === "string") {
        preferredTab.current = source;
        if (source === "cc-switch") setCcSwitchPath(path);
        else setSourcePath(path);
      }
    } catch (cause) {
      reportFrontendDiagnostic(
        "warn",
        "[ProviderImport] browse rejected",
        `source=${source} err=${cause instanceof Error ? cause.message : String(cause ?? "")}`,
      );
      showProviderError(t, "importProviders", cause);
    } finally {
      setBusy(false);
    }
  }
  const content = (
    <>
      <header className="pv-import-title">
        {embedded ? (
          <h2>{t("providerImport.title")}</h2>
        ) : (
          <DialogTitle>{t("providerImport.title")}</DialogTitle>
        )}
      </header>
      {embedded ? (
        <p className="pv-import-note">{t("providerImport.readOnly")}</p>
      ) : (
        <DialogDescription className="pv-import-note">
          {t("providerImport.readOnly")}
        </DialogDescription>
      )}
      {loading ? (
        <p className="pv-import-empty" role="status">
          <Loader2 size={16} className="animate-spin" />
          {t("providerImport.loading")}
        </p>
      ) : (
        <>
          {!!sources.length && (
            <div
              role="tablist"
              aria-label={t("providerImport.sources")}
              className="pv-import-tabs vary-segmented"
            >
              {sources.map((source, index) => (
                <button
                  key={source.id}
                  type="button"
                  role="tab"
                  id={`import-tab-${source.id}`}
                  aria-controls={`import-panel-${source.id}`}
                  aria-selected={tab === source.id}
                  tabIndex={tab === source.id ? 0 : -1}
                  disabled={busy}
                  onClick={() => {
                    setTab(source.id);
                    scroll.current?.scrollTo?.(0, 0);
                  }}
                  onKeyDown={(event) => {
                    if (
                      !["ArrowRight", "ArrowLeft", "Home", "End"].includes(
                        event.key,
                      )
                    )
                      return;
                    event.preventDefault();
                    const at =
                      event.key === "Home"
                        ? 0
                        : event.key === "End"
                          ? sources.length - 1
                          : (index +
                              (event.key === "ArrowRight" ? 1 : -1) +
                              sources.length) %
                            sources.length;
                    setTab(sources[at].id);
                    document
                      .getElementById(`import-tab-${sources[at].id}`)
                      ?.focus();
                  }}
                >
                  <ProviderImportSourceIcon
                    sourceId={source.id}
                    name={source.name}
                  />
                  <span>{source.name}</span>
                  <span className="pv-import-count">
                    {source.found && !source.error ? discovered(source) : "–"}
                  </span>
                </button>
              ))}
            </div>
          )}
          {current && (
            <div
              ref={scroll}
              className="pv-import-list"
              role="tabpanel"
              id={`import-panel-${tab}`}
              aria-labelledby={`import-tab-${tab}`}
            >
              <div className="pv-import-source">
                <code title={current.path}>{current.path}</code>
                {(tab === "magpie" || tab === "cc-switch") && (
                  <button
                    type="button"
                    className="pv-import-browse"
                    disabled={busy}
                    onClick={() => void browse()}
                  >
                    <FolderOpen size={14} />
                    {t("providerImport.chooseFile")}
                  </button>
                )}
                {!!mine.length && (
                  <label>
                    <input
                      ref={allBox}
                      type="checkbox"
                      aria-label={t("providerEditor.selectAll")}
                      disabled={busy}
                      checked={count === mine.length}
                      onChange={(event) => {
                        const on = event.target.checked;
                        setChoices((previous) => {
                          const next = { ...previous };
                          for (const item of mine) {
                            const id = keyOf(tab, item.reference);
                            next[id] = { ...next[id], on };
                          }
                          return next;
                        });
                      }}
                    />
                    {t("providerEditor.selectAll")}
                  </label>
                )}
              </div>
              {tab === "cc-switch" && current.found && !current.error && (
                <p className="pv-import-note">
                  {t("providerImport.ccSwitchScope")}
                </p>
              )}
              {current.found && !current.error && discovered(current) > 0 && (
                <p className="pv-import-note" role="status">
                  {t("providerImport.sourceSummary", {
                    detected: discovered(current),
                    available: mine.length,
                    added: addedCount,
                    unavailable: unavailableCount,
                  })}
                </p>
              )}
              {!!current.excludedGatewayCount && (
                <p className="pv-import-note">
                  {t("providerImport.gatewayExcluded", {
                    count: current.excludedGatewayCount,
                  })}
                </p>
              )}
              {tab === "magpie" && current.found && !current.error && (
                <p className="pv-import-note">
                  {t("providerImport.magpieScope")}
                </p>
              )}
              {!current.found ? (
                <SearchEmptyState title={t("providerImport.missing")} />
              ) : current.error ? (
                <SearchEmptyState title={t("providerImport.sourceFailed")} />
              ) : !current.items.length && !current.excludedGatewayCount ? (
                <SearchEmptyState title={t("providerImport.empty")} />
              ) : (
                current.items.map((item) => {
                  const id = keyOf(tab, item.reference);
                  const choice = choices[id];
                  const tag = item.skip
                    ? "unavailable"
                    : item.status === "same"
                      ? "added"
                      : item.status === "vendor"
                        ? "sameVendor"
                        : item.status === "taken"
                          ? "nameTaken"
                          : "";
                  return (
                    <div
                      key={item.reference}
                      className={`pv-import-row${!pickable(item) ? " pv-import-dim" : ""}`}
                    >
                      <input
                        id={`import-pick-${encodeURIComponent(id)}`}
                        type="checkbox"
                        aria-label={item.name}
                        disabled={busy || !pickable(item)}
                        checked={!!choice?.on}
                        onChange={(event) =>
                          update(id, { on: event.target.checked })
                        }
                      />
                      <Box size={17} aria-hidden className="pv-import-icon" />
                      <div className="pv-import-who">
                        <div className="pv-import-name">
                          <label
                            htmlFor={`import-pick-${encodeURIComponent(id)}`}
                          >
                            {item.name}
                          </label>
                          <small>{item.from}</small>
                        </div>
                        <div className="pv-import-sub">
                          {[
                            item.host,
                            t("providerImport.models", {
                              count: item.modelCount,
                            }),
                          ]
                            .filter(Boolean)
                            .join(" · ")}
                        </div>
                        {tab === "cc-switch" &&
                          pickable(item) &&
                          item.modelCount > 0 &&
                          item.missingCatalogModels !== 0 && (
                            <div className="pv-import-sub">
                              {item.missingCatalogModels === undefined
                                ? t("providerImport.catalogUnchecked")
                                : t("providerImport.catalogMisses", {
                                    count: item.missingCatalogModels,
                                  })}
                            </div>
                          )}
                        {item.skip && (
                          <div className="pv-import-sub">
                            {t(
                              [
                                "subscription",
                                "reauth",
                                "selfRoute",
                                "missingUrl",
                                "missingKey",
                                "unresolved",
                                "unsupported",
                              ].includes(item.skip)
                                ? `providerImport.reasons.${item.skip}`
                                : "providerImport.reasons.unsupported",
                            )}
                          </div>
                        )}
                        {item.subscription && pickable(item) && (
                          <div className="pv-import-sub">
                            {t("providerImport.subscriptionWarning")}
                          </div>
                        )}
                        {!item.enabled && pickable(item) && (
                          <div className="pv-import-sub">
                            {t("providerImport.disabled")}
                          </div>
                        )}
                        {item.existing && (
                          <div className="pv-import-sub">
                            {t("providerImport.existing", {
                              name: item.existing,
                            })}
                          </div>
                        )}
                        {item.status === "taken" && choice && (
                          <Input
                            className="pv-import-rename"
                            aria-label={t("modelProviders.name")}
                            value={choice.name ?? item.name}
                            disabled={busy}
                            maxLength={120}
                            onChange={(event) =>
                              update(id, {
                                name: event.target.value,
                                on: true,
                              })
                            }
                          />
                        )}
                        {item.status === "vendor" && choice && (
                          <div
                            role="radiogroup"
                            aria-label={t("providerImport.sameVendor")}
                            className="pv-import-modes"
                          >
                            {(["key", "add"] as const).map((mode) => (
                              <button
                                key={mode}
                                type="button"
                                role="radio"
                                aria-checked={choice.mode === mode}
                                disabled={busy}
                                onClick={() => update(id, { mode, on: true })}
                              >
                                {t(
                                  mode === "key"
                                    ? "providerImport.asKey"
                                    : "providerImport.asNew",
                                )}
                              </button>
                            ))}
                          </div>
                        )}
                      </div>
                      {tag && (
                        <span className="pv-import-tag">
                          {t(`providerImport.${tag}`)}
                        </span>
                      )}
                    </div>
                  );
                })
              )}
            </div>
          )}
        </>
      )}
      <footer className="pv-import-footer">
        <span>{t("providerImport.selected", { count })}</span>
        <Button variant="secondary" disabled={busy} onClick={onClose}>
          {t("common.cancel")}
        </Button>
        <Button
          disabled={loading || busy || !count}
          onClick={() => void submit()}
        >
          {busy && <Loader2 size={14} className="animate-spin" />}
          {t("providerFlow.import")}
        </Button>
      </footer>
    </>
  );
  if (embedded)
    return open ? (
      <section className="pv-import-inline">{content}</section>
    ) : null;
  return (
    <Dialog
      open={open}
      onOpenChange={(value) => {
        if (!value && !busy) onClose();
      }}
    >
      <DialogContent
        className="pv-import-dialog"
        onOpenAutoFocus={() => {
          returnFocus.current =
            document.activeElement instanceof HTMLElement
              ? document.activeElement
              : null;
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          const trigger = returnFocus.current?.isConnected
            ? returnFocus.current
            : document.querySelector<HTMLElement>(
                "[data-provider-add-trigger]",
              );
          trigger?.focus({ preventScroll: true });
        }}
        onEscapeKeyDown={(event) => {
          if (busy) event.preventDefault();
        }}
        onInteractOutside={(event) => {
          if (busy) event.preventDefault();
        }}
      >
        {content}
      </DialogContent>
    </Dialog>
  );
}
