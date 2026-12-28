#![allow(non_snake_case)]

use crate::session_manager;
use varyai_session_history::{access, history};

static HISTORY_SEARCH_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

#[tauri::command]
pub async fn list_native_history(
    state: tauri::State<'_, crate::store::AppState>,
    agent: access::Agent,
    offset: usize,
    search: Option<history::HistorySearch>,
) -> history::Result<history::Page> {
    let store = state.proxy_service.intent_runtime.traces.clone();
    let db = state.db.clone();
    let client = state.proxy_service.intent_client.clone();
    let connections = state.proxy_service.agent_connections.clone();
    let permit = if search.is_some() {
        Some(
            HISTORY_SEARCH_SLOTS
                .acquire()
                .await
                .map_err(|_| "sessionHistory.readFailed")?,
        )
    } else {
        None
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let mut page = history::list(agent, offset, search)?;
        if agent == access::Agent::T3code {
            history::usage::t3code(&db, &connections, &mut page.rows);
        }
        history::usage::native(&db, &store, agent, &mut page.rows, Some(&client));
        if agent == access::Agent::Zcode {
            history::usage::zcode(
                &db,
                &connections,
                page.rows
                    .iter_mut()
                    .filter_map(|r| Some((r.model.as_mut()?, &mut r.provider))),
            );
        }
        Ok(page)
    })
    .await
    .map_err(|_| "sessionHistory.readFailed")?
}
#[tauri::command]
pub(crate) async fn native_history_trash_list(
    state: tauri::State<'_, crate::store::AppState>,
    agent: access::Agent,
) -> history::Result<history::trash::TrashList> {
    let store = state.proxy_service.intent_runtime.traces.clone();
    tauri::async_runtime::spawn_blocking(move || {
        history::trash::list(agent, |id| store.history_match_key(agent.gateway_id(), id))
    })
    .await
    .map_err(|_| "sessionHistory.readFailed")?
}

#[tauri::command]
pub(crate) async fn native_history_trash_move(
    agent: access::Agent,
    references: Vec<history::Reference>,
) -> history::Result<()> {
    tauri::async_runtime::spawn_blocking(move || history::trash::move_sessions(agent, references))
        .await
        .map_err(|_| "sessionHistory.readFailed")?
}

#[tauri::command]
pub(crate) async fn native_history_trash_restore(
    reference: history::Reference,
) -> history::Result<()> {
    tauri::async_runtime::spawn_blocking(move || history::trash::restore(reference))
        .await
        .map_err(|_| "sessionHistory.readFailed")?
}

#[tauri::command]
pub(crate) async fn native_history_trash_purge(
    reference: history::Reference,
    workbuddy_token: Option<String>,
) -> history::Result<()> {
    let _ = workbuddy_token;
    tauri::async_runtime::spawn_blocking(move || history::trash::purge(reference))
        .await
        .map_err(|_| "sessionHistory.readFailed")?
}

#[tauri::command]
pub(crate) async fn native_history_short_sessions(
    state: tauri::State<'_, crate::store::AppState>,
    agent: access::Agent,
    references: Vec<history::Reference>,
) -> history::Result<history::trash::ShortSelection> {
    history::trash::short_selection_with_desktop(agent, references, state.db.clone()).await
}

use crate::proxy::intent::trace::{GatewayBin, GatewayRef, HistoryObservation, Store};

async fn gateway_history<T: Send + 'static>(
    state: tauri::State<'_, crate::store::AppState>,
    action: impl FnOnce(&Store) -> history::Result<T> + Send + 'static,
) -> history::Result<T> {
    let store = state.proxy_service.intent_runtime.traces.clone();
    tauri::async_runtime::spawn_blocking(move || action(&store))
        .await
        .map_err(|_| "sessionHistory.readFailed")?
}

