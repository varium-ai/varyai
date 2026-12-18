import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { trayPanelApi } from "@/lib/trayPanel";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  WorkspaceNavigation,
  type WorkspaceView,
} from "@/components/layout/WorkspaceNavigation";
import { AgentConnectionsPage } from "@/components/agents/AgentConnectionsPage";
import { AgentUpdatesFooter } from "@/components/agents/AgentUpdatePanel";
import { updatePromptState } from "@/components/agents/updatePrompts";
import { FirstRunNoticeDialog } from "@/components/FirstRunNoticeDialog";
import { ProfileSwitcher } from "@/components/profiles/ProfileSwitcher";
import { GatewayRuntimeStatus } from "@/components/GatewayRuntimeStatus";
import { MANAGED_APP_IDS } from "@/config/appConfig";
import { agentConnectionsApi } from "@/lib/api/agentConnections";
import { useSettingsQuery } from "@/lib/query";
import { proxyApi } from "@/lib/api/proxy";
import { proxyKeys } from "@/lib/query/proxy";
import { useUsageCacheBridge } from "@/hooks/useUsageCacheBridge";
import { useAgentManifests } from "@/hooks/useAgentManifests";
import { useSyncLanguage } from "@/hooks/useSyncLanguage";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { isMac, DRAG_REGION_ATTR } from "@/lib/platform";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { StarInvitation } from "@/components/StarInvitation";
import type { EditingState } from "@/hooks/useWorkspaceEditing";

const RoutingUpstreamsPanel = lazy(() =>
  import("@/components/providers/RoutingUpstreamsPanel").then((m) => ({
    default: m.RoutingUpstreamsPanel,
  })),
);
const RoutingPage = lazy(() =>
  import("@/components/routing/RoutingPage").then((m) => ({
    default: m.RoutingPage,
  })),
);
const SecurityCenterPage = lazy(() =>
  import("@/components/security/SecurityCenterPage").then((m) => ({
    default: m.SecurityCenterPage,
  })),
);
const GlobalSecurityToggle = lazy(() =>
  import("@/components/security/GlobalSecurityToggle").then((m) => ({
    default: m.GlobalSecurityToggle,
  })),
);
const HistoryAccessPage = lazy(() =>
  import("@/components/sessions/HistoryAccessPage").then((m) => ({
    default: m.HistoryAccessPage,
  })),
);
const StatisticsPage = lazy(() =>
  import("@/components/statistics/StatisticsPage").then((m) => ({
    default: m.StatisticsPage,
  })),
);
const SettingsPage = lazy(() =>
  import("@/components/settings/SettingsPage").then((m) => ({
    default: m.SettingsPage,
  })),
);

