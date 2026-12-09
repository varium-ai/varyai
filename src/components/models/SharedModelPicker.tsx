import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Check,
  ChevronDown,
  Box,
  GripVertical,
  LayoutGrid,
  List,
  Search,
  Unplug,
} from "lucide-react";
import { ProviderIcon } from "@/components/ProviderIcon";
import { UpstreamIcon } from "@/components/providers/UpstreamIcon";
import { AccountLabel, useAccountText } from "@/components/AccountLabel";
import { useRoutingRowDrag } from "@/hooks/useRoutingRowDrag";
import { modelTells } from "@/lib/modelTells";
import "./model-picker.css";

export interface ModelChoice {
  id: string;
  reference?: string;
  name: string;
  group?: string;
  modelId?: string;
  icon?: string | null;
  logo?: string | null;
  contextWindow?: number | null;
  reasoningLevels?: string[];
  images?: boolean | null;
  disabled?: boolean;
  disabledReason?: string;
  source?: "native";
}

export interface ModelVisibilityControls {
  only: boolean;
  order?: string[];
  onOnlyChange: (only: boolean) => void;
  onShownChange: (ids: string[], visible: boolean) => void;
  onOrderChange: (ids: string[]) => void;
}

const modelName = (model: ModelChoice) => {
  const source = model.group === "routing" ? "routing group" : model.group;
  if (
    model.source === "native" ||
    !source ||
    model.name.includes(" · ") ||
    model.name.toLowerCase().includes(source.toLowerCase())
  )
    return model.name;
  return `${model.name} · ${source}`;
};
const context = (n?: number | null) =>
  !n
    ? ""
    : n >= 1e6
      ? `${n % 1e6 ? (n / 1e6).toFixed(1) : n / 1e6}M`
      : `${Math.round(n / 1e3)}K`;

function RoutingMark() {
  return (
    <svg
      viewBox="0 0 16 16"
      width={14}
      height={14}
      aria-hidden
      fill="none"
      stroke="currentColor"
      strokeWidth={1.5}
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d="M1.5 8a1.4 1.4 0 1 0 2.8 0a1.4 1.4 0 1 0-2.8 0M11.7 3.4a1.4 1.4 0 1 0 2.8 0a1.4 1.4 0 1 0-2.8 0M11.7 8a1.4 1.4 0 1 0 2.8 0a1.4 1.4 0 1 0-2.8 0M11.7 12.6a1.4 1.4 0 1 0 2.8 0a1.4 1.4 0 1 0-2.8 0M4.3 8h7.4M4.3 8c2.6 0 3.2-4.6 5.8-4.6h1.6M4.3 8c2.6 0 3.2 4.6 5.8 4.6h1.6" />
    </svg>
  );
}

