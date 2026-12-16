import React, { lazy, Suspense } from "react";
import ReactDOM from "react-dom/client";
import { connectWorkspaceQueries, isTrayPanel } from "./lib/trayPanel";
import "./index.css";

const App = lazy(() => import("./App"));
const TrayPanel = lazy(() =>
  import("./components/tray/TrayPanel").then((m) => ({ default: m.TrayPanel })),
);
const DatabaseUpgrade = lazy(() =>
  import("./components/DatabaseUpgrade").then((m) => ({
    default: m.DatabaseUpgrade,
  })),
);
const StorageSetup = lazy(() =>
  import("./components/StorageSetup").then((m) => ({
    default: m.StorageSetup,
  })),
);
// 导入国际化配置
import i18n, { i18nReady } from "./i18n";
import { QueryClientProvider } from "@tanstack/react-query";
import { ThemeProvider } from "@/components/theme-provider";
import { queryClient } from "@/lib/query";
import { Toaster } from "@/components/ui/sonner";
import { SecuritySystemNotifier } from "@/components/SecuritySystemNotifier";
import { ToolRiskNotifier } from "@/components/ToolRiskNotifier";
import { AppUpdateDialog } from "@/components/AppUpdateDialog";
import { UpdateProvider, useUpdate } from "@/contexts/UpdateContext";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { showAppMessage } from "@/lib/appMessage";
import { LegacyTitleTooltips } from "@/components/ui/legacy-title-tooltips";
import { exit } from "@tauri-apps/plugin-process";
import { FrontendErrorBoundary } from "./components/FrontendErrorBoundary";
import {
  installGlobalErrorHandlers,
  reportFrontendError,
} from "./lib/frontendLogger";
import {
  MODELS_DEV_SYNC_CONFIG_QUERY_KEY,
  startModelsDevPricingRefresh,
} from "./lib/modelsDevAutoSync";
import { initializeWindowActivity } from "@/lib/windowActivity";
import { desktopFontPlatform } from "@/lib/platform";

function MainWorkspace() {
  const { hasUpdate, updateInfo, isDismissed } = useUpdate();
  return <App updateOpen={hasUpdate && Boolean(updateInfo) && !isDismissed} />;
}

installGlobalErrorHandlers();
document.addEventListener(
  "contextmenu",
  (event) => event.preventDefault(),
  true,
);

document.documentElement.dataset.platform = desktopFontPlatform();

// 配置加载错误payload类型
interface ConfigLoadErrorPayload {
  path?: string;
  error?: string;
  /** "db_version_too_new" 表示数据库版本过新，渲染应用内升级恢复界面 */
  kind?: string;
}

/**
 * 处理配置加载失败：显示错误消息并强制退出应用
 * 不给用户"取消"选项，因为配置损坏时应用无法正常运行
 */
async function handleConfigLoadError(
  payload: ConfigLoadErrorPayload | null,
): Promise<void> {
  const path = payload?.path ?? "~/.varyai/varyai.db";
  const detail = payload?.error ?? "Unknown error";

  await showAppMessage({
    description: i18n.t("errors.configLoadFailedMessage", {
      path,
      detail,
      defaultValue:
        "无法读取配置文件：\n{{path}}\n\n错误详情：\n{{detail}}\n\n请手动检查 JSON 是否有效，或从同目录的备份文件（如 config.json.bak）恢复。\n\n应用将退出以便您进行修复。",
    }),
    title: i18n.t("errors.configLoadFailedTitle", {
      defaultValue: "配置加载失败",
    }),
    confirmLabel: i18n.t("common.confirm"),
  });

  await exit(1);
}

// 监听后端的配置加载错误事件：仅提醒用户并强制退出，不修改任何配置文件
try {
  void listen("configLoadError", async (evt) => {
    await handleConfigLoadError(evt.payload as ConfigLoadErrorPayload | null);
  });
} catch (e) {
  // 忽略事件订阅异常（例如在非 Tauri 环境下）
  reportFrontendError("config_load_error_listener", e);
}

async function bootstrap() {
  await i18nReady;
  // 启动早期主动查询后端初始化错误，避免事件竞态
  try {
    const initError = (await invoke(
      "get_init_error",
    )) as ConfigLoadErrorPayload | null;
    if (
      initError &&
      (initError.kind === "db_version_too_new" ||
        initError.kind === "storage_setup")
    ) {
      // 数据库版本过新：渲染应用内「升级应用」恢复界面，不进入正常 App
      ReactDOM.createRoot(document.getElementById("root")!).render(
        <React.StrictMode>
          <FrontendErrorBoundary>
            <ThemeProvider defaultTheme="system" storageKey="cc-switch-theme">
              <Suspense fallback={null}>
                {initError.kind === "storage_setup" ? (
                  <StorageSetup errorKey={initError.error} />
                ) : (
                  <DatabaseUpgrade payload={initError} />
                )}
              </Suspense>
              <Toaster />
              <LegacyTitleTooltips />
            </ThemeProvider>
          </FrontendErrorBoundary>
        </React.StrictMode>,
      );
      return;
    }
    if (initError && (initError.path || initError.error)) {
      await handleConfigLoadError(initError);
      // 注意：不会执行到这里，因为 exit(1) 会终止进程
      return;
    }
  } catch (e) {
    // 忽略拉取错误，继续渲染
    reportFrontendError("get_init_error", e);
  }

  initializeWindowActivity();
  const panel = isTrayPanel(window.location.search);
  if (!panel) document.documentElement.dataset.renderer = "application";
  connectWorkspaceQueries(queryClient);

  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <FrontendErrorBoundary>
        <QueryClientProvider client={queryClient}>
          <ThemeProvider defaultTheme="system" storageKey="cc-switch-theme">
            <UpdateProvider>
              <Suspense fallback={null}>
                {panel ? <TrayPanel /> : <MainWorkspace />}
              </Suspense>
              <AppUpdateDialog />
              {!panel && <SecuritySystemNotifier />}
              {!panel && <ToolRiskNotifier />}
              <Toaster />
              <LegacyTitleTooltips />
            </UpdateProvider>
          </ThemeProvider>
        </QueryClientProvider>
      </FrontendErrorBoundary>
    </React.StrictMode>,
  );

  if (!panel) {
    const stop = startModelsDevPricingRefresh(
      (result) => {
        if (!result.skipped) {
          for (const key of [
            ["usage"],
            ["native-history"],
            ["history-route-observations"],
            MODELS_DEV_SYNC_CONFIG_QUERY_KEY,
          ]) {
            void queryClient.invalidateQueries({ queryKey: key });
          }
        }
      },
      (error) => {
        reportFrontendError("models_dev_recurring_sync", error);
        void queryClient.invalidateQueries({
          queryKey: MODELS_DEV_SYNC_CONFIG_QUERY_KEY,
        });
      },
    );
    window.addEventListener("beforeunload", stop, { once: true });
  }
}

void bootstrap();