#[tauri::command]
pub(crate) async fn recent_history_observations(
    state: tauri::State<'_, crate::store::AppState>,
) -> history::Result<Vec<HistoryObservation>> {
    let db = state.db.clone();
    let client = state.proxy_service.intent_client.clone();
    let connections = state.proxy_service.agent_connections.clone();
    gateway_history(state, move |store| {
        let mut rows = store.history_observations()?;
        history::usage::gateway(&db, store, &mut rows, Some(&client));
        history::usage::zcode(
            &db,
            &connections,
            rows.iter_mut()
                .filter(|r| r.agent == access::Agent::Zcode)
                .map(|r| (&mut r.model, &mut r.provider)),
        );
        Ok(rows)
    })
    .await
}
#[tauri::command]
pub(crate) async fn gateway_history_trash_list(
    state: tauri::State<'_, crate::store::AppState>,
) -> history::Result<GatewayBin> {
    gateway_history(state, Store::gateway_trash_list).await
}
#[tauri::command]
pub(crate) async fn gateway_history_trash_move(
    state: tauri::State<'_, crate::store::AppState>,
    references: Vec<GatewayRef>,
) -> history::Result<()> {
    gateway_history(state, move |store| store.gateway_trash_move(&references)).await
}
#[tauri::command]
pub(crate) async fn gateway_history_trash_restore(
    state: tauri::State<'_, crate::store::AppState>,
    reference: GatewayRef,
) -> history::Result<()> {
    gateway_history(state, move |store| store.gateway_trash_restore(&reference)).await
}
#[tauri::command]
pub(crate) async fn gateway_history_trash_purge(
    reference: GatewayRef,
    state: tauri::State<'_, crate::store::AppState>,
) -> history::Result<()> {
    gateway_history(state, move |store| store.gateway_trash_purge(&reference)).await
}
#[tauri::command]
pub async fn read_doubao_account_history(
    reference: history::Reference,
    cursor: Option<String>,
    state: tauri::State<'_, crate::store::AppState>,
) -> history::Result<history::doubao_account::DesktopPage> {
    history::doubao_account::read(reference, cursor, state.db.clone()).await
}

#[tauri::command]
pub async fn read_native_history(
    reference: history::Reference,
    offset: usize,
    state: tauri::State<'_, crate::store::AppState>,
) -> history::Result<history::Detail> {
    if reference.agent == varyai_session_history::access::Agent::DoubaoWork {
        return history::detail_with_doubao_previews(reference, offset, state.db.clone()).await;
    }
    tauri::async_runtime::spawn_blocking(move || history::detail(reference, offset))
        .await
        .map_err(|_| "sessionHistory.readFailed")?
}
#[tauri::command]
pub async fn continue_native_history(action: history::Action) -> history::Result<history::Receipt> {
    tauri::async_runtime::spawn_blocking(move || history::action(action))
        .await
        .map_err(|_| "sessionHistory.readFailed")?
}

#[tauri::command]
pub async fn list_session_history_access() -> Result<Vec<access::Access>, &'static str> {
    tauri::async_runtime::spawn_blocking(access::list)
        .await
        .map_err(|_| "sessionHistory.error")?
}

#[tauri::command]
pub async fn set_global_session_history_access(
    mode: access::GlobalMode,
) -> Result<(), &'static str> {
    tauri::async_runtime::spawn_blocking(move || access::update_global(mode))
        .await
        .map_err(|_| "sessionHistory.error")?
}

#[tauri::command]
pub async fn set_session_history_access(
    agent: access::Agent,
    scope: Option<String>,
) -> Result<(), &'static str> {
    tauri::async_runtime::spawn_blocking(move || access::update(agent, scope.as_deref()))
        .await
        .map_err(|_| "sessionHistory.error")?
}

#[tauri::command]
pub async fn list_sessions() -> Result<Vec<session_manager::SessionMeta>, String> {
    let sessions = tauri::async_runtime::spawn_blocking(session_manager::scan_sessions)
        .await
        .map_err(|e| format!("Failed to scan sessions: {e}"))?;
    Ok(sessions)
}

#[tauri::command]
pub async fn get_session_messages(
    providerId: String,
    sourcePath: String,
) -> Result<Vec<session_manager::SessionMessage>, String> {
    let provider_id = providerId.clone();
    let source_path = sourcePath.clone();
    tauri::async_runtime::spawn_blocking(move || {
        session_manager::load_messages(&provider_id, &source_path)
    })
    .await
    .map_err(|e| format!("Failed to load session messages: {e}"))?
}

