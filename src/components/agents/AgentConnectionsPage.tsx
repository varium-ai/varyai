import { Fragment, useId, useMemo, useRef, useState } from "react";
import {
  skipToken,
  useMutation,
  useMutationState,
  useQueries,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import {
  closestCenter,
  DndContext,
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core";
import {
  arrayMove,
  SortableContext,
  sortableKeyboardCoordinates,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import {
  CheckCircle2,
  Gift,
  ChevronRight,
  ExternalLink,
  Play,
  RefreshCw,
  ChevronDown,
  PackageCheck,
  PackagePlus,
  Loader2,
  X,
} from "lucide-react";
import {
  agentConnectionsApi,
  type AgentConnection,
  type AgentModelControl,
  type CodexProxyIssue,
} from "@/lib/api/agentConnections";
import { SharedModelPicker } from "@/components/models/SharedModelPicker";
import { ModelPickerPopoverContent } from "@/components/models/ModelPickerPopoverContent";
import { AgentModelVisibility } from "./AgentModelVisibility";
import { TraeSyncControls } from "./TraeSyncControls";
import { SortableAgentRow } from "./SortableAgentRow";
import { WorkspaceDragOverlay } from "@/components/WorkspaceDragOverlay";
import { restrictWorkspaceSort } from "@/lib/workspaceSorting";
import {
  AgentCheckinDrawerExtension,
  AgentRowStatusExtension,
  hasAgentCheckinDrawer,
  hasAgentExtension,
  hasDirectoryRewardsExtension,
} from "./agentUiExtensions";
import { agentRewardsApi } from "@/lib/api/agent-rewards";
import { workbuddyCheckinApi } from "@/lib/api/workbuddy-checkin";
import { doubaoCheckinApi } from "@/lib/api/doubao-checkin";
import { intentRoutingApi } from "@/lib/api/intentRouting";
import { routingUpstreamsApi } from "@/lib/api/routingUpstreams";
import { withUpstreamIcons } from "@/components/providers/UpstreamIcon";
import { proxyApi } from "@/lib/api/proxy";
import { settingsApi } from "@/lib/api/settings";
import { isMac, isWindows } from "@/lib/platform";
import { useAgentUpdates, type InstallResult } from "@/hooks/useAgentUpdates";
import { useAgentInstallations } from "@/hooks/useAgentInstallations";
import {
  useWorkspaceEditing,
  type EditingState,
} from "@/hooks/useWorkspaceEditing";
import {
  AgentInstallButton,
  AgentInstallDialog,
  AgentUpdatesBar,
  AgentVersionTag,
} from "./AgentUpdates";
import {
  APP_ICON_NAME,
  MANAGED_APP_IDS,
  getAgentManifest,
  getWorkspaceAgentLabel,
} from "@/config/appConfig";
import { ProviderIcon } from "@/components/ProviderIcon";
import { Switch } from "@/components/ui/switch";
import { Button } from "@/components/ui/button";
import { SearchInput } from "@/components/ui/search-input";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { AppDialog } from "@/components/ui/app-dialog";
import type { AppId } from "@/lib/api";
import { Popover, PopoverTrigger } from "@/components/ui/popover";
import { SearchEmptyState } from "@/components/ui/search-empty-state";
import "./agent-directory.css";
import { AGENT_WEBSITES as websites } from "@/config/agentWebsites";

const installToastKind = {
  installed: "success",
  desktopInstalled: "success",
  repaired: "success",
  alreadyInstalled: "info",
  websiteOpened: "info",
  cancelled: "info",
  unverified: "warning",
  missingNode: "error",
  repairFailed: "error",
  checkFailed: "error",
  failed: "error",
  timedOut: "error",
} as const satisfies Record<
  InstallResult["outcome"],
  "success" | "info" | "warning" | "error"
>;

const orderStorageKey = "vary-agent-order";
const harnessRestartConfirmationKey = [
  "agent-restart-confirmed",
  "deepseek-harness",
] as const;

const recognizedConnectionErrors = new Set([
  "agentConnections.invalidConfig",
  "agentConnections.permissionDenied",
]);

function connectionErrorKey(
  app: AppId,
  cause: unknown,
  {
    includeNoModels = true,
    includeConflict = true,
  }: { includeNoModels?: boolean; includeConflict?: boolean } = {},
): string {
  if (typeof cause === "string") {
    if (
      recognizedConnectionErrors.has(cause) ||
      (app !== "bosagent" &&
        includeConflict &&
        cause === "agentConnections.conflict") ||
      (includeNoModels && cause === "agentConnections.noModels")
    ) {
      return cause;
    }
  }
  return "agentConnections.failed";
}

function readAgentOrder(): AppId[] {
  try {
    const saved: unknown = JSON.parse(
      localStorage.getItem(orderStorageKey) ?? "null",
    );
    if (Array.isArray(saved)) {
      const known = saved.filter((app): app is AppId =>
        MANAGED_APP_IDS.includes(app),
      );
      return [...new Set([...known, ...MANAGED_APP_IDS])];
    }
  } catch {
    // Unavailable storage and invalid saved values use the default order.
  }
  return [...MANAGED_APP_IDS];
}

type ConnectionOperation =
  | "connecting"
  | "disconnecting"
  | "reapplying"
  | "launching"
  | "restarting"
  | "visibility";
type DesktopActionMode = "launch" | "restart";
const nativePicker = (app: AppId | null) => {
  if (!app) return false;
  const manifest = getAgentManifest(app);
  return manifest
    ? manifest.capabilities.integration === "auditOnly"
    : app === "doubaowork";
};
const defaultModelUnsupported = (app: AppId | null) =>
  hasAgentExtension(app, "default-model-unsupported");
const hasDirectoryRewards = hasDirectoryRewardsExtension;
const modelControlApps = ["workbuddy", "workbuddy-ai", "qoder"] as const;
const needsModelControl = (app: AppId | null) => {
  if (!app) return false;
  const manifest = getAgentManifest(app);
  return manifest
    ? manifest.capabilities.defaultModel === "desktopHelper"
    : modelControlApps.some((known) => known === app);
};
const hybridDesktopApps = new Set<AppId>(["codex", "kimi", "hermes"]);
const isTrae = (app: AppId | null) => {
  if (!app) return false;
  const manifest = getAgentManifest(app);
  return manifest
    ? manifest.family === "trae"
    : app === "trae" || app === "trae-intl";
};

export function AgentConnectionsPage({
  onAddProvider,
  onEditingChange,
  compact = false,
  globalUpdates = false,
}: {
  onAddProvider?: () => void;
  onEditingChange?: (state: EditingState) => void;
  compact?: boolean;
  globalUpdates?: boolean;
}) {
  const { t } = useTranslation();
  const pageId = useId();
  const [search, setSearch] = useState("");
  const missingTab = useRef<HTMLButtonElement>(null);
  const installedTab = useRef<HTMLButtonElement>(null);
  const [installationTab, setInstallationTab] = useState("installed");
  const name = (app: AppId) => getWorkspaceAgentLabel(t, app);
  const client = useQueryClient();
  const { data: harnessRestartConfirmed } = useQuery<boolean>({
    queryKey: harnessRestartConfirmationKey,
    queryFn: skipToken,
    gcTime: Infinity,
  });
  const connections = useQueries({
    queries: MANAGED_APP_IDS.map((app) => ({
      queryKey: ["agent-connections", app],
      queryFn: () => agentConnectionsApi.get(app),
      refetchInterval: 5000,
    })),
  });
  const states = {
    data: connections.flatMap((query) => (query.data ? [query.data] : [])),
    isError: connections.some((query) => query.isError),
    isPending: connections.some((query) => query.isPending),
  };
  const installations = useAgentInstallations();
  const [rescanning, setRescanning] = useState(false);
  const rescanBusy = rescanning || installations.isFetching;
  const workbuddyCheckin = useQuery({
    queryKey: ["workbuddyCheckin", "accounts"],
    queryFn: workbuddyCheckinApi.accounts,
    enabled: !!installations.data?.workbuddy,
    staleTime: 60_000,
    refetchInterval: 60_000,
  });
  const [workbuddyAccountId, setWorkbuddyAccountId] = useState<string | null>(
    null,
  );
  const workbuddyAccount = workbuddyCheckin.data?.accounts.find(
    (account) =>
      account.id ===
      (workbuddyAccountId ?? workbuddyCheckin.data.accounts[0]?.id),
  );
  const doubaoCheckin = useQuery({
    queryKey: ["doubaoCheckin"],
    queryFn: doubaoCheckinApi.accounts,
    enabled: !!installations.data?.doubaowork,
    staleTime: 60_000,
    refetchInterval: 60_000,
  });
  const [doubaoAccountId, setDoubaoAccountId] = useState<string | null>(null);
  const doubaoAccount =
    doubaoCheckin.data?.accounts.find(
      (account) =>
        account.id ===
        (doubaoAccountId ??
          doubaoCheckin.data?.accounts.find((a) => a.current)?.id),
    ) ??
    (!doubaoCheckin.data?.connected
      ? doubaoCheckin.data?.accounts[0]
      : undefined);
  const rewardApps = MANAGED_APP_IDS.filter(hasDirectoryRewards);
  const rewards = useQueries({
    queries: rewardApps.map((app) => ({
      queryKey: ["agentRewards", app],
      queryFn: () => agentRewardsApi.status(app),
      enabled: !!installations.data?.[app],
      staleTime: 60_000,
      refetchInterval: 60_000,
    })),
  });
  const checkinLabel = (app: AppId) => {
    const autoEnabled =
      app === "workbuddy"
        ? (workbuddyCheckin.data?.nativeStatus?.autoConfigured ??
          workbuddyCheckin.data?.accounts.some(
            (account) => account.status.autoEnabled,
          ))
        : app === "doubaowork"
          ? (doubaoAccount?.autoEnabled ??
            doubaoCheckin.data?.autoConfigured ??
            (doubaoCheckin.data ? false : undefined))
          : hasDirectoryRewards(app)
            ? (rewards[rewardApps.indexOf(app)]?.data?.autoConfigured ??
              rewards[rewardApps.indexOf(app)]?.data?.autoEnabled)
            : undefined;
    return t(
      autoEnabled === undefined
        ? "agentRewards.title"
        : autoEnabled
          ? "agentRewards.autoLabel"
          : "agentRewards.manualLabel",
    );
  };
  const catalog = useQuery({
    queryKey: ["agent-model-catalog"],
    queryFn: agentConnectionsApi.models,
  });
  const upstreams = useQuery({
    queryKey: ["routing-upstreams"],
    queryFn: routingUpstreamsApi.list,
    staleTime: 30000,
  });
  const catalogModels = useMemo(
    () => withUpstreamIcons(catalog.data ?? [], upstreams.data),
    [catalog.data, upstreams.data],
  );
  const savedRoutingGroups = useQuery({
    queryKey: ["intent-routing-groups"],
    queryFn: intentRoutingApi.list,
    enabled:
      !catalog.isPending &&
      states.data.some(
        ({ enabled, model }) =>
          enabled &&
          model &&
          (model.startsWith("vary-auto/") || model.startsWith("auto/")) &&
          !catalog.data?.some(({ id }) => id === model),
      ),
  });
  const desktopVisibility = useQuery({
    queryKey: ["agent-model-visibility", "claude-desktop"],
    queryFn: () => agentConnectionsApi.modelVisibility("claude-desktop"),
    enabled:
      states.data?.some((state) => state.app === "claude-desktop") === true,
  });
  const modelControls = useQueries({
    queries: modelControlApps.map((app) => ({
      queryKey: ["agent-model-control", app],
      queryFn: () => agentConnectionsApi.modelControl(app),
      refetchInterval: (query: { state: { data?: AgentModelControl } }) =>
        query.state.data?.applying ? 1000 : 3000,
    })),
  });
  const nativeModels = useQuery({
    queryKey: ["agent-native-models"],
    queryFn: agentConnectionsApi.nativeModels,
    staleTime: 30_000,
    refetchInterval: 30_000,
  });
  const gateway = useQuery({
    queryKey: ["proxyStatus"],
    queryFn: proxyApi.getProxyStatus,
    refetchInterval: 5000,
  });
  const [codexProxyIssue, setCodexProxyIssue] =
    useState<CodexProxyIssue | null>(null);
  const codexConnection = connections[MANAGED_APP_IDS.indexOf("codex")];
  const codexProxyDiagnosticEnabled =
    !!codexConnection.data?.enabled &&
    !!codexConnection.data.configured &&
    !codexConnection.data.recoveryPending &&
    !codexConnection.data.configurationIssue &&
    !codexConnection.isError &&
    !codexConnection.isPending &&
    !gateway.isError &&
    !gateway.isPending &&
    !!gateway.data?.running;
  const [setup, setSetup] = useState<AppId | null>(null);
  const [selected, setSelected] = useState("");
  const [operations, setOperations] = useState<
    Partial<Record<AppId, ConnectionOperation>>
  >({});
  const operationLocks = useRef(new Set<AppId>());
  const busy = Object.keys(operations).length > 0;
  const [errors, setErrors] = useState<Partial<Record<AppId, string>>>({});
  function setError(app: AppId, error: string | null) {
    setErrors((current) => ({ ...current, [app]: error ?? undefined }));
  }
  function errorMessage(app: AppId | null) {
    const error = app ? errors[app] : undefined;
    return error ? (
      <p role="alert" className="text-sm text-destructive break-words">
        {t(error)}
      </p>
    ) : null;
  }
  const moreTools = useRef<HTMLDetailsElement>(null);
  const emptyTitleId = useId();
  const [expanded, setExpanded] = useState<AppId | null>(null);
  const [checkinApp, setCheckinApp] = useState<AppId | null>(null);
  const [openedCheckins, setOpenedCheckins] = useState<AppId[]>([]);
  const [appOrder, setAppOrder] = useState(readAgentOrder);
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 8 } }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  );
  const [picking, setPicking] = useState<AppId | null>(null);
  const [managingDesktopModels, setManagingDesktopModels] = useState(false);
  const [browsing, setBrowsing] = useState<AppId | null>(null);
  const [disconnecting, setDisconnecting] = useState<AppId | null>(null);
  const [restarting, setRestarting] = useState<{
    app: AppId;
    mode: DesktopActionMode;
  } | null>(null);
  const [desktopActionModes, setDesktopActionModes] = useState<
    Partial<Record<AppId, DesktopActionMode>>
  >({});
  const desktopActionModesRef = useRef<
    Partial<Record<AppId, DesktopActionMode>>
  >({});
  const [modelControlRequest, setModelControlRequest] = useState<{
    app: AppId;
    model: string;
  } | null>(null);
  const [authorizingModel, setAuthorizingModel] = useState(false);
  const updates = useAgentUpdates(
    MANAGED_APP_IDS.filter((app) => installations.data?.[app]),
    ({ app, outcome, failureReason }) => {
      const message =
        outcome === "failed" && failureReason
          ? t("agentInstall.failedReason", {
              app: name(app),
              reason: t(`agentInstall.failureReasons.${failureReason}`),
            })
          : t(`agentInstall.${outcome}`, { app: name(app) });
      toast[installToastKind[outcome]](message);
    },
  );
  // Mutation-cache state survives navigation while native operations continue.
  const pendingDisconnects = useMutationState({
    filters: {
      mutationKey: ["agent-disconnect"],
      exact: true,
      status: "pending",
    },
    select: (mutation) => mutation.state.variables as AppId,
  });
  const pendingRestarts = useMutationState({
    filters: { mutationKey: ["agent-restart"], exact: true, status: "pending" },
    select: (mutation) => mutation.state.variables as AppId,
  });
  const rowOperation = (app: AppId): ConnectionOperation | undefined =>
    pendingDisconnects.includes(app)
      ? "disconnecting"
      : pendingRestarts.includes(app)
        ? desktopActionModes[app] === "launch"
          ? "launching"
          : "restarting"
        : operations[app];
  const rowBusy = (app: AppId | null) =>
    app !== null && (!!rowOperation(app) || updates.isBusy(app));
  useWorkspaceEditing(false, !!busy || authorizingModel, onEditingChange);
  function beginOperation(app: AppId, operation: ConnectionOperation) {
    if (rowBusy(app) || operationLocks.current.has(app)) return false;
    operationLocks.current.add(app);
    setOperations((current) => ({ ...current, [app]: operation }));
    return true;
  }
  function endOperation(app: AppId) {
    operationLocks.current.delete(app);
    setOperations((current) => {
      const next = { ...current };
      delete next[app];
      return next;
    });
  }
  async function rescanInstallations() {
    if (rescanBusy) return;
    setRescanning(true);
    try {
      await Promise.all(
        [
          "agent-installations",
          "agent-cli-version",
          "agent-native-models",
          "agent-desktop-versions",
        ].map((key) => client.invalidateQueries({ queryKey: [key] })),
      );
      toast.success(t("agentConnections.rescanSuccess"));
    } catch {
      toast.error(t("agentConnections.rescanFailed"));
    } finally {
      setRescanning(false);
    }
  }
  function browseTools() {
    if (!compact) {
      setInstallationTab("notInstalled");
      missingTab.current?.focus();
      return;
    }
    const details = moreTools.current;
    if (!details) return;
    details.open = true;
    details.querySelector("summary")?.focus();
  }
  function refreshConnectionViews(reapply = false, applied?: AppId) {
    // Configuration writes are complete; optional observations must not hold a row locked.
    void Promise.allSettled(
      [
        "agent-connections",
        "agent-installations",
        "agent-native-models",
        "agent-model-control",
        "proxyStatus",
        "intent-routing-client",
        ...(reapply ? ["agent-model-catalog"] : []),
      ].map((key) => client.invalidateQueries({ queryKey: [key] })),
    );
    if (applied && applied !== "doubaowork") {
      const connectionRefetch = connections[
        MANAGED_APP_IDS.indexOf(applied)
      ].refetch({ cancelRefetch: false });
      const modelControlIndex = needsModelControl(applied)
        ? modelControlApps.findIndex((known) => known === applied)
        : -1;
      const modelControlRefetch =
        modelControlIndex >= 0
          ? modelControls[modelControlIndex].refetch({ cancelRefetch: false })
          : Promise.resolve(undefined);
      void Promise.all([connectionRefetch, modelControlRefetch]).then(
        ([{ data, isSuccess }, mcResult]) => {
          if (
            !isSuccess ||
            data?.app !== applied ||
            !data.enabled ||
            !data.configured ||
            data.recoveryPending
          ) {
            return;
          }
          const needsModelAction =
            needsModelControl(applied) &&
            (data.desktopState === "stopped" ||
              data.desktopState === "current") &&
            !!mcResult?.isSuccess &&
            !!mcResult.data?.authorized &&
            !!mcResult.data?.pending &&
            !mcResult.data?.applying;
          if (data.desktopState === "restart_required" || needsModelAction) {
            const mode: DesktopActionMode =
              data.desktopState === "stopped" ? "launch" : "restart";
            setRestarting((current) => current ?? { app: applied, mode });
          }
        },
      );
    }
  }
  function recordConfigurationChange(app: AppId) {
    if (app === "deepseek-harness") {
      client.setQueryData(harnessRestartConfirmationKey, false);
    }
  }
  async function reapply(app: AppId) {
    if (!beginOperation(app, "reapplying")) return;
    setError(app, null);
    let applied = false;
    try {
      await agentConnectionsApi.reapply(app);
      recordConfigurationChange(app);
      applied = true;
      toast.success(`${name(app)}: ${t("agentConnections.reapplySubmitted")}`, {
        closeButton: true,
        duration: 8000,
      });
    } catch (cause) {
      toast.error(`${name(app)}: ${t(connectionErrorKey(app, cause))}`, {
        closeButton: true,
        duration: 8000,
      });
    } finally {
      refreshConnectionViews(true, applied ? app : undefined);
      endOperation(app);
    }
  }
  async function apply(
    app: AppId,
    enabled: boolean,
    model = selected || catalog.data?.[0]?.id || null,
  ) {
    if (!beginOperation(app, enabled ? "connecting" : "disconnecting")) return;
    setError(app, null);
    let applied = false;
    try {
      await agentConnectionsApi.set(app, enabled, enabled ? model : null);
      recordConfigurationChange(app);
      applied = enabled;
      if (enabled) {
        toast.success(
          `${name(app)}: ${t(
            needsModelControl(app) || app === "claude-desktop" || isTrae(app)
              ? "agentConnections.restartHint"
              : "agentConnections.sessionHint",
          )}`,
          { closeButton: true, duration: 8000 },
        );
      }
      setSetup((current) => (current === app ? null : current));
      setPicking((current) => (current === app ? null : current));
      setDisconnecting((current) => (current === app ? null : current));
      return true;
    } catch (cause) {
      const key = connectionErrorKey(app, cause, { includeNoModels: enabled });
      if (
        key === "agentConnections.noModels" ||
        setup === app ||
        modelControlRequest?.app === app
      ) {
        setError(app, key);
      } else {
        toast.error(`${name(app)}: ${t(key)}`);
      }
      return false;
    } finally {
      refreshConnectionViews(false, applied ? app : undefined);
      endOperation(app);
    }
  }
  async function pickModel(app: AppId, model: string) {
    if (needsModelControl(app)) {
      const control =
        modelControls[modelControlApps.findIndex((known) => known === app)];
      if (control.isPending || control.isError) {
        toast.error(
          `${name(app)}: ${t("agentConnections.modelControlUnavailable")}`,
        );
        return;
      }
      if (!control.data?.authorized) {
        setPicking(null);
        setError(app, null);
        setModelControlRequest({ app, model });
        return;
      }
      await apply(app, true, model);
      return;
    }
    await apply(app, true, model);
  }
  async function authorizeModel() {
    if (!modelControlRequest || authorizingModel) return;
    const { app, model } = modelControlRequest;
    setAuthorizingModel(true);
    setError(app, null);
    try {
      await agentConnectionsApi.authorizeModelControl(app, true);
      if (await apply(app, true, model)) {
        setModelControlRequest(null);
      }
    } catch {
      setError(app, "agentConnections.modelControlUnavailable");
    } finally {
      setAuthorizingModel(false);
      refreshConnectionViews();
    }
  }
  const disconnectMutation = useMutation({
    mutationKey: ["agent-disconnect"],
    mutationFn: (app: AppId) => agentConnectionsApi.set(app, false, null),
    retry: false,
    onSuccess: (_data, app) => recordConfigurationChange(app),
    onError: (cause, app) => {
      const errorKey = connectionErrorKey(app, cause, {
        includeNoModels: false,
        includeConflict: false,
      });
      toast.error(`${name(app)}: ${t(errorKey)}`);
    },
    onSettled: (_data, _error, app) => {
      refreshConnectionViews();
      operationLocks.current.delete(app);
    },
  });
  function disconnect(app: AppId) {
    if (rowBusy(app) || operationLocks.current.has(app)) return;
    operationLocks.current.add(app);
    setError(app, null);
    setDisconnecting(null);
    disconnectMutation.mutate(app);
  }
  const restartMutation = useMutation({
    mutationKey: ["agent-restart"],
    mutationFn: (app: AppId) => agentConnectionsApi.restart(app, true),
    retry: false,
    onSuccess: async (_data, app) => {
      if (app === "deepseek-harness") {
        const queryKey = ["agent-connections", app];
        await client.cancelQueries({ queryKey, exact: true });
        client.setQueryData(harnessRestartConfirmationKey, true);
        client.setQueryData<AgentConnection>(queryKey, (state) =>
          state
            ? { ...state, restartRequired: false, desktopState: "current" }
            : state,
        );
        return;
      }
      client.setQueryData<AgentConnection>(
        ["agent-connections", app],
        (state) =>
          state && state.desktopState === "stopped"
            ? { ...state, desktopState: "current" }
            : state,
      );
      if (needsModelControl(app)) {
        client.setQueryData<AgentModelControl>(
          ["agent-model-control", app],
          (mc) => (mc?.pending ? { ...mc, applying: true } : mc),
        );
      }
    },
    onError: (cause: unknown, app) => {
      const mode = desktopActionModesRef.current[app] ?? "restart";
      const allowed = [
        "agentConnections.restartBlocked",
        "agentConnections.restartUnsupported",
        "agentConnections.restartQuitFailed",
        "agentConnections.restartOpenFailed",
      ];
      const message =
        typeof cause === "string" && allowed.includes(cause)
          ? cause
          : mode === "launch"
            ? "agentConnections.launchFailed"
            : "agentConnections.restartFailed";
      toast.error(t(message, { app: name(app) }));
    },
    onSettled: (_data, _error, app) => {
      delete desktopActionModesRef.current[app];
      setDesktopActionModes((current) => {
        if (!(app in current)) return current;
        const next = { ...current };
        delete next[app];
        return next;
      });
      refreshConnectionViews();
      operationLocks.current.delete(app);
    },
  });
  function restart(app: AppId, mode: DesktopActionMode = "restart") {
    if (rowBusy(app) || operationLocks.current.has(app)) return;
    operationLocks.current.add(app);
    desktopActionModesRef.current[app] = mode;
    setDesktopActionModes((current) => ({ ...current, [app]: mode }));
    setError(app, null);
    setRestarting(null);
    restartMutation.mutate(app);
  }
  async function launchDoubao(enabled: boolean) {
    if (!beginOperation("doubaowork", "connecting")) return;
    setError("doubaowork", null);
    try {
      if (!enabled) await agentConnectionsApi.set("doubaowork", true, null);
      await proxyApi.launchDoubaoWorkForAudit();
    } catch (cause) {
      const allowed = [
        "homeAudit.doubaoQuitFirst",
        "homeAudit.doubaoNotInstalled",
        "homeAudit.doubaoPlatform",
      ];
      toast.error(
        t(
          typeof cause === "string" && allowed.includes(cause)
            ? cause
            : "homeAudit.doubaoLaunchFailed",
        ),
      );
    } finally {
      refreshConnectionViews();
      endOperation("doubaowork");
    }
  }
  function openSetup(app: AppId) {
    setSetup(app);
    setError(app, null);
    setSelected(
      states.data?.find((state) => state.app === app)?.model ??
        catalog.data?.[0]?.id ??
        "",
    );
    void client.invalidateQueries({ queryKey: ["agent-model-catalog"] });
  }
  function connect(app: AppId) {
    if (!MANAGED_APP_IDS.includes(app)) return;
    const state = states.data?.find((entry) => entry.app === app);
    if (
      !state?.enabled &&
      state?.recoveryPending &&
      state.recoveryReason === "configuration_changed"
    ) {
      // Explicitly reconnect against the externally edited baseline. Polling
      // must never reapply our old receipt or change another manager's config.
      void reapply(app);
      return;
    }
    if (app === "doubaowork") {
      void apply(app, true, null);
      return;
    }
    if (!catalog.data?.length || catalog.isError) return openSetup(app);
    const previous = states.data?.find((state) => state.app === app)?.model;
    const model = catalog.data.some((entry) => entry.id === previous)
      ? previous
      : catalog.data[0].id;
    void apply(app, true, model);
  }
  const hasSavedConnection = (app: AppId) =>
    states.data.some(
      (state) =>
        state.app === app &&
        (state.enabled ||
          state.recoveryPending ||
          state.desktopState === "restart_required" ||
          state.reloadState === "stale_catalog" ||
          state.reloadState === "failed"),
    );
  const shown = appOrder.filter(
    (app) =>
      installations.data?.[app] !== false &&
      (installations.data?.[app] || hasSavedConnection(app)),
  );
  const connectionRank = (app: AppId) => {
    const query = connections[MANAGED_APP_IDS.indexOf(app)];
    return query.data?.enabled ? 2 : query.isPending || query.isError ? 1 : 0;
  };
  if (compact) shown.sort((a, b) => connectionRank(b) - connectionRank(a));
  const other = MANAGED_APP_IDS.filter((app) => !shown.includes(app));
  const searchTerm = search.trim().toLocaleLowerCase();
  const filtered = !compact && searchTerm !== "";
  const matchesName = (app: AppId) =>
    app.includes(searchTerm) ||
    name(app).toLocaleLowerCase().includes(searchTerm);
  const visible = filtered ? shown.filter(matchesName) : shown;
  const available = filtered ? other.filter(matchesName) : other;
  const sortableVisible =
    !compact && !filtered
      ? visible.filter((app) => {
          const query = connections[MANAGED_APP_IDS.indexOf(app)];
          return !query.isPending || query.data !== undefined;
        })
      : [];
  function reorder({ active, over }: DragEndEvent) {
    if (
      compact ||
      filtered ||
      !over ||
      active.id === over.id ||
      !shown.includes(active.id as AppId) ||
      !shown.includes(over.id as AppId)
    )
      return;
    const next = arrayMove(
      appOrder,
      appOrder.indexOf(active.id as AppId),
      appOrder.indexOf(over.id as AppId),
    );
    setAppOrder(next);
    try {
      // Keep undetected tools so a rescan restores their saved positions.
      localStorage.setItem(orderStorageKey, JSON.stringify(next));
    } catch {
      // Sorting remains available for this session when storage is unavailable.
    }
  }
  const announcePosition = (id: string | number, overId: string | number) =>
    t("agentConnections.sorting.position", {
      app: name(id as AppId),
      position: shown.indexOf(overId as AppId) + 1,
      count: shown.length,
    });
  function installButton(app: AppId) {
    const website = websites[app];
    const repair =
      app === "codex" && !!updates.cli.get(app)?.codex_missing_platform_package;
    const canInstall =
      repair ||
      !!updates.installTasks[app] ||
      (!installations.isError && installations.data?.[app] === false);
    return website && canInstall ? (
      <AgentInstallButton
        app={app}
        updates={updates}
        disabled={rowBusy(app)}
        repair={repair}
        onSelect={() => updates.requestInstall(app, website, repair)}
      />
    ) : null;
  }
  function websiteButton(app: AppId) {
    const website = websites[app];
    return website ? (
      <Button
        size="sm"
        variant="ghost"
        onClick={() => {
          void settingsApi
            .openExternal(website)
            .catch(() =>
              toast.error(`${name(app)}: ${t("agentConnections.failed")}`),
            );
        }}
      >
        <ExternalLink className="mr-2 h-3 w-3" />
        {t("agentConnections.website")}
      </Button>
    ) : null;
  }
  function row(app: AppId) {
    const supportsConnection = MANAGED_APP_IDS.includes(app);
    const operation = rowOperation(app);
    const connection = connections[MANAGED_APP_IDS.indexOf(app)];
    const state = connection.data;
    const enabled = !!state?.enabled;
    const orphaned = app === "codex" && state?.recoveryReason === "orphaned";
    const inactiveCodexIntent =
      app === "codex" &&
      state?.enabled === false &&
      state.recoveryReason === "connection_inactive";
    const reloadStatus =
      app !== "codex"
        ? null
        : state?.reloadState === "failed"
          ? enabled
            ? "reloadFailed"
            : "disconnectedReloadFailed"
          : !enabled
            ? null
            : state?.reloadState === "waiting_for_idle"
              ? "waitingForIdle"
              : state?.reloadState === "restarting"
                ? "reloading"
                : state?.reloadState === "stale_catalog"
                  ? "catalogStale"
                  : null;
    const desktopRestart = state?.desktopState === "restart_required";
    const modelControl = needsModelControl(app)
      ? modelControls[modelControlApps.findIndex((known) => known === app)]
          ?.data
      : undefined;
    const modelControlApplying =
      !!modelControl?.pending &&
      !!modelControl?.applying &&
      !desktopRestart &&
      state?.desktopState !== "stopped";
    const codexReloadRestart =
      app === "codex" &&
      !state?.recoveryPending &&
      (state?.reloadState === "stale_catalog" ||
        state?.reloadState === "failed" ||
        state?.reloadState === "waiting_for_idle");
    const canRestart =
      supportsConnection &&
      app !== "doubaowork" &&
      !!state &&
      (enabled
        ? state.restartRequired ||
          desktopRestart ||
          codexReloadRestart ||
          (!!modelControl?.pending && !modelControlApplying)
        : app !== "codex" && desktopRestart);
    const native = nativeModels.data?.find((model) => model.app === app);
    const nativeAvailable = native?.available && !nativeModels.isError;
    const nativeModel =
      app === "opencode"
        ? native?.model?.replace(/^[^/]+\//, "")
        : native?.model;
    const hasNativeModelQuery =
      supportsConnection &&
      !nativePicker(app) &&
      !defaultModelUnsupported(app) &&
      !needsModelControl(app) &&
      !isTrae(app);
    const nativeLabel = nativeAvailable
      ? (nativeModel ?? t("agentConnections.nativeDefault"))
      : t(
          nativeModels.isPending && hasNativeModelQuery
            ? "common.loading"
            : "agentConnections.nativeUnavailable",
        );
    const isOpaqueInternalModel =
      !!state?.model &&
      (state.model.startsWith("vary-provider/") ||
        state.model.startsWith("vary-auto/") ||
        state.model.startsWith("auto/"));
    const matchedCatalogName =
      catalog.data?.find((model) => model.id === state?.model)?.name ??
      savedRoutingGroups.data?.groups.find(
        (group) =>
          (group.modelAlias ?? `vary-auto/${group.id}`) === state?.model,
      )?.name;
    const currentModel = defaultModelUnsupported(app)
      ? t("agentConnections.defaultModelUnsupported")
      : connection.isPending
        ? t("common.loading")
        : needsModelControl(app) && (!enabled || !modelControl?.authorized)
          ? t("agentConnections.nativeDefault")
          : enabled
            ? (matchedCatalogName ??
              (isOpaqueInternalModel
                ? catalog.isPending || savedRoutingGroups.isFetching
                  ? t("common.loading")
                  : t("agentConnections.pickModel")
                : state?.model) ??
              t("agentConnections.pickModel"))
            : nativeLabel;
    const detailsId = `${pageId}-${app}-details`;
    const doubaoLauncher = app === "doubaowork" && !state?.configured && (
      <Button
        size="sm"
        disabled={rowBusy(app) || connection.isPending || connection.isError}
        onClick={() => void launchDoubao(enabled)}
      >
        {t(
          state?.desktopState === "current" ||
            state?.desktopState === "restart_required"
            ? "homeAudit.doubaoRestart"
            : "homeAudit.doubaoLaunch",
        )}
      </Button>
    );
    const traeStopped = isTrae(app) && state?.desktopState === "stopped";
    const status =
      connection.isPending || (enabled && gateway.isPending)
        ? "checking"
        : connection.isError
          ? "unavailable"
          : state?.recoveryPending
            ? state.recoveryReason === "catalog_pending"
              ? "catalogPending"
              : state.configurationIssue
                ? state.configurationIssue
                : state.recoveryReason === "bridge_setup_required"
                  ? "bridgeSetupRequired"
                  : state.recoveryReason === "bridge_selection_pending"
                    ? "bridgeSelectionPending"
                    : state.recoveryReason === "bridge_sign_in_required"
                      ? "bridgeSignInRequired"
                      : state.recoveryReason === "bridge_foreign_conflict"
                        ? "bridgeForeignConflict"
                        : state.recoveryReason === "bridge_model_rejected"
                          ? "bridgeModelRejected"
                          : state.recoveryReason === "bridge_pending"
                            ? enabled
                              ? "bridgePending"
                              : "bridgeCleanupPending"
                            : state.recoveryReason === "connection_inactive"
                              ? gateway.data?.running
                                ? "inactive"
                                : "gatewayStopped"
                              : state.recoveryReason === "orphaned"
                                ? "orphaned"
                                : "recovery"
            : app === "codex" && codexProxyDiagnosticEnabled && codexProxyIssue
              ? "codexProxyBlocked"
              : reloadStatus
                ? reloadStatus
                : enabled && modelControl?.pending && !desktopRestart
                  ? state?.desktopState === "stopped"
                    ? "modelControlLaunchRequired"
                    : modelControlApplying
                      ? "modelControlApplying"
                      : "modelControlPending"
                  : enabled && canRestart
                    ? "restartRequired"
                    : enabled
                      ? gateway.isError
                        ? "unavailable"
                        : gateway.data?.running
                          ? state?.configured
                            ? app === "doubaowork"
                              ? "auditConnected"
                              : state.desktopState === "restart_required"
                                ? "restartRequired"
                                : "configured"
                            : app === "doubaowork"
                              ? "auditWaiting"
                              : "recovery"
                          : "gatewayStopped"
                      : supportsConnection
                        ? "off"
                        : "unavailable";
    const displayStatus =
      traeStopped &&
      (status === "configured" ||
        status === "gatewayStopped" ||
        status === "bridgePending" ||
        status === "bridgeSelectionPending")
        ? "desktopStopped"
        : isTrae(app) &&
            state?.desktopState === "restart_required" &&
            (status === "bridgePending" || status === "bridgeSelectionPending")
          ? "restartRequired"
          : status;
    const statusLabel = t(
      `agentConnections.states.${operation && operation !== "visibility" ? operation : displayStatus}`,
      { app: name(app) },
    );
    const traeLoading =
      isTrae(app) &&
      (operation === "connecting" ||
        operation === "reapplying" ||
        (!operation &&
          !traeStopped &&
          (displayStatus === "bridgePending" ||
            displayStatus === "bridgeCleanupPending")));
    const statusLoading =
      traeLoading || (!operation && status === "modelControlApplying");
    const bypassed = status === "recovery";
    const ready =
      !compact &&
      !operation &&
      (displayStatus === "configured" || displayStatus === "auditConnected");
    const reapplyButton = supportsConnection &&
      state?.recoveryPending &&
      !["bridge_pending", "bridge_selection_pending"].includes(
        state.recoveryReason ?? "",
      ) &&
      !connection.isError && (
        <button
          type="button"
          className={`mp-agent-fix${bypassed ? " mp-agent-reconnect" : ""}`}
          aria-label={t("agentConnections.reapply")}
          title={t(
            isTrae(app)
              ? "agentConnections.bridgeHint"
              : "agentConnections.reapplyHint",
            { app: name(app) },
          )}
          disabled={rowBusy(app) || catalog.isPending}
          onClick={() => void reapply(app)}
        >
          <RefreshCw
            size={11}
            className={
              operation === "reapplying"
                ? "animate-spin motion-reduce:animate-none"
                : ""
            }
          />
          <span>{t("agentConnections.reapply")}</span>
        </button>
      );
    const modelCatalog = isTrae(app) ? (
      <Popover
        open={browsing === app}
        onOpenChange={(open) => setBrowsing(open ? app : null)}
      >
        <PopoverTrigger asChild>
          <button
            type="button"
            className="mp-agent-start"
            disabled={rowBusy(app) || catalog.isPending}
            aria-label={`${t("agentConnections.modelList")} ${name(app)}`}
          >
            <span>
              {catalog.isError
                ? t("agentConnections.failed")
                : catalog.isPending
                  ? t("common.loading")
                  : t("agentConnections.allModels", {
                      count: catalog.data?.length ?? 0,
                    })}
            </span>
            <ChevronDown size={11} />
          </button>
        </PopoverTrigger>
        <ModelPickerPopoverContent
          onDismiss={() => setBrowsing(null)}
          aria-label={t("agentConnections.modelListTitle", {
            agent: name(app),
          })}
        >
          <SharedModelPicker
            models={catalog.isError ? [] : catalogModels}
            selected={catalog.data?.map((model) => model.id) ?? []}
            readOnly
            title={t("agentConnections.modelListTitle", {
              agent: name(app),
            })}
            description={t(
              !enabled
                ? "agentConnections.nativeCatalogDisconnectedHint"
                : isTrae(app) && state?.recoveryReason === "bridge_pending"
                  ? "agentConnections.nativeCatalogPendingHint"
                  : "agentConnections.nativeCatalogHint",
            )}
            error={catalog.isError ? t("agentConnections.failed") : undefined}
          />
        </ModelPickerPopoverContent>
      </Popover>
    ) : null;
    const rewardQuery = hasDirectoryRewards(app)
      ? rewards[rewardApps.indexOf(app)]
      : undefined;
    const rewardStatus = rewardQuery?.data;
    const checkinStatuses =
      app === "workbuddy"
        ? workbuddyCheckin.data?.accounts.length
          ? workbuddyCheckin.data.accounts.map((account) => account.status)
          : workbuddyCheckin.data
            ? [workbuddyCheckin.data.nativeStatus]
            : []
        : app === "doubaowork"
          ? doubaoAccount
            ? [doubaoAccount]
            : []
          : rewardStatus
            ? [rewardStatus]
            : [];
    const activityQuery =
      app === "workbuddy"
        ? workbuddyCheckin
        : app === "doubaowork"
          ? doubaoCheckin
          : rewardQuery;
    const activityStatus =
      app === "workbuddy"
        ? (workbuddyAccount?.status ?? workbuddyCheckin.data?.nativeStatus)
        : app === "doubaowork"
          ? (doubaoAccount ?? doubaoCheckin.data)
          : rewardStatus;
    const checkinInactive =
      !activityQuery?.isError &&
      activityStatus?.outcome === "inactive" &&
      !("savedOutcome" in activityStatus && activityStatus.savedOutcome);
    const checkinComplete =
      checkinStatuses.length > 0 &&
      checkinStatuses.every((status) =>
        ["claimed", "already_checked"].includes(
          ("savedOutcome" in status ? status.savedOutcome : null) ??
            status.outcome,
        ),
      );
    const checkinCredit =
      checkinComplete &&
      checkinStatuses.every((status) => status.credit != null)
        ? checkinStatuses.reduce((sum, status) => sum + (status.credit ?? 0), 0)
        : null;
    const checkinTriggerLabel = checkinInactive
      ? t("agentRewards.noActivity")
      : checkinLabel(app);
    const checkinTrigger = hasAgentCheckinDrawer(app) && (
      <button
        type="button"
        className="mp-agent-start mp-agent-checkin-trigger"
        data-complete={checkinComplete}
        data-inactive={checkinInactive}
        aria-label={`${checkinTriggerLabel} ${name(app)}`}
        aria-describedby={`${detailsId}-checkin-summary`}
        aria-expanded={checkinApp === app}
        aria-controls={`${detailsId}-checkin`}
        onClick={() => {
          setOpenedCheckins((previous) =>
            previous.includes(app) ? previous : [...previous, app],
          );
          setCheckinApp((previous) => (previous === app ? null : app));
        }}
      >
        {checkinComplete ? (
          <CheckCircle2 size={14} aria-hidden="true" />
        ) : (
          <Gift size={14} aria-hidden="true" />
        )}
        <span id={`${detailsId}-checkin-summary`}>
          {t("dailyCheckin.title")} ·{" "}
          {checkinComplete
            ? t(
                checkinCredit != null
                  ? "dailyCheckin.todayReward"
                  : "dailyCheckin.todayChecked",
                { credit: checkinCredit },
              )
            : checkinTriggerLabel}
        </span>
        {checkinComplete && (
          <span className="sr-only">{checkinLabel(app)}</span>
        )}
        <ChevronDown size={11} aria-hidden="true" />
      </button>
    );
    const canRestartHarnessManually =
      app === "deepseek-harness" &&
      !harnessRestartConfirmed &&
      !!state &&
      !state.recoveryPending &&
      (enabled
        ? state.desktopState === "current" ||
          state.desktopState === "stopped" ||
          ((state.desktopState == null || state.desktopState === "unknown") &&
            !!installations.data?.[app] &&
            (isMac() || isWindows()))
        : harnessRestartConfirmed === false &&
          (state.desktopState === "current" ||
            ((state.desktopState == null || state.desktopState === "unknown") &&
              !!installations.data?.[app] &&
              (isMac() || isWindows()))));
    const desktopVersionInfo = updates.desktop?.[app];
    const desktopInstalledForLaunch = hybridDesktopApps.has(app)
      ? desktopVersionInfo?.installed === true &&
        desktopVersionInfo.source === "desktop"
      : !(
          desktopVersionInfo?.supported === true &&
          desktopVersionInfo.installed === false
        );
    const canLaunchStoppedDesktop =
      supportsConnection &&
      app !== "doubaowork" &&
      app !== "deepseek-harness" &&
      !!state &&
      (enabled || isTrae(app)) &&
      (!state.recoveryPending || isTrae(app)) &&
      state.desktopState === "stopped" &&
      desktopInstalledForLaunch;
    const desktopActionBusy =
      operation === "restarting" || operation === "launching";
    const desktopActionMode: DesktopActionMode =
      operation === "launching" ||
      (operation !== "restarting" && state?.desktopState === "stopped")
        ? "launch"
        : "restart";
    const restartButton = app !== "doubaowork" &&
      !(
        (app === "t3code" || app === "deepseek-harness") &&
        desktopVersionInfo?.source === "cli"
      ) &&
      (desktopActionBusy ||
        ((canRestart || canRestartHarnessManually || canLaunchStoppedDesktop) &&
          !connection.isError)) && (
        <button
          type="button"
          className="mp-agent-fix"
          aria-label={t(
            desktopActionMode === "launch"
              ? "agentConnections.launch"
              : "agentConnections.restart",
          )}
          title={
            enabled ||
            canRestartHarnessManually ||
            desktopActionMode === "launch"
              ? undefined
              : t("agentConnections.states.restoredRestartRequired")
          }
          aria-busy={desktopActionBusy}
          disabled={rowBusy(app)}
          onClick={() => {
            setError(app, null);
            setRestarting({ app, mode: desktopActionMode });
          }}
        >
          {desktopActionMode === "launch" ? (
            desktopActionBusy ? (
              <Loader2
                size={11}
                aria-hidden="true"
                className="animate-spin motion-reduce:animate-none"
              />
            ) : (
              <Play size={11} aria-hidden="true" />
            )
          ) : (
            <RefreshCw
              size={11}
              aria-hidden="true"
              className={
                desktopActionBusy
                  ? "animate-spin motion-reduce:animate-none"
                  : ""
              }
            />
          )}
          <span>
            {t(
              desktopActionMode === "launch"
                ? "agentConnections.launch"
                : "agentConnections.restart",
            )}
          </span>
        </button>
      );
    const actions = (
      <>
        {!compact && checkinTrigger}
        {nativePicker(app) && (
          <span className="mp-agent-note">
            {t("agentConnections.auditOnly")}
          </span>
        )}
        {installButton(app)}
        {!bypassed && reapplyButton}
        <AgentRowStatusExtension
          app={app}
          gatewayKey={`${gateway.data?.address}:${gateway.data?.port}`}
          codexProxyDiagnosticEnabled={codexProxyDiagnosticEnabled}
          busy={rowBusy(app)}
          suspended={
            !!setup ||
            !!disconnecting ||
            !!picking ||
            !!browsing ||
            !!restarting ||
            !!modelControlRequest ||
            !!updates.pending ||
            !!updates.installTarget
          }
          onCodexIssueChange={setCodexProxyIssue}
          onDisconnectCodex={() => setDisconnecting("codex")}
        />
        {compact && enabled && restartButton}
      </>
    );
    const version = !compact && !globalUpdates && (
      <AgentVersionTag app={app} updates={updates} disabled={rowBusy(app)} />
    );
    return (
      <SortableAgentRow
        key={app}
        app={app}
        name={name(app)}
        sortable={!compact && !filtered}
        className={`mp-agent-row${compact ? (expanded === app ? " expanded" : "") : " agent-list-row"}`}
        aria-label={t(`apps.${app}`)}
        onClick={
          compact
            ? (event) => {
                if (
                  event.currentTarget.contains(event.target as Node) &&
                  !(event.target as Element).closest(
                    "button, a, input, label, select, textarea, [role='button'], [role='switch'], [role='combobox'], .mp-agent-expanded, .mp-agent-checkin",
                  ) &&
                  window.getSelection()?.isCollapsed !== false
                )
                  setExpanded(expanded === app ? null : app);
              }
            : undefined
        }
      >
        <div className="mp-agent-icon">
          <ProviderIcon
            icon={APP_ICON_NAME[app]}
            name={t(`apps.${app}`)}
            size={compact ? 22 : 32}
          />
        </div>
        <div className="mp-agent-who">
          <div className="mp-agent-name">
            <h2>{name(app)}</h2>
            {!compact && enabled && restartButton}
            {version}
            {actions}
          </div>
          <p
            className={`mp-agent-status ${bypassed || status === "unavailable" || status === "codexProxyBlocked" ? "bad" : status === "checking" ? "checking" : ready ? "agent-list-ready" : enabled || operation ? "wait" : ""}`}
            role="status"
            aria-atomic="true"
            title={statusLabel}
          >
            {statusLoading ? (
              <Loader2
                size={11}
                className="shrink-0 motion-safe:animate-spin"
                aria-hidden="true"
              />
            ) : bypassed ? (
              <X size={13} strokeWidth={3} aria-hidden="true" />
            ) : (
              <span className="mp-agent-dot" aria-hidden="true" />
            )}
            <span className="mp-agent-status-text">{statusLabel}</span>
            {!enabled && restartButton}
            {bypassed && reapplyButton}
          </p>
        </div>
        {compact && (
          <span className="mp-agent-summary-model" title={currentModel}>
            {currentModel}
          </span>
        )}
        {compact && (
          <Button
            variant="ghost"
            className="mp-agent-next"
            size="sm"
            aria-label={`${t("agentConnections.details")} ${name(app)}`}
            aria-expanded={expanded === app}
            aria-controls={expanded === app ? detailsId : undefined}
            onClick={() => setExpanded(expanded === app ? null : app)}
          >
            <span className="sr-only">
              {t(
                expanded === app
                  ? "agentConnections.collapse"
                  : "agentConnections.details",
              )}
            </span>
            <ChevronRight size={10} />
          </Button>
        )}
        <div
          className={
            compact ? "mp-agent-panel-controls" : "agent-list-controls"
          }
          hidden={compact && expanded !== app}
        >
          {compact && checkinTrigger}
          {app === "doubaowork" && (
            <span
              className="mp-agent-start"
              role="note"
              aria-label={`${t("agentConnections.modelList")} ${name(app)}`}
              title={t("agentConnections.auditOnlyHint")}
            >
              <span>{t("agentConnections.officialModels")}</span>
            </span>
          )}
          {supportsConnection && defaultModelUnsupported(app) && (
            <button
              type="button"
              className="mp-agent-start"
              disabled
              aria-label={`${t("agentConnections.model")} ${name(app)}`}
              title={t("agentConnections.defaultModelUnsupportedHint")}
            >
              <span>{t("agentConnections.defaultModelUnsupported")}</span>
            </button>
          )}
          {supportsConnection &&
            !nativePicker(app) &&
            !defaultModelUnsupported(app) && (
              <Popover
                open={picking === app}
                onOpenChange={(open) => {
                  setPicking(open ? app : null);
                  setManagingDesktopModels(false);
                }}
              >
                <PopoverTrigger asChild>
                  <button
                    type="button"
                    className="mp-agent-start"
                    disabled={
                      rowBusy(app) ||
                      connection.isPending ||
                      connection.isError ||
                      (app === "claude-desktop" &&
                        (desktopVisibility.isPending ||
                          desktopVisibility.isError)) ||
                      (!!state?.recoveryPending &&
                        !orphaned &&
                        !inactiveCodexIntent &&
                        !(
                          app === "codex" &&
                          state.recoveryReason === "connection_inactive"
                        ) &&
                        state.recoveryReason !== "configuration_changed" &&
                        !(
                          isTrae(app) &&
                          [
                            "bridge_pending",
                            "bridge_selection_pending",
                          ].includes(state.recoveryReason ?? "")
                        )) ||
                      (enabled &&
                        (catalog.isPending ||
                          catalog.isError ||
                          !catalog.data?.length))
                    }
                    aria-label={`${t("agentConnections.model")} ${name(app)}`}
                    title={
                      needsModelControl(app)
                        ? t(
                            app === "qoder"
                              ? "agentConnections.modelControlHint"
                              : "agentConnections.workbuddyModelControlHint",
                          )
                        : !enabled
                          ? `${nativeLabel}\n${t(
                              nativeAvailable
                                ? native.model
                                  ? "agentConnections.nativeModelHint"
                                  : "agentConnections.nativeDefaultHint"
                                : "agentConnections.nativeUnavailable",
                            )}`
                          : currentModel
                    }
                  >
                    {!connection.isPending && !enabled && nativeAvailable && (
                      <span className="mp-agent-model-icon" aria-hidden="true">
                        <ProviderIcon
                          icon={APP_ICON_NAME[app]}
                          name={name(app)}
                          size={14}
                        />
                      </span>
                    )}
                    <span>{currentModel}</span>
                    <ChevronDown size={11} />
                  </button>
                </PopoverTrigger>
                <ModelPickerPopoverContent
                  data-variant="agent"
                  onDismiss={() => setPicking(null)}
                  aria-label={`${t("agentConnections.model")} ${name(app)}`}
                >
                  {app === "claude-desktop" && managingDesktopModels ? (
                    <>
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => setManagingDesktopModels(false)}
                      >
                        {t("agentConnections.backToModels")}
                      </Button>
                      <AgentModelVisibility
                        inline
                        app={app}
                        name={name(app)}
                        connected={enabled}
                        models={catalogModels}
                        disabled={
                          (!!operation && operation !== "visibility") ||
                          updates.isBusy(app) ||
                          !!state?.recoveryPending ||
                          connection.isPending ||
                          connection.isError ||
                          catalog.isPending ||
                          catalog.isError
                        }
                        onBusyChange={(value) =>
                          value
                            ? beginOperation(app, "visibility")
                            : endOperation(app)
                        }
                      />
                    </>
                  ) : (
                    <>
                      <SharedModelPicker
                        variant="agent"
                        description={
                          orphaned
                            ? t("agentConnections.orphanReconnectHint")
                            : isTrae(app)
                              ? t("agentConnections.traeStartingModelHint")
                              : app === "deepseek-harness"
                                ? t(
                                    "agentConnections.deepseekStartingModelHint",
                                  )
                                : needsModelControl(app)
                                  ? t(
                                      app === "qoder"
                                        ? "agentConnections.modelControlHint"
                                        : "agentConnections.workbuddyModelControlHint",
                                    )
                                  : app === "claude-desktop"
                                    ? t(
                                        "agentConnections.desktopStartingModelHint",
                                      )
                                    : undefined
                        }
                        disabled={rowBusy(app)}
                        models={[
                          ...(!enabled && nativeAvailable
                            ? [
                                {
                                  id: `native-current/${app}`,
                                  name: nativeLabel,
                                  source: "native" as const,
                                  logo: APP_ICON_NAME[app],
                                  disabled: true,
                                },
                              ]
                            : []),
                          ...(catalog.isError ? [] : catalogModels).filter(
                            (model) =>
                              app !== "claude-desktop" ||
                              (!!desktopVisibility.data &&
                                desktopVisibility.data.ids.includes(
                                  model.id,
                                ) === desktopVisibility.data.only),
                          ),
                        ]}
                        selected={
                          enabled &&
                          state?.model &&
                          (!needsModelControl(app) || modelControl?.authorized)
                            ? [state.model]
                            : nativeAvailable
                              ? [`native-current/${app}`]
                              : []
                        }
                        onPick={(model) => void pickModel(app, model)}
                        onDismiss={() => setPicking(null)}
                        onDisconnect={
                          enabled || orphaned || inactiveCodexIntent
                            ? () => {
                                setPicking(null);
                                setDisconnecting(app);
                              }
                            : undefined
                        }
                        disconnectLabel={
                          orphaned || inactiveCodexIntent
                            ? t("agentConnections.disconnectOnly")
                            : undefined
                        }
                      />
                      {app === "claude-desktop" && (
                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() => setManagingDesktopModels(true)}
                        >
                          {t("agentConnections.manageVisibleModels")}
                        </Button>
                      )}
                    </>
                  )}
                  {(!catalog.data?.length || catalog.isError) && (
                    <p role="note" className="mp-am-menu-note">
                      {t("agentConnections.noModels")}
                    </p>
                  )}
                </ModelPickerPopoverContent>
              </Popover>
            )}
          <Switch
            className="mp-switch"
            aria-label={t(`apps.${app}`)}
            checked={enabled}
            aria-busy={connection.isPending || !!operation}
            disabled={
              !supportsConnection ||
              rowBusy(app) ||
              connection.isPending ||
              connection.isError ||
              (catalog.isPending && !enabled && app !== "doubaowork")
            }
            onCheckedChange={(checked) =>
              checked ? connect(app) : setDisconnecting(app)
            }
          />
        </div>
        {compact && expanded === app && (
          <div
            id={detailsId}
            className="mp-agent-expanded"
            role="region"
            aria-label={`${t("agentConnections.details")} ${name(app)}`}
          >
            {compact && (
              <AgentVersionTag
                app={app}
                updates={updates}
                disabled={rowBusy(app)}
              />
            )}
            {doubaoLauncher && (
              <div className="mp-agent-detail-actions">{doubaoLauncher}</div>
            )}
            {isTrae(app) && (
              <>
                <p className="text-xs text-muted-foreground">
                  {t("agentConnections.bridgeHint", { app: name(app) })}
                </p>
                <p className="text-xs text-muted-foreground">
                  {t("agentConnections.traeHooksPurpose")}
                </p>
                <p className="text-xs text-muted-foreground">
                  {t("agentConnections.traeHooksSetup")}
                </p>
                <p className="text-xs text-muted-foreground">
                  {t(`agentConnections.states.${status}`, { app: name(app) })}
                </p>
                <div className="mp-agent-detail-actions">{modelCatalog}</div>
                <TraeSyncControls
                  app={app}
                  appName={name(app)}
                  desktopStopped={traeStopped}
                  foreignConflict={
                    state?.recoveryReason === "bridge_foreign_conflict"
                  }
                  enabled={enabled}
                  onChanged={() => {
                    void client.invalidateQueries({
                      queryKey: ["agent-connections"],
                    });
                  }}
                />
              </>
            )}
          </div>
        )}
        {!compact && doubaoLauncher && (
          <div className="mp-agent-checkin">
            <div className="mp-agent-detail-actions">{doubaoLauncher}</div>
          </div>
        )}
        {!compact && isTrae(app) && (
          <div className="mp-agent-checkin w-full empty:hidden">
            <TraeSyncControls
              app={app}
              appName={name(app)}
              desktopStopped={traeStopped}
              foreignConflict={
                state?.recoveryReason === "bridge_foreign_conflict"
              }
              enabled={enabled}
              onChanged={() => {
                void client.invalidateQueries({
                  queryKey: ["agent-connections"],
                });
              }}
            />
          </div>
        )}
        {openedCheckins.includes(app) && (
          <div
            id={`${detailsId}-checkin`}
            className="mp-agent-checkin"
            hidden={checkinApp !== app || (compact && expanded !== app)}
          >
            <AgentCheckinDrawerExtension
              app={app}
              workbuddyAccountId={workbuddyAccountId}
              onWorkbuddyAccountChange={setWorkbuddyAccountId}
              doubaoAccountId={doubaoAccountId}
              onDoubaoAccountChange={setDoubaoAccountId}
            />
          </div>
        )}
        {errors[app] === "agentConnections.noModels" &&
          setup !== app &&
          modelControlRequest?.app !== app && (
            <div className="mp-agent-error">
              {errorMessage(app)}
              {onAddProvider && (
                <Button variant="outline" size="sm" onClick={onAddProvider}>
                  {t("modelProviders.add")}
                </Button>
              )}
            </div>
          )}
      </SortableAgentRow>
    );
  }
  function rowPlaceholder(app: AppId) {
    return (
      <div
        key={`${app}-loading`}
        className={`mp-agent-row mp-agent-placeholder${compact ? "" : " agent-list-row"}`}
        role="status"
        aria-label={`${name(app)}: ${t("agentConnections.states.checking")}`}
      >
        <span className="mp-agent-placeholder-icon" aria-hidden="true" />
        <span className="mp-agent-placeholder-copy" aria-hidden="true">
          <span className="mp-agent-placeholder-name" />
          <span className="mp-agent-placeholder-status" />
        </span>
        <span className="mp-agent-placeholder-control" aria-hidden="true" />
      </div>
    );
  }
  const rescanButton = (variant: "outline" | "ghost", className?: string) => (
    <Button
      variant={variant}
      size="sm"
      className={className}
      disabled={rescanBusy}
      aria-busy={rescanBusy}
      onClick={rescanInstallations}
    >
      <RefreshCw
        aria-hidden="true"
        className={`mr-2 h-3 w-3${rescanBusy ? " animate-spin" : ""}`}
      />
      {t("agentConnections.rescan")}
    </Button>
  );
  const noMatches = (
    <SearchEmptyState
      title={t("agentConnections.directory.noMatches")}
      hint={t("agentConnections.directory.noMatchesHint")}
    />
  );
  const installedPanel = (
    <DndContext
      sensors={sensors}
      collisionDetection={closestCenter}
      modifiers={compact ? undefined : [restrictWorkspaceSort]}
      onDragEnd={reorder}
      accessibility={{
        screenReaderInstructions: {
          draggable: t("agentConnections.sorting.hint"),
        },
        announcements: {
          onDragStart: ({ active }) =>
            t("agentConnections.sorting.pickedUp", {
              app: name(active.id as AppId),
            }),
          onDragOver: ({ active, over }) =>
            over ? announcePosition(active.id, over.id) : undefined,
          onDragEnd: ({ active, over }) =>
            over
              ? t("agentConnections.sorting.dropped", {
                  position: announcePosition(active.id, over.id),
                })
              : t("agentConnections.sorting.cancelled"),
          onDragCancel: () => t("agentConnections.sorting.cancelled"),
        },
      }}
    >
      <SortableContext
        items={sortableVisible}
        strategy={verticalListSortingStrategy}
      >
        <div className={compact ? "mp-list" : "agent-directory-rows"}>
          {(installations.isPending || states.isPending) &&
            shown.length === 0 && (
              <div
                role="status"
                aria-label={t("agentConnections.states.checking")}
              >
                {[0, 1, 2].map((index) => (
                  <div
                    key={index}
                    className={`mp-agent-row mp-agent-placeholder${compact ? "" : " agent-list-row"}`}
                    aria-hidden="true"
                  >
                    <span className="mp-agent-placeholder-icon" />
                    <span className="mp-agent-placeholder-copy">
                      <span className="mp-agent-placeholder-name" />
                      <span className="mp-agent-placeholder-status" />
                    </span>
                    <span className="mp-agent-placeholder-control" />
                  </div>
                ))}
              </div>
            )}
          {visible.map((app, index) => {
            const connection = connections[MANAGED_APP_IDS.indexOf(app)];
            return (
              <Fragment key={app}>
                {compact &&
                  connectionRank(app) === 0 &&
                  (index === 0 || connectionRank(shown[index - 1]) > 0) && (
                    <p className="tray-unconfigured">
                      {t("trayPanel.notConfigured")}
                    </p>
                  )}
                {connection.isPending && !connection.data
                  ? rowPlaceholder(app)
                  : row(app)}
              </Fragment>
            );
          })}
          {!installations.isPending &&
            !states.isPending &&
            !states.isError &&
            !installations.isError &&
            !shown.length && (
              <div
                className="mp-agent-empty"
                role="region"
                aria-labelledby={emptyTitleId}
              >
                <span className="mp-agent-empty-icon" aria-hidden="true">
                  <svg width="24" height="24" viewBox="0 0 24 24" fill="none">
                    <rect
                      x="3"
                      y="4"
                      width="18"
                      height="16"
                      rx="3"
                      stroke="currentColor"
                      strokeWidth="1.5"
                    />
                    <path
                      d="m7 9 3 3-3 3m6 0h4"
                      stroke="currentColor"
                      strokeWidth="1.5"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                </span>
                <div className="mp-agent-empty-copy">
                  <h2 id={emptyTitleId}>{t("agentConnections.emptyTitle")}</h2>
                  <p>{t("agentConnections.empty")}</p>
                </div>
                <div className="mp-agent-empty-actions">
                  <Button size="sm" onClick={browseTools}>
                    {t("agentConnections.browseTools")}
                  </Button>
                  {compact && rescanButton("outline")}
                </div>
              </div>
            )}
        </div>
      </SortableContext>
      {!compact && <WorkspaceDragOverlay />}
    </DndContext>
  );
  const installationList = (
    <div
      className={
        compact ? "mp-agent-install-list divide-y" : "agent-directory-rows"
      }
    >
      {available.map((app) => (
        <div
          key={app}
          role="group"
          aria-label={name(app)}
          className="mp-agent-install-row"
        >
          <div>
            <span className="mp-agent-install-icon">
              <ProviderIcon
                icon={APP_ICON_NAME[app]}
                name={name(app)}
                size={compact ? 22 : 32}
              />
            </span>
            <span className="mp-agent-install-name" title={name(app)}>
              {name(app)}
            </span>
            {app === "codex" &&
              ["failed", "stale_catalog"].includes(
                connections[MANAGED_APP_IDS.indexOf(app)].data?.reloadState ??
                  "",
              ) && (
                <span className="mp-agent-status bad" role="status">
                  {t(
                    `agentConnections.states.${
                      connections[MANAGED_APP_IDS.indexOf(app)].data
                        ?.reloadState === "failed"
                        ? "reloadFailed"
                        : "catalogStale"
                    }`,
                  )}
                </span>
              )}
            {installations.data?.[app] === true && (
              <AgentVersionTag
                app={app}
                updates={updates}
                disabled={rowBusy(app)}
              />
            )}
          </div>
          <div className="mp-agent-install-actions">
            {installButton(app)}
            {websiteButton(app)}
          </div>
        </div>
      ))}
    </div>
  );
  return (
    <section
      className={`vary-agents ${compact ? "tray-agents" : "flex h-full min-h-0 flex-col"}`}
      data-testid="agent-connections-page"
    >
      {!compact && (
        <header className="agent-directory-header">
          <h1 className="mp-page-heading vary-page-title">
            {t("agentConnections.title")}
          </h1>
          {rescanButton("outline")}
        </header>
      )}
      {(states.isError || installations.isError) && (
        <p
          role="alert"
          className={`text-sm text-destructive${compact ? " mb-4" : ""}`}
        >
          {t("agentConnections.failed")}
        </p>
      )}
      {!globalUpdates && (
        <AgentUpdatesBar
          updates={updates}
          name={name}
          disabled={!!busy || pendingRestarts.length > 0}
        />
      )}
      <AgentInstallDialog updates={updates} name={name} />
      {compact ? (
        <>
          {installedPanel}
          <details ref={moreTools} className="mp-agent-more">
            <summary>
              <span className="mp-agent-more-title">
                <span>
                  {t("agentConnections.moreTools", { count: other.length })}
                </span>
                <ChevronRight className="h-3 w-3" />
              </span>
              <span className="mp-agent-more-hint">
                {t("agentConnections.moreHint")}
              </span>
            </summary>
            <div className="mp-agent-more-body">
              {installationList}
              {rescanButton("ghost", "mt-3")}
            </div>
          </details>
        </>
      ) : (
        <Tabs
          className="flex min-h-0 flex-1 flex-col gap-[var(--workspace-module-gap)]"
          value={installationTab}
          onValueChange={setInstallationTab}
        >
          <div className="agent-directory-toolbar shrink-0">
            <TabsList
              className="agent-directory-tabs"
              aria-label={t("agentConnections.directory.tabs")}
              slidingIndicator={false}
            >
              <TabsTrigger value="installed" ref={installedTab}>
                <PackageCheck size={16} aria-hidden="true" />
                {t("agentConnections.directory.installed")}
                <span className="agent-directory-count">{shown.length}</span>
              </TabsTrigger>
              <TabsTrigger value="notInstalled" ref={missingTab}>
                <PackagePlus size={16} aria-hidden="true" />
                {t("agentConnections.directory.notInstalled")}
                {installations.data && (
                  <span className="agent-directory-count">{other.length}</span>
                )}
              </TabsTrigger>
            </TabsList>
            <SearchInput
              wrapperClassName="agent-directory-search"
              className="leading-5"
              aria-label={t("agentConnections.directory.search")}
              placeholder={t("agentConnections.directory.search")}
              value={search}
              onChange={(event) => setSearch(event.target.value)}
            />
          </div>
          <TabsContent
            value="installed"
            className="mt-0 min-h-0 flex-1 overflow-y-auto overscroll-y-contain focus-visible:ring-inset focus-visible:ring-offset-0"
          >
            {filtered && shown.length > 0 && visible.length === 0
              ? noMatches
              : installedPanel}
          </TabsContent>
          <TabsContent
            value="notInstalled"
            className="mt-0 min-h-0 flex-1 overflow-y-auto overscroll-y-contain focus-visible:ring-inset focus-visible:ring-offset-0"
          >
            {installations.isPending ? (
              <p role="status">{t("agentConnections.states.checking")}</p>
            ) : installations.data && other.length > 0 ? (
              available.length > 0 ? (
                installationList
              ) : (
                noMatches
              )
            ) : installations.data && !installations.isError ? (
              <div className="agent-directory-complete">
                <div role="status" className="agent-directory-complete-status">
                  <span className="agent-directory-complete-icon">
                    <svg
                      aria-hidden="true"
                      width="28"
                      height="28"
                      viewBox="0 0 28 28"
                      fill="none"
                    >
                      <rect
                        x="4"
                        y="4"
                        width="20"
                        height="20"
                        rx="6"
                        stroke="currentColor"
                        strokeWidth="2"
                      />
                      <path
                        d="m9.5 14 3 3 6-6"
                        stroke="currentColor"
                        strokeWidth="2.5"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                      />
                    </svg>
                  </span>
                  <h2>{t("agentConnections.directory.allInstalled")}</h2>
                  <p>
                    {t("agentConnections.directory.allInstalledHint", {
                      count: shown.length,
                    })}
                  </p>
                </div>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => {
                    setSearch("");
                    setInstallationTab("installed");
                    installedTab.current?.focus();
                  }}
                >
                  {t("agentConnections.directory.viewInstalled")}
                </Button>
              </div>
            ) : null}
          </TabsContent>
        </Tabs>
      )}
      <AppDialog
        open={!!modelControlRequest}
        pending={authorizingModel}
        onOpenChange={(open) => {
          if (!open && !authorizingModel) setModelControlRequest(null);
        }}
        title={t("agentConnections.modelControlTitle", {
          app: modelControlRequest ? name(modelControlRequest.app) : "",
        })}
        description={t(
          modelControlRequest?.app === "qoder"
            ? "agentConnections.modelControlConsent"
            : "agentConnections.workbuddyModelControlConsent",
        )}
        footer={
          <>
            <Button
              variant="outline"
              disabled={authorizingModel}
              onClick={() => setModelControlRequest(null)}
            >
              {t("common.cancel")}
            </Button>
            <Button
              className="mp-primary"
              disabled={authorizingModel}
              onClick={() => void authorizeModel()}
            >
              {t("agentConnections.modelControlAllow")}
            </Button>
          </>
        }
      >
        {errorMessage(modelControlRequest?.app ?? null)}
      </AppDialog>
      <AppDialog
        open={!!restarting}
        pending={rowBusy(restarting?.app ?? null)}
        onOpenChange={(open) => {
          if (!open && !rowBusy(restarting?.app ?? null)) setRestarting(null);
        }}
        title={t(
          restarting?.mode === "launch"
            ? "agentConnections.launchTitle"
            : "agentConnections.restartTitle",
          {
            app: restarting ? name(restarting.app) : "",
          },
        )}
        description={t(
          restarting?.mode === "launch"
            ? needsModelControl(restarting.app) &&
              modelControls[
                modelControlApps.findIndex((known) => known === restarting.app)
              ]?.data?.pending
              ? "agentConnections.launchModelControlHint"
              : "agentConnections.launchConfirmHint"
            : restarting?.app === "codex"
              ? isWindows()
                ? "agentConnections.codexRestartConfirmHintWindows"
                : "agentConnections.codexRestartConfirmHint"
              : isMac()
                ? "agentConnections.restartConfirmHintMac"
                : isWindows()
                  ? "agentConnections.restartConfirmHintWindows"
                  : "agentConnections.restartConfirmHint",
          {
            app: restarting ? name(restarting.app) : "",
          },
        )}
        footer={
          <>
            <Button
              variant="outline"
              disabled={rowBusy(restarting?.app ?? null)}
              onClick={() => setRestarting(null)}
            >
              {t("common.cancel")}
            </Button>
            <Button
              className="mp-primary"
              disabled={rowBusy(restarting?.app ?? null)}
              onClick={() =>
                restarting && void restart(restarting.app, restarting.mode)
              }
            >
              {t(
                restarting?.mode === "launch"
                  ? "agentConnections.launch"
                  : "agentConnections.restart",
              )}
            </Button>
          </>
        }
      />
      <AppDialog
        open={!!disconnecting}
        pending={rowBusy(disconnecting)}
        onOpenChange={(open) => {
          if (!open && !rowBusy(disconnecting)) setDisconnecting(null);
        }}
        title={t("agentConnections.disconnectTitle", {
          app: disconnecting ? name(disconnecting) : "",
        })}
        description={t(
          disconnecting === "doubaowork"
            ? "agentConnections.auditDisconnectHint"
            : isTrae(disconnecting)
              ? "agentConnections.bridgeDisconnectHint"
              : "agentConnections.disconnectHint",
          { app: disconnecting ? name(disconnecting) : "" },
        )}
        footer={
          <>
            <Button
              variant="outline"
              disabled={rowBusy(disconnecting)}
              onClick={() => setDisconnecting(null)}
            >
              {t("common.cancel")}
            </Button>
            <Button
              className="mp-primary"
              disabled={rowBusy(disconnecting)}
              onClick={() => disconnecting && disconnect(disconnecting)}
            >
              {t("agentConnections.disconnectRestore")}
            </Button>
          </>
        }
      >
        {disconnecting === "codex" && (
          <p className="text-sm text-muted-foreground">
            {t("agentConnections.codexDisconnectNote")}
          </p>
        )}
        {(disconnecting === "codex" ||
          disconnecting === "claude" ||
          disconnecting === "gemini") && (
          <p className="text-sm text-muted-foreground">
            {t("agentConnections.disconnectReopenNote", {
              app: name(disconnecting),
            })}
          </p>
        )}
      </AppDialog>
      <AppDialog
        open={!!setup}
        pending={rowBusy(setup)}
        size="md"
        onOpenChange={(open) => {
          if (!open && !rowBusy(setup)) setSetup(null);
        }}
        title={t("agentConnections.setupTitle", {
          app: setup ? t(`apps.${setup}`) : "",
        })}
        description={t("agentConnections.setupHint")}
        footer={
          <>
            <Button
              variant="outline"
              disabled={rowBusy(setup)}
              onClick={() => setSetup(null)}
            >
              {t("common.cancel")}
            </Button>
            <Button
              className="mp-primary"
              disabled={
                rowBusy(setup) ||
                !selected ||
                catalog.isError ||
                !catalog.data?.some((model) => model.id === selected)
              }
              onClick={() => setup && void apply(setup, true)}
            >
              {t("agentConnections.connect")}
            </Button>
          </>
        }
      >
        <div className="space-y-4">
          {isTrae(setup) && (
            <div className="space-y-2 text-sm text-muted-foreground">
              <p>{t("agentConnections.traeHooksPurpose")}</p>
              <p>{t("agentConnections.traeHooksSetup")}</p>
            </div>
          )}
          {!nativePicker(setup) &&
          !defaultModelUnsupported(setup) &&
          !needsModelControl(setup) ? (
            <fieldset disabled={rowBusy(setup)} className="space-y-3">
              <legend className="mb-2 text-sm">
                {t("agentConnections.model")}
              </legend>
              <SharedModelPicker
                description={
                  isTrae(setup)
                    ? t("agentConnections.traeStartingModelHint")
                    : undefined
                }
                models={catalogModels}
                selected={[selected]}
                onPick={setSelected}
              />
            </fieldset>
          ) : (
            <p className="text-sm text-muted-foreground">
              {t(
                defaultModelUnsupported(setup)
                  ? "agentConnections.defaultModelUnsupportedHint"
                  : "agentConnections.nativePicker",
              )}
            </p>
          )}
          {(!catalog.data?.length || catalog.isError) && (
            <div>
              <p role="alert" className="text-sm text-[var(--warning)]">
                {t("agentConnections.noModels")}
              </p>
              {onAddProvider && (
                <Button
                  variant="outline"
                  className="mt-3"
                  onClick={() => {
                    setSetup(null);
                    onAddProvider();
                  }}
                >
                  {t("modelProviders.add")}
                </Button>
              )}
            </div>
          )}
          <p className="text-xs leading-relaxed text-muted-foreground">
            {t(
              setup === "codex"
                ? "intentRouting.clientUnifiedConsent"
                : "agentConnections.consent",
            )}
          </p>
          {errorMessage(setup)}
        </div>
      </AppDialog>
    </section>
  );
}