export default function App({ updateOpen = false }: { updateOpen?: boolean }) {
  const { t, i18n } = useTranslation();
  const client = useQueryClient();
  const [onboardingBlocksInvitation, setOnboardingBlocksInvitation] =
    useState(true);
  const [view, setView] = useState<WorkspaceView>("agents");
  const [addingProvider, setAddingProvider] = useState(false);
  const [editor, setEditor] = useState<EditingState>({
    dirty: false,
    busy: false,
  });
  const [nextView, setNextView] = useState<WorkspaceView | null>(null);
  function navigate(next: WorkspaceView) {
    if (next === view || editor.busy) return;
    if (editor.dirty) {
      setNextView(next);
      return;
    }
    setAddingProvider(false);
    setView(next);
  }
  function addProvider() {
    setAddingProvider(true);
    setView("providers");
  }
  const navigation = useRef(navigate);
  navigation.current = navigate;
  useEffect(() => {
    void trayPanelApi
      .navigation()
      .then((next) => {
        if (next) navigation.current(next);
      })
      .catch(() => {});
  }, []);
  useTauriEvent("workspace-navigation", async () => {
    const next = await trayPanelApi.navigation();
    if (next) navigation.current(next);
  });
  const settings = useSettingsQuery();
  const showProfiles = settings.data?.showProfileSwitcher !== false;
  const connections = useQuery({
    queryKey: ["agent-connections"],
    queryFn: agentConnectionsApi.list,
    enabled: showProfiles,
    refetchInterval: showProfiles ? 5000 : false,
  });
  const selectedApps = MANAGED_APP_IDS.filter((app) =>
    connections.data?.some(
      (connection) => connection.enabled && connection.app === app,
    ),
  );
  const gateway = useQuery({
    queryKey: proxyKeys.status,
    queryFn: proxyApi.getProxyStatus,
    refetchInterval: 5000,
  });
  useAgentManifests();
  useUsageCacheBridge();
  useSyncLanguage(settings.data?.language);
  useEffect(() => {
    function keydown(event: KeyboardEvent) {
      if ((event.metaKey || event.ctrlKey) && event.key === ",") {
        event.preventDefault();
        navigate("settings");
      }
    }
    window.addEventListener("keydown", keydown);
    return () => window.removeEventListener("keydown", keydown);
  }, [view, editor]);
  useTauriEvent("provider-switched", () => {
    void Promise.all(
      ["routing-upstreams", "agent-model-catalog", "intent-routing-groups"].map(
        (key) => client.invalidateQueries({ queryKey: [key] }),
      ),
    );
  });
  useTauriEvent("agent-connections-updated", () => {
    void Promise.all([
      client.invalidateQueries({ queryKey: ["agent-connections"] }),
      client.invalidateQueries({ queryKey: proxyKeys.status }),
    ]);
  });
  return (
    <div
      className="vary-workspace flex h-screen flex-col overflow-hidden"
      data-testid="global-workspace"
      lang={i18n.language}
    >
      {isMac() && (
        <div {...DRAG_REGION_ATTR} className="workspace-drag-region" />
      )}
      <div className="flex min-h-0 flex-1">
        <WorkspaceNavigation
          view={view}
          onSelect={navigate}
          footer={
            showProfiles && (
              <ProfileSwitcher
                compact
                nativeAgentPicker={false}
                side="top"
                activeApp={selectedApps[0] ?? "claude"}
                selectedApps={selectedApps}
                triggerClassName="workspace-profile-trigger"
              />
            )
          }
        />
        <main
          className={`workspace-content min-w-0 flex-1 ${view === "agents" || view === "sessions" ? "overflow-hidden" : "overflow-y-auto"}`}
          key={view}
        >
          {view === "agents" && (
            <AgentConnectionsPage
              globalUpdates
              onEditingChange={setEditor}
              onAddProvider={addProvider}
            />
          )}
          <Suspense fallback={null}>
            {view === "providers" && (
              <RoutingUpstreamsPanel
                startAdding={addingProvider}
                onEditingChange={setEditor}
              />
            )}
            {view === "routing" && (
              <RoutingPage
                onEditingChange={setEditor}
                onAddProvider={addProvider}
              />
            )}
            {view === "sessions" && <HistoryAccessPage />}
            {view === "stats" && <StatisticsPage />}
            {view === "security" && (
              <SecurityCenterPage headerAction={<GlobalSecurityToggle />} />
            )}
            {view === "settings" && (
              <SettingsPage
                open
                onOpenChange={() => setView("agents")}
                globalResourcesOnly
              />
            )}
          </Suspense>
        </main>
      </div>
      <footer className="workspace-footer">
        <span>Vary AI</span>
        <div className="workspace-footer-actions">
          <GatewayRuntimeStatus
            running={gateway.data?.running}
            unavailable={gateway.isError}
          />
          {updatePromptState.visible && (
            <AgentUpdatesFooter disabled={editor.busy} />
          )}
        </div>
      </footer>
      <StarInvitation
        blocked={
          view !== "agents" ||
          onboardingBlocksInvitation ||
          updateOpen ||
          editor.dirty ||
          editor.busy ||
          !!nextView
        }
      />
      <FirstRunNoticeDialog
        onBlockingChange={setOnboardingBlocksInvitation}
        onConnected={() => {
          setAddingProvider(false);
          setView("agents");
        }}
      />
      <ConfirmDialog
        isOpen={!!nextView}
        title={t("providerFlow.discardTitle")}
        message={t("providerFlow.discardHint")}
        confirmText={t("providerFlow.discard")}
        onCancel={() => setNextView(null)}
        onConfirm={() => {
          if (nextView) {
            setAddingProvider(false);
            setView(nextView);
          }
          setNextView(null);
        }}
      />
    </div>
  );
}