/// 在用户选定的终端里恢复一个会话。
///
/// # 安全边界：`command` 是刻意不加校验的
///
/// 本命令接受 renderer 传来的任意字符串并最终交给 shell。多份外部审计把这一点
/// 报成"IPC 任意命令执行"，这里明确记录为**已知并接受的风险**，而不是待修缺陷。
///
/// 依据是本应用把 renderer 当作可信边界。支撑这一判断的是以下事实，全部逐条
/// 核实过（2026-07）：
///
/// 1. 全库仅一处 `dangerouslySetInnerHTML`（`ProviderIcon.tsx`），其入参是图标
///    **名字**，经 `hasIcon()` 把关后从手工维护的构建期注册表取 SVG——用户与
///    深链接都只能给名字，给不了标记内容
/// 2. 前端无 `eval` / `new Function`
/// 3. `tauri.conf.json` 的 `frontendDist` 指向打包产物，webview 不加载任何远程
///    源；界面里也没有 `<iframe>` / `<webview>`
/// 4. CSP 为 `script-src 'self'`——既不允许内联脚本，也不允许外部脚本
///
/// 因此"攻击者能调用本 IPC"这一前提，成立时已意味着他能以当前用户身份执行代码；
/// 那种情况下绕道本命令并不会让他多拿到任何东西。
///
/// # 什么会推翻这个结论
///
/// 上面四条任意一条不再成立，本命令就必须改成**只接收 session / provider 标识、
/// 由后端从会话记录重建命令**。具体触发条件：
///
/// - 渲染任何来自网络或配置文件的富文本 / HTML / SVG 内容
/// - 引入 `<iframe>`、`<webview>`，或让 webview 导航到远程 origin
/// - 放宽 CSP 的 `script-src`（例如为了加载第三方脚本或统计 SDK）
/// - 引入任何在 renderer 内执行外部代码的机制
///
/// 相比之下 `cwd` 的处理**不属于**这条豁免：它是磁盘上扫来的项目路径，正常使用
/// 就可能含 `$(...)`，与 renderer 是否可信无关，因此在
/// `session_manager::terminal::shell_escape` 里做了完整的单引号转义。
#[tauri::command]
pub async fn launch_session_terminal(
    command: String,
    cwd: Option<String>,
    custom_config: Option<String>,
) -> Result<bool, String> {
    let command = command.clone();
    let cwd = cwd.clone();
    let custom_config = custom_config.clone();

    // Read preferred terminal from global settings
    let preferred = crate::settings::get_preferred_terminal();
    // Map global setting terminal names to session terminal names
    // Global uses "iterm2", session terminal uses "iterm"
    let target = match preferred.as_deref() {
        Some("iterm2") => "iterm".to_string(),
        Some(t) => t.to_string(),
        None => "terminal".to_string(), // Default to Terminal.app on macOS
    };

    tauri::async_runtime::spawn_blocking(move || {
        session_manager::terminal::launch_terminal(
            &target,
            &command,
            cwd.as_deref(),
            custom_config.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Failed to launch terminal: {e}"))??;

    Ok(true)
}

#[tauri::command]
pub async fn delete_session(
    providerId: String,
    sessionId: String,
    sourcePath: String,
) -> Result<bool, String> {
    let provider_id = providerId.clone();
    let session_id = sessionId.clone();
    let source_path = sourcePath.clone();

    tauri::async_runtime::spawn_blocking(move || {
        session_manager::delete_session(&provider_id, &session_id, &source_path)
    })
    .await
    .map_err(|e| format!("Failed to delete session: {e}"))?
}

#[tauri::command]
pub async fn delete_sessions(
    items: Vec<session_manager::DeleteSessionRequest>,
) -> Result<Vec<session_manager::DeleteSessionOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || session_manager::delete_sessions(&items))
        .await
        .map_err(|e| format!("Failed to delete sessions: {e}"))
}