export function SharedModelPicker({
  models,
  selected,
  onPick,
  onDismiss,
  multiple = false,
  disabled = false,
  readOnly = false,
  visibility,
  title,
  description,
  descriptionTitle,
  name,
  error,
  saving,
  variant = "standard",
  onDisconnect,
  disconnectLabel,
}: {
  models: ModelChoice[];
  selected: string[];
  onPick?: (id: string) => void;
  onDismiss?: () => void;
  multiple?: boolean;
  disabled?: boolean;
  readOnly?: boolean;
  visibility?: ModelVisibilityControls;
  title?: string;
  description?: string;
  descriptionTitle?: string;
  name?: string;
  error?: string | null;
  saving?: boolean;
  variant?: "standard" | "agent";
  onDisconnect?: () => void;
  disconnectLabel?: string;
}) {
  const { t } = useTranslation();
  const accountText = useAccountText();
  const agentMenu = variant === "agent" && !visibility;
  const reference = (model: ModelChoice) => model.reference || model.id;
  const tells = modelTells(models, modelName, reference, (model) =>
    model.source === "native" ? "native" : (model.group ?? ""),
  );
  const tell = (model: ModelChoice) => tells.get(reference(model));
  const choiceLabel = (model: ModelChoice) =>
    accountText(
      tell(model) ? `${modelName(model)} · ${tell(model)}` : modelName(model),
    );
  const identityHint = (model: ModelChoice) =>
    tell(model) ? <span className="mp-am-tell">{tell(model)}</span> : null;
  const [query, setQuery] = useState("");
  const [view, setView] = useState<"all" | "shown" | "order">("all");
  const [provider, setProvider] = useState<string | null>(null);
  const [kept, setKept] = useState<Set<string>>(new Set());
  const [armed, setArmed] = useState<"hide" | "show" | null>(null);
  const [wide, setWide] = useState(() => window.innerWidth >= 600);
  const list = useRef<HTMLDivElement>(null);
  const groups = new Map<string, ModelChoice[]>();
  for (const model of models) {
    const group = model.source === "native" ? "native" : (model.group ?? "");
    groups.set(group, [...(groups.get(group) ?? []), model]);
  }
  const groupOrder = (group: string) =>
    agentMenu && group === "native" ? 0 : group === "routing" ? 1 : 2;
  const sections = [...groups].sort(
    ([a], [b]) => groupOrder(a) - groupOrder(b),
  );
  const [folded, setFolded] = useState(() => {
    const providers = sections.filter(([group]) => group !== "routing").length;
    return new Set(
      sections
        .filter(
          ([group, rows]) =>
            providers > 1 &&
            group !== "routing" &&
            rows.length > 8 &&
            (!!visibility || !rows.some((m) => selected.includes(m.id))),
        )
        .map(([group]) => group),
    );
  });
  const railed = agentMenu
    ? models.some((model) => model.source !== "native")
    : groups.size > 2 && wide;
  useEffect(() => {
    const resize = () => setWide(window.innerWidth >= 600);
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, []);
  useEffect(() => {
    if (!armed) return;
    const timer = window.setTimeout(() => setArmed(null), 4000);
    return () => window.clearTimeout(timer);
  }, [armed]);
  const groupName = (group: string) =>
    group === "routing"
      ? t("agentConnections.routingGroups")
      : group || t("modelProviders.title");
  const groupIcon = (group: string) => {
    if (group === "routing") return <RoutingMark />;
    const icon = groups.get(group)?.[0]?.icon;
    return (
      <UpstreamIcon
        icon={icon ?? undefined}
        name={accountText(groupName(group))}
        size={14}
      />
    );
  };
  const modelIcon = (model: ModelChoice) =>
    agentMenu && model.group === "routing" ? (
      <Box size={16} aria-hidden />
    ) : model.group === "routing" ? (
      <RoutingMark />
    ) : model.logo ? (
      <ProviderIcon
        icon={model.logo}
        name={accountText(modelName(model))}
        size={16}
        showFallback={false}
      />
    ) : model.icon ? (
      <UpstreamIcon
        icon={model.icon}
        name={accountText(groupName(model.group ?? ""))}
        size={16}
      />
    ) : agentMenu ? (
      <Box size={16} aria-hidden />
    ) : null;
  function setShown(rows: ModelChoice[], visible: boolean) {
    if (!visibility || disabled) return;
    if (!visible) setKept((old) => new Set([...old, ...rows.map((m) => m.id)]));
    setArmed(null);
    visibility.onShownChange(
      rows.map((m) => m.id),
      visible,
    );
  }
  function switchView(next: typeof view) {
    setView(next);
    setKept(new Set());
    setArmed(null);
    list.current?.scrollTo?.({ top: 0 });
  }
  function move(from: string, to: string) {
    if (!visibility || disabled || from === to) return;
    const ids = inOrder.map((m) => m.id);
    const source = ids.indexOf(from),
      target = ids.indexOf(to);
    if (source < 0 || target < 0) return;
    ids.splice(target, 0, ...ids.splice(source, 1));
    visibility.onOrderChange(ids);
  }
  const drag = useRoutingRowDrag("data-agent-model", move);
  const positions = new Map(visibility?.order?.map((id, index) => [id, index]));
  const inOrder = models
    .filter((m) => selected.includes(m.id))
    .sort(
      (a, b) =>
        (positions.get(a.id) ?? Infinity) - (positions.get(b.id) ?? Infinity),
    );
  const term = query.trim().toLocaleLowerCase();
  const matches = (model: ModelChoice) =>
    (!term ||
      `${model.name} ${model.modelId ?? model.id} ${reference(model)} ${groupName(model.group ?? "")}`
        .toLocaleLowerCase()
        .includes(term)) &&
    (view !== "shown" || selected.includes(model.id) || kept.has(model.id));
  const visibleSections = sections
    .filter(
      ([group]) =>
        (agentMenu && !railed) ||
        provider === null ||
        !!term ||
        group === provider,
    )
    .map(([group, rows]) => [group, rows.filter(matches)] as const)
    .filter(([, rows]) => rows.length);
  function bulk(action: "hide" | "show") {
    if (armed !== action) {
      setArmed(action);
      return;
    }
    setShown(models, action === "show");
  }
  return (
    <div
      className={`mp-shared-picker${railed ? " railed" : ""}${agentMenu ? " mp-agent-model-picker" : ""}`}
      onKeyDown={(event) => {
        if (readOnly || view === "order") return;
        const rows = Array.from(
          list.current?.querySelectorAll<HTMLButtonElement>(
            "[data-model-choice]:not(:disabled), [data-model-action]:not(:disabled)",
          ) ?? [],
        );
        const at = rows.indexOf(event.target as HTMLButtonElement);
        if (["ArrowDown", "ArrowUp"].includes(event.key)) {
          if (!rows.length) return;
          event.preventDefault();
          const next =
            at < 0
              ? event.key === "ArrowDown"
                ? 0
                : rows.length - 1
              : (at + (event.key === "ArrowDown" ? 1 : -1) + rows.length) %
                rows.length;
          rows[next]?.focus({ preventScroll: true });
          rows[next]?.scrollIntoView?.({ block: "nearest" });
        } else if (event.key === "Enter" && at >= 0) {
          event.preventDefault();
          rows[at].click();
        }
      }}
    >
      {!agentMenu && (title || description) && (
        <header className="mp-am-head">
          {title && <h3>{title}</h3>}
          {description && <p title={descriptionTitle}>{description}</p>}
        </header>
      )}
      <div className="mp-am-tools" hidden={view === "order"}>
        <label className="mp-am-search">
          <Search size={12} aria-hidden />
          <input
            type="search"
            autoComplete="off"
            spellCheck={false}
            aria-label={t("modelPicker.search")}
            placeholder={t("agentConnections.searchModels")}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setArmed(null);
              list.current?.scrollTo?.({ top: 0 });
            }}
          />
        </label>
        {visibility && (
          <div
            className="mp-am-seg vary-segmented"
            role="group"
            aria-label={t("agentConnections.modelListView")}
          >
            {(["all", "shown", "order"] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                aria-pressed={view === mode}
                onClick={() => switchView(mode)}
              >
                {t(
                  `agentConnections.modelView${{ all: "All", shown: "Shown", order: "Order" }[mode]}`,
                )}
              </button>
            ))}
          </div>
        )}
      </div>
      {view === "order" && (
        <div className="mp-am-order-tools">
          <div
            className="mp-am-seg vary-segmented"
            role="group"
            aria-label={t("agentConnections.modelListView")}
          >
            {(["all", "shown", "order"] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                aria-pressed={view === mode}
                onClick={() => switchView(mode)}
              >
                {t(
                  `agentConnections.modelView${{ all: "All", shown: "Shown", order: "Order" }[mode]}`,
                )}
              </button>
            ))}
          </div>
        </div>
      )}
      <div className="mp-am-body">
        {railed && view !== "order" && (
          <nav
            className="mp-am-rail"
            aria-label={t("agentConnections.modelProviders")}
          >
            {(
              [[null, models], ...sections] as [string | null, ModelChoice[]][]
            ).map(([id, entries]) => {
              return (
                <button
                  type="button"
                  key={id === null ? "all" : `provider/${id}`}
                  hidden={agentMenu && id === "native"}
                  title={
                    id !== null
                      ? accountText(groupName(id))
                      : t("agentConnections.allProviders")
                  }
                  aria-pressed={provider === id}
                  aria-label={
                    id !== null
                      ? accountText(groupName(id))
                      : t("agentConnections.allProviders")
                  }
                  onClick={() => {
                    setProvider(id);
                    setQuery("");
                    setArmed(null);
                    list.current?.scrollTo?.({ top: 0 });
                  }}
                >
                  {id !== null ? (
                    groupIcon(id)
                  ) : agentMenu ? (
                    <LayoutGrid size={16} aria-hidden />
                  ) : (
                    <List size={14} aria-hidden />
                  )}
                  {!agentMenu && (
                    <span>
                      <AccountLabel>
                        {id !== null
                          ? groupName(id)
                          : t("agentConnections.allProviders")}
                      </AccountLabel>
                    </span>
                  )}
                  {!agentMenu && (
                    <small>
                      {entries.filter((m) => selected.includes(m.id)).length}/
                      {entries.length}
                    </small>
                  )}
                </button>
              );
            })}
          </nav>
        )}
        <div
          className="mp-am-list"
          ref={list}
          role={
            readOnly
              ? "list"
              : !multiple && !visibility
                ? "radiogroup"
                : undefined
          }
          aria-label={t("modelPicker.models")}
        >
          {view === "order" ? (
            <div role="list" data-routing-list className="mp-am-order">
              {inOrder.map((model, index) => (
                <div
                  role="listitem"
                  tabIndex={0}
                  aria-label={choiceLabel(model)}
                  key={model.id}
                  data-agent-model={model.id}
                  className="mp-am-row mp-am-order-row"
                  onPointerDown={(event) => {
                    if (!disabled) drag.start(event, model.id);
                  }}
                  onKeyDown={(event) => {
                    if (
                      disabled ||
                      !event.altKey ||
                      !["ArrowUp", "ArrowDown"].includes(event.key)
                    )
                      return;
                    event.preventDefault();
                    const target =
                      inOrder[index + (event.key === "ArrowUp" ? -1 : 1)];
                    if (target) move(model.id, target.id);
                  }}
                >
                  <button
                    className="mp-am-grip"
                    type="button"
                    disabled={disabled}
                    aria-label={`${t("agentConnections.dragModel")} ${choiceLabel(model)}`}
                    onClick={() => drag.consumeClick(model.id)}
                  >
                    <GripVertical size={12} />
                  </button>
                  <small>{index + 1}</small>
                  <span className="mp-am-logo" aria-hidden>
                    {modelIcon(model)}
                  </span>
                  <span className="mp-am-words">
                    <span className="mp-am-name">
                      <AccountLabel>{modelName(model)}</AccountLabel>
                    </span>
                    {identityHint(model)}
                  </span>
                  <span className="mp-am-context">
                    <AccountLabel>{groupName(model.group ?? "")}</AccountLabel>
                  </span>
                </div>
              ))}
              {!inOrder.length && (
                <p className="mp-am-empty">{t("modelPicker.empty")}</p>
              )}
            </div>
          ) : (
            <>
              {agentMenu && onDisconnect && !term && (
                <button
                  type="button"
                  className="mp-am-row mp-am-disconnect"
                  data-model-action
                  disabled={disabled}
                  onClick={onDisconnect}
                >
                  <span className="mp-am-logo" aria-hidden>
                    <Unplug size={16} />
                  </span>
                  <span className="mp-am-name">
                    {disconnectLabel ?? t("agentConnections.restore")}
                  </span>
                </button>
              )}
              {visibleSections.map(([group, rows]) => {
                const all = groups.get(group)!;
                const isFolded =
                  !agentMenu && !term && provider === null && folded.has(group);
                const count = all.filter((m) => selected.includes(m.id)).length;
                return (
                  <section key={group} className="mp-am-group">
                    {agentMenu ? (
                      group !== "native" &&
                      !term && (
                        <div className="mp-am-section-label">
                          <AccountLabel>{groupName(group)}</AccountLabel>
                        </div>
                      )
                    ) : (
                      <div className="mp-am-group-head">
                        <button
                          type="button"
                          className="mp-am-fold"
                          aria-expanded={!isFolded}
                          aria-label={accountText(groupName(group))}
                          onClick={() => {
                            setFolded((old) => {
                              const next = new Set(old);
                              next.has(group)
                                ? next.delete(group)
                                : next.add(group);
                              return next;
                            });
                            setArmed(null);
                          }}
                        >
                          <ChevronDown
                            size={10}
                            className={isFolded ? "folded" : ""}
                            aria-hidden
                          />
                          {groupIcon(group)}
                          <span>
                            <AccountLabel>{groupName(group)}</AccountLabel>
                          </span>
                          <small>
                            {count} / {all.length}
                          </small>
                        </button>
                        {visibility && (
                          <button
                            className="mp-am-group-all"
                            type="button"
                            aria-label={`${t(count === all.length ? "agentConnections.hideAll" : "agentConnections.showAll")} ${accountText(groupName(group))}`}
                            disabled={disabled}
                            onClick={() => setShown(all, count !== all.length)}
                          >
                            {t(
                              count === all.length
                                ? "agentConnections.hideAll"
                                : "agentConnections.showAll",
                            )}
                          </button>
                        )}
                      </div>
                    )}
                    {!isFolded && (
                      <div>
                        {rows.map((model) => {
                          const visible = selected.includes(model.id);
                          const disabledReason =
                            !readOnly && model.disabled && !visible
                              ? model.disabledReason
                              : undefined;
                          const Choice = readOnly ? "div" : "button";
                          return (
                            <Choice
                              type={readOnly ? undefined : "button"}
                              role={
                                readOnly
                                  ? "listitem"
                                  : visibility
                                    ? "menuitemcheckbox"
                                    : multiple
                                      ? "checkbox"
                                      : "radio"
                              }
                              aria-checked={readOnly ? undefined : visible}
                              aria-label={choiceLabel(model)}
                              key={model.id}
                              title={
                                disabledReason
                                  ? `${choiceLabel(model)} · ${disabledReason}`
                                  : choiceLabel(model)
                              }
                              data-model-choice={readOnly ? undefined : true}
                              className={`mp-am-row${visibility && !visible ? " off" : ""}`}
                              disabled={
                                readOnly
                                  ? undefined
                                  : disabled || model.disabled
                              }
                              onClick={
                                readOnly
                                  ? undefined
                                  : () => {
                                      if (!multiple && !visibility && visible) {
                                        onDismiss?.();
                                        return;
                                      }
                                      if (visibility && visible)
                                        setKept(
                                          (old) => new Set([...old, model.id]),
                                        );
                                      setArmed(null);
                                      onPick?.(model.id);
                                    }
                              }
                            >
                              <span className="mp-am-logo" aria-hidden>
                                {modelIcon(model)}
                              </span>
                              {agentMenu ? (
                                <span className="mp-am-words">
                                  <span className="mp-am-name">
                                    <AccountLabel>
                                      {modelName(model)}
                                    </AccountLabel>
                                  </span>
                                  {identityHint(model)}
                                  <span
                                    className={`mp-am-path${model.source === "native" ? " native" : ""}`}
                                  >
                                    {t(
                                      model.source === "native"
                                        ? "agentConnections.nativeConfiguration"
                                        : "agentConnections.viaVary",
                                    )}
                                  </span>
                                </span>
                              ) : (
                                <span className="mp-am-words">
                                  <span className="mp-am-name">
                                    <AccountLabel>
                                      {modelName(model)}
                                    </AccountLabel>
                                  </span>
                                  {identityHint(model)}
                                </span>
                              )}
                              {!agentMenu && model.contextWindow != null && (
                                <span className="mp-am-context">
                                  {context(model.contextWindow)}
                                </span>
                              )}
                              {disabledReason ? (
                                <span className="mp-am-disabled-reason">
                                  {disabledReason}
                                </span>
                              ) : (
                                !readOnly && (
                                  <span className="mp-am-check" aria-hidden>
                                    {visible && (
                                      <Check size={12} strokeWidth={1.9} />
                                    )}
                                  </span>
                                )
                              )}
                            </Choice>
                          );
                        })}
                      </div>
                    )}
                  </section>
                );
              })}
              {!visibleSections.length && (
                <p className="mp-am-empty">{t("modelPicker.empty")}</p>
              )}
            </>
          )}
        </div>
      </div>
      {agentMenu && description && (
        <p className="mp-am-menu-note" title={descriptionTitle}>
          {description}
        </p>
      )}
      {error && (
        <p role="alert" className="mp-am-error">
          {t(error)}
        </p>
      )}
      {saving && (
        <span role="status" className="sr-only">
          {t("modelPicker.saving")}
        </span>
      )}
      {visibility && (
        <footer className="mp-am-foot">
          {view === "order" ? (
            <>
              <span className="mp-am-order-hint">
                {t("agentConnections.modelOrderHint", { agent: name })}
              </span>
              <button
                type="button"
                disabled={disabled || !visibility.order?.length}
                onClick={() => visibility.onOrderChange([])}
              >
                {t("agentConnections.defaultModelOrder")}
              </button>
            </>
          ) : (
            <>
              {!armed && (
                <label
                  className="mp-am-only"
                  title={t(
                    visibility.only
                      ? "agentConnections.newModelsHidden"
                      : "agentConnections.newModelsShown",
                  )}
                >
                  <button
                    type="button"
                    role="switch"
                    aria-checked={visibility.only ?? false}
                    aria-label={t("agentConnections.onlyPicked")}
                    disabled={disabled}
                    onClick={() => visibility.onOnlyChange(!visibility.only)}
                  >
                    <i />
                  </button>
                  <span>{t("agentConnections.onlyPicked")}</span>
                </label>
              )}
              <span className="mp-am-spacer" />
              <button
                type="button"
                className={armed === "hide" ? "armed" : ""}
                disabled={disabled || !selected.length}
                onClick={() => bulk("hide")}
              >
                {t(
                  armed === "hide"
                    ? "agentConnections.confirmHideAll"
                    : "agentConnections.hideAll",
                  { count: selected.length },
                )}
              </button>
              <span aria-hidden>·</span>
              <button
                type="button"
                className={armed === "show" ? "armed" : ""}
                disabled={disabled || selected.length === models.length}
                onClick={() => bulk("show")}
              >
                {t(
                  armed === "show"
                    ? "agentConnections.confirmShowAll"
                    : "agentConnections.showAll",
                  { count: models.length - selected.length },
                )}
              </button>
            </>
          )}
        </footer>
      )}

      {multiple && !visibility && !readOnly && (
        <p className="mp-am-foot">
          {t("modelPicker.multiHint", { count: selected.length })}
        </p>
      )}
    </div>
  );
}
