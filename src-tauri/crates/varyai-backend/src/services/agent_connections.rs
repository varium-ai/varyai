//! Agents consume a shared catalog. Receipts own only explicitly changed fields.
mod bridge;
pub mod claude_policy;
#[cfg(test)]
mod deepseek_recovery_tests;
pub mod desktop;
pub mod desktop_config;
pub mod document;
pub mod harness_credentials;
pub mod hermes;

pub fn hermes_history_home() -> Result<PathBuf, String> {
    hermes::selected_config()?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| FAILED.into())
}
#[cfg(test)]
mod harness_credentials_tests;
pub mod jsonc;
pub mod model_control;
pub mod native;
#[cfg(test)]
mod parity_tests;
mod picker;
pub mod projections;
pub use projections::wire_id;
pub mod bosagent;
#[cfg(test)]
mod readable_tests;
pub mod reasoning;
pub mod selection;
#[cfg(test)]
mod source_label_tests;
mod startup;
pub mod t3code;
mod visibility;
mod workbuddy_catalog;
#[cfg(test)]
mod workbuddy_catalog_tests;
use crate::{config::atomic_write_private, proxy::intent::Menu};
use document::Format;
pub use picker::{picker_models, PickerModel};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
pub use visibility::ModelVisibility;

pub const FAILED: &str = "agentConnections.failed";
pub const CONFLICT: &str = "agentConnections.conflict";
pub const EMPTY: &str = "agentConnections.noModels";
pub const INVALID_CONFIG: &str = "agentConnections.invalidConfig";
pub const PERMISSION_DENIED: &str = "agentConnections.permissionDenied";
pub const APPS: &[&str] = &[
    "claude-desktop",
    "claude",
    "pi",
    "workbuddy",
    "workbuddy-ai",
    "codex",
    "opencode",
    "gemini",
    "grokbuild",
    "openclaw",
    "hermes",
    "qoder",
    "kimi",
    "qwen",
    "zcode",
    "deepseek-harness",
    "t3code",
    "bosagent",
];
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    #[serde(skip)]
    pub api: &'static str,
    #[serde(skip)]
    pub native_model: Option<String>,
    pub output_tokens: Option<u64>,
    pub cost: Option<Value>,
    pub id: String,
    pub name: String,
    pub context_window: Option<u64>,
    #[serde(skip)]
    pub compact_at: Option<u64>,
    pub group: String,
    pub reasoning_levels: Vec<String>,
    pub reasoning: bool,
    pub default_reasoning_level: Option<String>,
    pub images: bool,
    pub icon: Option<String>,
}
pub fn model_wire<'a>(
    names: &'a BTreeMap<String, String>,
    visible: Option<&'a [String]>,
    alias: &'a str,
) -> &'a str {
    if let Some(wire) = visible.and_then(|visible| {
        visible
            .iter()
            .find(|wire| names.get(*wire).is_some_and(|target| target == alias))
    }) {
        return wire;
    }
    let legacy = projections::wire_id(alias);
    names
        .iter()
        .find(|(wire, target)| {
            target.as_str() == alias && wire.as_str() != alias && **wire != legacy
        })
        .map(|(wire, _)| wire.as_str())
        .unwrap_or(alias)
}

fn preferred_api<'a>(
    targets: impl Iterator<Item = &'a crate::proxy::intent::Target>,
) -> &'static str {
    let mut protocols = targets.map(|target| {
        if target.official {
            return "openai-responses";
        }
        target
            .upstream
            .as_ref()
            .and_then(|provider| {
                provider
                    .meta
                    .as_ref()
                    .and_then(|meta| meta.api_format.as_deref())
                    .or_else(|| {
                        provider
                            .settings_config
                            .get("apiFormat")
                            .and_then(Value::as_str)
                    })
            })
            .map(|api| match api {
                "openai_responses" | "responses" => "openai-responses",
                "anthropic" | "anthropic_messages" => "anthropic-messages",
                _ => "openai-completions",
            })
            .unwrap_or("openai-completions")
    });
    let first = protocols.next().unwrap_or("openai-completions");
    if protocols.all(|api| api == first) {
        first
    } else {
        "openai-completions"
    }
}

pub fn models(menu: &Menu) -> Vec<Model> {
    let mut models = menu
        .models
        .values()
        .filter_map(|model| {
            let session = menu.groups.get(&model.alias)?;
            let metadata = crate::services::intent_routing::context::Metadata::for_session(session);
            let mut published = json!({});
            metadata.publish(
                &menu.context_settings,
                crate::services::intent_routing::context::Metadata::session_typed_window(session),
                !session.targets.is_empty() && session.targets.iter().all(|target| target.official),
                &mut published,
            );
            Some(Model {
                api: preferred_api(session.menu_targets()),
                native_model: {
                    let mut targets = session.menu_targets();
                    targets.next().and_then(|first| {
                        targets
                            .all(|target| target.model == first.model)
                            .then(|| first.model.clone())
                    })
                },
                output_tokens: session
                    .menu_targets()
                    .map(|target| target.effort.output_tokens)
                    .collect::<Option<Vec<_>>>()
                    .and_then(|values| values.into_iter().min()),
                cost: {
                    let mut values = session
                        .menu_targets()
                        .map(|target| target.effort.cost.as_ref());
                    let first = values.next().flatten();
                    first
                        .filter(|first| values.all(|next| next == Some(*first)))
                        .cloned()
                },
                id: model.alias.clone(),
                name: model.label.clone(),
                context_window: metadata.context_window,
                compact_at: published["auto_compact_token_limit"].as_u64(),
                reasoning_levels: session.offered_levels(),
                reasoning: session.menu_targets().any(|target| target.effort.thinks()),
                default_reasoning_level: session.default_reasoning_level(),
                images: session
                    .menu_targets()
                    .any(|target| target.effort.images != Some(false)),
                icon: session
                    .targets
                    .first()
                    .and_then(|target| target.upstream.as_ref())
                    .and_then(|provider| provider.icon.clone()),
                group: if model.description == "VaryAI routing group" {
                    "routing".into()
                } else {
                    session
                        .targets
                        .first()
                        .and_then(|target| target.upstream.as_ref())
                        .map(|p| p.name.clone())
                        .or_else(|| {
                            session
                                .targets
                                .first()?
                                .credentials
                                .as_ref()
                                .map(|credentials| credentials.provider_name().to_owned())
                        })
                        .unwrap_or_else(|| session.group.name.clone())
                },
            })
        })
        .collect::<Vec<_>>();
    models.sort_by(|a, b| {
        (menu.order_of(&a.id), &a.name, &a.id).cmp(&(menu.order_of(&b.id), &b.name, &b.id))
    });
    models
}

pub fn working_window(model: &Model) -> Option<u64> {
    model
        .context_window
        .map(|window| model.compact_at.map_or(window, |at| at.min(window)))
}

pub fn project_claude_window(
    value: &mut Value,
    window: Option<u64>,
    previous: Option<&FileEdit>,
) -> Result<(), String> {
    let path = ["env".into(), "CLAUDE_CODE_MAX_CONTEXT_TOKENS".into()];
    if let Some(window) = window {
        return put(value, &path, Some(json!(window.to_string())));
    }
    // Release a previously managed window when the route has no declared limit.
    if let Some(file) = previous.filter(|file| {
        file.fields.iter().any(|owned| path.starts_with(owned))
            && at(value, &path) == at(&file.installed, &path)
    }) {
        let original = file.format.parse(file.original.as_deref())?;
        put(value, &path, at(&original, &path).cloned())?;
    }
    Ok(())
}

pub fn output_limit(model: &Model) -> Option<u64> {
    model.output_tokens.map(|tokens| {
        model
            .context_window
            .map_or(tokens, |window| tokens.min(window))
    })
}

pub fn pi_model(model: &Model) -> Value {
    let mut row = json!({"id":model.id,"name":model.name,"api":model.api,"input":if model.images { vec!["text", "image"] } else { vec!["text"] },"reasoning":model.reasoning || model.reasoning_levels.iter().any(|level| level != "none")});
    if model.api == "openai-responses" {
        row["compat"] = json!({"supportsStrictMode":true});
    } else if model.api == "anthropic-messages"
        && crate::proxy::thinking_optimizer::uses_adaptive_thinking(
            model.native_model.as_deref().unwrap_or(&model.id),
        )
    {
        row["compat"] = json!({"forceAdaptiveThinking":true});
    }
    if let Some(context) = model.context_window {
        row["contextWindow"] = json!(context);
    }
    if let Some(tokens) = output_limit(model) {
        row["maxTokens"] = json!(tokens);
    }
    if let Some(cost) = &model.cost {
        row["cost"] = cost.clone();
    }
    if !model.reasoning_levels.is_empty() {
        row["thinkingLevelMap"] =
            json!(["off", "minimal", "low", "medium", "high", "xhigh", "max"]
                .into_iter()
                .map(|level| {
                    let wire = if level == "off" { "none" } else { level };
                    (
                        level.to_owned(),
                        if model.reasoning_levels.iter().any(|known| known == wire) {
                            json!(wire)
                        } else {
                            Value::Null
                        },
                    )
                })
                .collect::<serde_json::Map<_, _>>());
    }
    row
}

pub fn opencode_model(model: &Model) -> Value {
    let mut row = json!({"name":model.name});
    row["modalities"] = json!({"input":if model.images {vec!["text", "image"]} else {vec!["text"]},"output":["text"]});
    row["reasoning"] =
        json!(model.reasoning || model.reasoning_levels.iter().any(|level| level != "none"));
    let output = output_limit(model);
    if model.context_window.is_some() || output.is_some() {
        row["limit"] = json!({
            "context":model.context_window.unwrap_or(0),
            "output":output.unwrap_or(0)
        });
    }
    if let Some(cost) = &model.cost {
        row["cost"] = json!({"input":cost["input"],"output":cost["output"],"cache_read":cost["cacheRead"],"cache_write":cost["cacheWrite"]});
    }
    if !model.reasoning_levels.is_empty() {
        row["variants"] = json!(model
            .reasoning_levels
            .iter()
            .map(|level| (level.clone(), json!({"reasoningEffort":level})))
            .collect::<serde_json::Map<_, _>>());
    }
    row
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub app: String,
    pub enabled: bool,
    pub configured: bool,
    pub recovery_pending: bool,
    pub recovery_reason: Option<RecoveryReason>,
    pub model: Option<String>,
    pub restart_required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reload_state: Option<ReloadState>,
    pub desktop_state: Option<desktop::State>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_compatibility: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub configuration_issue: Option<super::intent_routing::client::ConfigurationIssue>,
}
// The wire type remains available on platforms without a Codex desktop worker.
#[cfg_attr(not(any(target_os = "macos", windows, test)), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReloadState {
    Current,
    StaleCatalog,
    WaitingForIdle,
    Restarting,
    Failed,
    Stopped,
}
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryReason {
    BridgePending,
    BridgeSetupRequired,
    BridgeSignInRequired,
    BridgeModelRejected,
    BridgeSelectionPending,
    ConfigurationChanged,
    ConnectionInactive,
    Orphaned,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Receipt {
    pub app: String,
    pub token: String,
    pub model: String,
    pub model_map: BTreeMap<String, String>,
    // Desktop stores canonical identities; other agents store current picker IDs.
    #[serde(default)]
    pub visible_models: Option<Vec<String>>,
    pub files: Vec<FileEdit>,
    #[serde(default)]
    pub suspended: bool,
    #[serde(default)]
    pub applied_at_ms: Option<i64>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct FileEdit {
    #[serde(default)]
    pub format: Format,
    pub path: PathBuf,
    pub original: Option<String>,
    pub installed: Value,
    #[serde(default)]
    pub previous: Option<Value>,
    pub fields: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    desktop: Option<desktop_config::Kind>,
    #[serde(default)]
    desktop_carried: bool,
}
const MAX_CONNECTION_FILE_BYTES: usize = 4 * 1024 * 1024;
const READ_RETRY_ATTEMPTS: usize = 6;

fn io_error(error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::PermissionDenied {
        PERMISSION_DENIED.into()
    } else {
        FAILED.into()
    }
}

#[cfg(any(windows, test))]
fn is_transient_windows_file_error(raw_os_error: Option<i32>) -> bool {
    // Win32 ERROR_ACCESS_DENIED (5), ERROR_SHARING_VIOLATION (32), and
    // ERROR_LOCK_VIOLATION (33) can surface briefly during concurrent ReplaceFileW.
    matches!(raw_os_error, Some(5 | 32 | 33))
}

fn is_transient_read_error(error: &std::io::Error) -> bool {
    #[cfg(windows)]
    {
        error.kind() == std::io::ErrorKind::NotFound
            || is_transient_windows_file_error(error.raw_os_error())
    }
    #[cfg(not(windows))]
    {
        error.kind() == std::io::ErrorKind::NotFound
    }
}

pub fn read(path: &Path) -> Result<Option<String>, String> {
    for attempt in 0..READ_RETRY_ATTEMPTS {
        let should_retry = match fs::symlink_metadata(path) {
            Ok(meta)
                if meta.file_type().is_symlink()
                    || meta.len() > MAX_CONNECTION_FILE_BYTES as u64 =>
            {
                return Err(FAILED.into());
            }
            Ok(_) => match fs::read_to_string(path) {
                Ok(text) => return Ok(Some(text)),
                Err(error) => {
                    if attempt + 1 < READ_RETRY_ATTEMPTS && is_transient_read_error(&error) {
                        true
                    } else if error.kind() == std::io::ErrorKind::NotFound {
                        return Ok(None);
                    } else {
                        return Err(io_error(&error));
                    }
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                if attempt + 1 < READ_RETRY_ATTEMPTS && is_transient_read_error(&error) {
                    true
                } else {
                    return Err(io_error(&error));
                }
            }
        };
        if should_retry {
            std::thread::sleep(std::time::Duration::from_millis(5 * (attempt as u64 + 1)));
        }
    }
    Err(FAILED.into())
}
fn replace_checked(
    path: &Path,
    expected: Option<&str>,
    replacement: Option<&str>,
) -> Result<(), String> {
    let live = read(path)?;
    if live.as_deref() != expected {
        log::warn!(
            "[AgentConnections] replace_checked CONFLICT at initial-read: path={:?} expected_len={:?} live_len={:?}",
            path,
            expected.map(str::len),
            live.as_deref().map(str::len),
        );
        return Err(CONFLICT.into());
    }
    if expected == replacement {
        return Ok(());
    }
    let parent = path.parent().ok_or(FAILED)?;
    fs::create_dir_all(parent).map_err(|_| FAILED)?;
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let staged = parent.join(format!(".vary-connection-{suffix}.staged"));
    let held = parent.join(format!(".vary-connection-{suffix}.original"));
    if let Some(text) = replacement {
        atomic_write_private(&staged, text.as_bytes()).map_err(|_| FAILED)?;
    }
    let result = (|| {
        if expected.is_some() {
            fs::rename(path, &held).map_err(|e| {
                log::warn!(
                    "[AgentConnections] replace_checked CONFLICT at rename: path={:?} err={:?}",
                    path,
                    e
                );
                CONFLICT
            })?;
            let held_text = read(&held)?;
            if held_text.as_deref() != expected {
                log::warn!(
                    "[AgentConnections] replace_checked CONFLICT at held-verify: path={:?} expected_len={:?} held_len={:?}",
                    path,
                    expected.map(str::len),
                    held_text.as_deref().map(str::len),
                );
                let _ = fs::hard_link(&held, path).map(|_| fs::remove_file(&held));
                return Err(CONFLICT.into());
            }
        }
        if replacement.is_some() && fs::hard_link(&staged, path).is_err() {
            log::warn!(
                "[AgentConnections] replace_checked CONFLICT at hard_link: path={:?} staged={:?}",
                path,
                staged,
            );
            if expected.is_some() {
                let _ = fs::hard_link(&held, path).map(|_| fs::remove_file(&held));
            }
            return Err(CONFLICT.into());
        }
        if expected.is_some() {
            fs::remove_file(&held).map_err(|_| FAILED)?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(staged);
    result
}
fn parse(text: Option<&str>) -> Result<Value, String> {
    let value: Value = serde_json::from_str(text.unwrap_or("{}")).map_err(|_| INVALID_CONFIG)?;
    if !value.is_object() && !value.is_array() {
        return Err(INVALID_CONFIG.into());
    }
    Ok(value)
}
pub fn at<'a>(value: &'a Value, parts: &[String]) -> Option<&'a Value> {
    parts.iter().try_fold(value, |node, part| node.get(part))
}
pub fn put(value: &mut Value, parts: &[String], next: Option<Value>) -> Result<(), String> {
    let Some((first, rest)) = parts.split_first() else {
        *value = next.ok_or(FAILED)?;
        return Ok(());
    };
    let obj = value.as_object_mut().ok_or(FAILED)?;
    if rest.is_empty() {
        match next {
            Some(next) => {
                obj.insert(first.clone(), next);
            }
            None => {
                obj.remove(first);
            }
        }
    } else {
        if !obj.contains_key(first) {
            if next.is_none() {
                return Ok(());
            }
            obj.insert(first.clone(), json!({}));
        }
        let node = obj.get_mut(first).ok_or(FAILED)?;
        put(node, rest, next)?;
        if node.as_object().is_some_and(|node| node.is_empty()) {
            obj.remove(first);
        }
    }
    Ok(())
}
fn changes(
    before: Option<&Value>,
    after: Option<&Value>,
    prefix: Vec<String>,
    out: &mut Vec<Vec<String>>,
) {
    if before == after {
        return;
    }
    if let Some(b) = after
        .and_then(Value::as_object)
        .filter(|_| before.is_none_or(Value::is_object))
    {
        let empty = serde_json::Map::new();
        let a = before.and_then(Value::as_object).unwrap_or(&empty);
        let mut keys = a.keys().chain(b.keys()).collect::<Vec<_>>();
        keys.sort();
        keys.dedup();
        for key in keys {
            let mut path = prefix.clone();
            path.push(key.clone());
            changes(a.get(key), b.get(key), path, out);
        }
    } else {
        out.push(prefix);
    }
}
impl FileEdit {
    pub fn prepare(
        path: PathBuf,
        update: impl FnOnce(&mut Value) -> Result<(), String>,
    ) -> Result<Self, String> {
        Self::prepare_document(path, false, update)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn prepare_document(
        path: PathBuf,
        allow_array: bool,
        update: impl FnOnce(&mut Value) -> Result<(), String>,
    ) -> Result<Self, String> {
        Self::prepare_inner(path, Format::Json, allow_array, update)
    }
    pub fn prepare_format(
        path: PathBuf,
        format: Format,
        update: impl FnOnce(&mut Value) -> Result<(), String>,
    ) -> Result<Self, String> {
        Self::prepare_inner(path, format, false, update)
    }
    fn prepare_inner(
        path: PathBuf,
        format: Format,
        allow_array: bool,
        update: impl FnOnce(&mut Value) -> Result<(), String>,
    ) -> Result<Self, String> {
        let original = read(&path)?;
        let before = format.parse(original.as_deref())?;
        if !allow_array && !before.is_object() {
            return Err(FAILED.into());
        }
        let mut installed = before.clone();
        update(&mut installed)?;
        let mut fields = Vec::new();
        changes(Some(&before), Some(&installed), vec![], &mut fields);
        if !allow_array && fields.iter().any(Vec::is_empty) {
            return Err(FAILED.into());
        }
        Ok(Self {
            format,
            path,
            original,
            installed,
            previous: None,
            fields,
            desktop: None,
            desktop_carried: false,
        })
    }
    pub fn for_desktop(mut self, kind: desktop_config::Kind) -> Self {
        self.desktop = Some(kind);
        self.desktop_carried = matches!(
            kind,
            desktop_config::Kind::Mode | desktop_config::Kind::Carry
        );
        for field in &mut self.fields {
            if field.first().is_some_and(|key| key == "mcpServers") && field.len() > 2 {
                field.truncate(2);
            }
        }
        self.fields.sort();
        self.fields.dedup();
        self
    }
    pub fn intact(&self) -> Result<bool, String> {
        let live = self.format.parse(read(&self.path)?.as_deref())?;
        if let Some(kind) = self.desktop {
            return desktop_config::intact(self, &live, kind);
        }
        Ok(self
            .fields
            .iter()
            .all(|field| at(&live, field) == at(&self.installed, field)))
    }
    fn restorable(&self) -> Result<bool, String> {
        if let Some(kind) = self.desktop {
            return desktop_config::restoration(self, kind, false).map(|_| true);
        }
        let live = self.format.parse(read(&self.path)?.as_deref())?;
        let original = self.format.parse(self.original.as_deref())?;
        Ok(self.fields.iter().all(|field| {
            at(&live, field) == at(&self.installed, field)
                || at(&live, field) == at(&original, field)
                || self
                    .previous
                    .as_ref()
                    .is_some_and(|previous| at(&live, field) == at(previous, field))
                || self.owns_changed_bosagent_endpoint(field, &live)
        }))
    }
    fn owns_changed_bosagent_endpoint(&self, field: &[String], live: &Value) -> bool {
        matches!(
            self.format,
            Format::BosAgentRegistry | Format::BosAgentRuntime
        ) && bosagent::owns_changed_endpoint(field, live, &self.installed)
    }
    fn needs_jsonc_repair(&self) -> bool {
        matches!(self.format, Format::Jsonc)
            && self
                .original
                .as_deref()
                .is_some_and(|text| jsonc::parse(text).is_err())
    }
    pub fn write(&self) -> Result<(), String> {
        self.write_document()?;
        if matches!(self.format, Format::HarnessCredentials) {
            harness_credentials::secure(&self.path)?;
        }
        Ok(())
    }
    fn write_document(&self) -> Result<(), String> {
        if self.format.parse(self.original.as_deref())? == self.installed
            && !self.needs_jsonc_repair()
        {
            return replace_checked(
                &self.path,
                self.original.as_deref(),
                self.original.as_deref(),
            );
        }
        replace_checked(
            &self.path,
            self.original.as_deref(),
            Some(
                &self
                    .format
                    .encode(self.original.as_deref(), &self.installed)?,
            ),
        )
    }
    pub fn restore(&self) -> Result<(), String> {
        self.restore_fields(false)
    }
    fn restore_fields(&self, keep_changed: bool) -> Result<(), String> {
        if let Some(kind) = self.desktop {
            return desktop_config::restoration(self, kind, keep_changed)?.write();
        }
        let text = read(&self.path)?;
        let mut live = self.format.parse(text.as_deref())?;
        let original = self.format.parse(self.original.as_deref())?;
        // An already restored projection must not reformat later user edits.
        if self
            .fields
            .iter()
            .all(|field| at(&live, field) == at(&original, field))
        {
            return Ok(());
        }
        let ours = |field: &Vec<String>| {
            at(&live, field) == at(&self.installed, field)
                || at(&live, field) == at(&original, field)
                || self
                    .previous
                    .as_ref()
                    .is_some_and(|previous| at(&live, field) == at(previous, field))
                || self.owns_changed_bosagent_endpoint(field, &live)
        };
        if !keep_changed && !self.fields.iter().all(ours) {
            return Err(CONFLICT.into());
        }
        let fields = self
            .fields
            .iter()
            .filter(|field| ours(field))
            .collect::<Vec<_>>();
        if fields.is_empty() {
            return Ok(());
        }
        for field in fields {
            put(&mut live, field, at(&original, field).cloned())?;
        }
        if matches!(self.format, Format::Cordis) && live.get("providers").is_none() {
            live["providers"] = json!({});
        }
        if matches!(self.format, Format::Cordis) && live.get("selection").is_none() {
            live["selection"] = json!([]);
        }
        if matches!(self.format, Format::Cordis) && live.get("legacyProviders").is_none() {
            live["legacyProviders"] = json!(false);
        }
        if matches!(self.format, Format::Cordis) && keep_changed {
            let selected = crate::services::deepseek_harness::selection(&live);
            let removed = selected["provider"].as_str().is_some_and(|provider| {
                provider.starts_with("varyai-")
                    && !live["providers"].as_object().is_some_and(|entries| {
                        entries
                            .values()
                            .any(|entry| entry["config"]["providers"].get(provider).is_some())
                    })
            });
            if removed {
                live["selection"] = original["selection"].clone();
            }
        }
        let restored = if live == original && !self.needs_jsonc_repair() {
            self.original.clone()
        } else {
            Some(self.format.encode(text.as_deref(), &live)?)
        };
        replace_checked(&self.path, text.as_deref(), restored.as_deref())?;
        Ok(())
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DesktopFreshness {
    app: String,
    applied_at_ms: i64,
    files: Vec<DesktopFingerprint>,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct DesktopFingerprint {
    path: PathBuf,
    digest: Option<String>,
}
impl DesktopFingerprint {
    fn capture(path: PathBuf) -> Result<Self, String> {
        use sha2::{Digest, Sha256};
        let digest = read(&path)?.map(|text| format!("{:x}", Sha256::digest(text.as_bytes())));
        Ok(Self { path, digest })
    }
    fn intact(&self) -> bool {
        Self::capture(self.path.clone()).is_ok_and(|current| current == *self)
    }
}

pub struct Manager {
    pub root: PathBuf,
}

pub fn same_native_path(left: &Path, right: &Path) -> bool {
    let resolve = |path: &Path| {
        path.canonicalize().unwrap_or_else(|_| {
            path.parent()
                .and_then(|parent| parent.canonicalize().ok())
                .zip(path.file_name())
                .map(|(parent, name)| parent.join(name))
                .unwrap_or_else(|| path.to_path_buf())
        })
    };
    resolve(left) == resolve(right)
}

fn workbuddy_connection_path(app: &str) -> Result<Option<PathBuf>, String> {
    if !matches!(app, "workbuddy" | "workbuddy-ai") {
        return Ok(None);
    }
    let domestic = crate::workbuddy_config::get_workbuddy_config_path();
    let international = crate::workbuddy_config::get_workbuddy_ai_config_path();
    if same_native_path(&domestic, &international) {
        return Err(CONFLICT.into());
    }
    Ok(Some(if app == "workbuddy" {
        domestic
    } else {
        international
    }))
}

impl Manager {
    pub fn build(
        &self,
        app: &str,
        menu: &Menu,
        origin: &str,
        selected: &str,
    ) -> Result<Receipt, String> {
        if let Some(adapter) = crate::agent_plugin::global_registry()
            .and_then(|registry| registry.get_by_str(app))
            .and_then(|plugin| plugin.integration())
        {
            adapter.validate_before_build(self)?;
        } else if let Some(path) = workbuddy_connection_path(app)? {
            let other = if app == "workbuddy" {
                "workbuddy-ai"
            } else {
                "workbuddy"
            };
            if self.load(other)?.is_some_and(|receipt| {
                receipt
                    .files
                    .iter()
                    .any(|file| same_native_path(&file.path, &path))
            }) {
                return Err(CONFLICT.into());
            }
        }
        build_with_token(
            app,
            menu,
            origin,
            selected,
            new_token(),
            &self.visibility_for(app)?,
            None,
        )
    }
    pub fn owns(&self, app: &str) -> bool {
        if let Some(edition) = crate::services::trae_bridge::shared::Edition::parse(app) {
            return self.bridge_for(edition).bridge_owned();
        }
        APPS.contains(&app) && app != "codex" && self.load(app).map_or(true, |r| r.is_some())
    }
    fn path(&self, app: &str) -> Result<PathBuf, String> {
        if !APPS.contains(&app) || app == "codex" {
            return Err(FAILED.into());
        }
        Ok(self.root.join(format!("{app}.json")))
    }
    fn model_choice_path(&self, app: &str) -> Option<PathBuf> {
        (APPS.contains(&app) || super::trae_bridge::shared::Edition::parse(app).is_some())
            .then(|| self.root.join("model-choices").join(format!("{app}.json")))
    }
    pub fn remembered_model(&self, app: &str) -> Option<String> {
        let text = read(&self.model_choice_path(app)?).ok().flatten()?;
        serde_json::from_str::<String>(&text)
            .ok()
            .filter(|model| !model.is_empty())
    }
    fn remember_model(&self, app: &str, model: Option<&str>) {
        let (Some(path), Some(model)) = (self.model_choice_path(app), model) else {
            return;
        };
        if atomic_write_private(&path, json!(model).to_string().as_bytes()).is_err() {
            log::warn!("Agent model preference could not be saved");
        }
    }
    pub fn load(&self, app: &str) -> Result<Option<Receipt>, String> {
        let Some(text) = read(&self.path(app)?)? else {
            return Ok(None);
        };
        let mut receipt: Receipt = serde_json::from_str(&text).map_err(|_| FAILED)?;
        if receipt.app != app || receipt.files.is_empty() {
            return Err(FAILED.into());
        }
        for file in &mut receipt.files {
            if matches!(file.format, Format::Cordis) {
                file.installed = super::deepseek_harness::normalize(&file.installed)?;
                if let Ok(live) = file.format.parse(read(&file.path)?.as_deref()) {
                    file.installed = super::deepseek_harness::adopt(&file.installed, &live);
                }
                file.previous = file
                    .previous
                    .as_ref()
                    .map(super::deepseek_harness::normalize)
                    .transpose()?;
            }
        }
        if app == "qwen" {
            for file in &mut receipt.files {
                if matches!(file.format, Format::Json) {
                    file.format = Format::Jsonc;
                }
            }
        }
        if app == "opencode" {
            for file in &mut receipt.files {
                if matches!(file.format, Format::Json5) {
                    file.format = Format::Jsonc;
                }
            }
        }
        desktop_config::adopt(&mut receipt);
        if app == "bosagent" {
            let mut adopted = receipt.clone();
            if bosagent::adopt(&mut adopted).is_ok() {
                receipt = adopted;
            }
        }
        let mut adopted = receipt.clone();
        if workbuddy_catalog::adopt(&mut adopted).is_ok() {
            receipt = adopted;
        }
        let mut adopted = receipt.clone();
        if selection::adopt(&mut adopted).is_ok() {
            receipt = adopted;
        }
        Ok(Some(receipt))
    }
    fn desktop_freshness_path(&self, app: &str) -> Result<PathBuf, String> {
        if !desktop::supports_restart(app) {
            return Err("agentConnections.restartUnsupported".into());
        }
        Ok(self.root.join(format!("{app}-desktop-freshness.json")))
    }
    fn desktop_freshness(&self, app: &str) -> Result<Option<DesktopFreshness>, String> {
        if !desktop::supports_restart(app) {
            return Ok(None);
        }
        let Some(text) = read(&self.desktop_freshness_path(app)?)? else {
            return Ok(None);
        };
        let freshness: DesktopFreshness = serde_json::from_str(&text).map_err(|_| FAILED)?;
        if freshness.app != app || freshness.files.is_empty() || freshness.applied_at_ms <= 0 {
            return Err(FAILED.into());
        }
        Ok(freshness
            .files
            .iter()
            .all(DesktopFingerprint::intact)
            .then_some(freshness))
    }
    fn desktop_restoration_snapshot(receipt: &Receipt) -> Result<Vec<DesktopFingerprint>, String> {
        if !desktop::supports_restart(&receipt.app) {
            return Ok(vec![]);
        }
        receipt
            .files
            .iter()
            .map(|file| DesktopFingerprint::capture(file.path.clone()))
            .collect()
    }
    fn record_desktop_restoration(
        &self,
        receipt: &Receipt,
        before: Vec<DesktopFingerprint>,
    ) -> Result<(), String> {
        if !desktop::supports_restart(&receipt.app) {
            return Ok(());
        }
        let files = Self::desktop_restoration_snapshot(receipt)?;
        if files == before || !startup::restoration_changed(receipt)? {
            return Ok(());
        }
        let freshness = DesktopFreshness {
            app: receipt.app.clone(),
            applied_at_ms: chrono::Utc::now().timestamp_millis(),
            files,
        };
        atomic_write_private(
            &self.desktop_freshness_path(&receipt.app)?,
            &serde_json::to_vec(&freshness).map_err(|_| FAILED)?,
        )
        .map_err(|_| FAILED.into())
    }
    fn desktop_selection_matches(&self, app: &str) -> bool {
        let Some(path) = workbuddy_connection_path(app).ok().flatten() else {
            return true;
        };
        match self.load(app) {
            Ok(Some(receipt)) => receipt
                .files
                .iter()
                .any(|file| same_native_path(&file.path, &path)),
            Ok(None) => self.desktop_freshness(app).is_ok_and(|freshness| {
                freshness.is_some_and(|freshness| {
                    freshness
                        .files
                        .iter()
                        .any(|file| same_native_path(&file.path, &path))
                })
            }),
            Err(_) => false,
        }
    }
    pub fn status(&self, app: &str) -> Result<Status, String> {
        self.status_with_desktop(app, |app, applied_ms| {
            self.desktop_selection_matches(app)
                .then(|| desktop::state(app, applied_ms))
                .flatten()
        })
    }
    fn status_with_desktop(
        &self,
        app: &str,
        state: impl FnOnce(&str, Option<i64>) -> Option<desktop::State>,
    ) -> Result<Status, String> {
        let receipt = self.load(app)?;
        let remembered = receipt
            .is_none()
            .then(|| self.remembered_model(app))
            .flatten();
        let configured = receipt.as_ref().is_some_and(|receipt| {
            !receipt.suspended
                && receipt
                    .files
                    .iter()
                    .all(|file| file.intact().unwrap_or(false))
                && (app != "bosagent"
                    || bosagent::root().is_ok_and(|root| bosagent::uses_root(receipt, &root)))
        });
        let desktop_state = if configured {
            state(app, receipt.as_ref().and_then(|r| r.applied_at_ms))
        } else if receipt.is_none() || receipt.as_ref().is_some_and(|receipt| receipt.suspended) {
            self.desktop_freshness(app)?
                .and_then(|freshness| state(app, Some(freshness.applied_at_ms)))
        } else {
            None
        };
        Ok(Status {
            app: app.into(),
            enabled: configured,
            configured,
            recovery_pending: receipt.as_ref().is_some_and(|r| !r.suspended) && !configured,
            recovery_reason: (receipt.as_ref().is_some_and(|r| !r.suspended) && !configured)
                .then_some(RecoveryReason::ConfigurationChanged),
            model: receipt
                .and_then(|r| {
                    if app == "claude-desktop"
                        && r.visible_models.as_ref().is_some_and(Vec::is_empty)
                    {
                        None
                    } else {
                        Some(r.model)
                    }
                })
                .or(remembered),
            restart_required: desktop_state == Some(desktop::State::RestartRequired),
            reload_state: None,
            desktop_state,
            native_compatibility: None,
            configuration_issue: None,
        })
    }
    pub fn restart_desktop(&self, app: &str) -> Result<(), String> {
        desktop::restart_manual(app)
    }
    #[cfg(test)]
    fn restart_desktop_with(
        &self,
        app: &str,
        restart: impl FnOnce(Option<i64>, &dyn Fn() -> bool) -> Result<(), String>,
    ) -> Result<(), String> {
        if !desktop::supports_restart(app) {
            return Err("agentConnections.restartUnsupported".into());
        }
        let receipt = self.load(app)?;
        if receipt.is_none() || receipt.as_ref().is_some_and(|receipt| receipt.suspended) {
            let freshness = self.desktop_freshness(app)?.ok_or(CONFLICT)?;
            let valid = || {
                self.load(app).is_ok_and(|current| {
                    current.is_none() || current.is_some_and(|current| current.suspended)
                }) && self
                    .desktop_freshness(app)
                    .is_ok_and(|current| current.as_ref() == Some(&freshness))
            };
            return restart(Some(freshness.applied_at_ms), &valid);
        }
        let receipt = receipt.ok_or(CONFLICT)?;
        let valid = || {
            self.load(app).is_ok_and(|current| {
                current.is_some_and(|current| {
                    !current.suspended
                        && current.token == receipt.token
                        && current.applied_at_ms == receipt.applied_at_ms
                        && current.model == receipt.model
                        && current
                            .files
                            .iter()
                            .all(|file| file.intact().unwrap_or(false))
                })
            })
        };
        restart(receipt.applied_at_ms, &valid)
    }
    pub fn install(&self, mut receipt: Receipt) -> Result<(), String> {
        let path = self.path(&receipt.app)?;
        if read(&path)?.is_some() {
            log::warn!(
                "[AgentConnections] install CONFLICT: receipt already exists at {:?}",
                path,
            );
            return Err(CONFLICT.into());
        }
        desktop_config::adopt(&mut receipt);
        desktop_config::restore_settings(&self.root, &mut receipt)?;
        // Journal before changing clients, including partial failures and crash recovery.
        atomic_write_private(&path, &serde_json::to_vec(&receipt).map_err(|_| FAILED)?)
            .map_err(|_| FAILED)?;
        for (index, file) in receipt.files.iter().enumerate() {
            if let Err(error) = file.write() {
                let mut restored = true;
                for previous in receipt.files[..=index].iter().rev() {
                    restored &= previous.restore().is_ok();
                }
                if restored {
                    let _ = fs::remove_file(&path);
                }
                return Err(error);
            }
        }
        self.sync_model_control(&receipt, false)?;
        if receipt.app == "pi" {
            crate::pi_config::session::ensure_installed();
        }
        self.remember_model(&receipt.app, Some(&receipt.model));
        Ok(())
    }
    pub fn refresh(&self, app: &str, menu: &Menu, origin: &str) -> Result<Option<Receipt>, String> {
        self.update(app, menu, origin, None)
    }
    pub fn refresh_for_reapply(
        &self,
        app: &str,
        menu: &Menu,
        origin: &str,
        selected: &str,
    ) -> Result<Option<Receipt>, String> {
        let old = self.load(app)?.ok_or(CONFLICT)?;
        if old.suspended
            || old.token.len() != 64
            || !old.token.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Ok(None);
        }
        self.update_existing(old, menu, origin, Some(selected), false)
    }
    pub fn update(
        &self,
        app: &str,
        menu: &Menu,
        origin: &str,
        selected: Option<&str>,
    ) -> Result<Option<Receipt>, String> {
        let Some(old) = self.load(app)? else {
            return Ok(None);
        };
        self.update_existing(old, menu, origin, selected, true)
    }
    fn update_existing(
        &self,
        old: Receipt,
        menu: &Menu,
        origin: &str,
        selected: Option<&str>,
        reclaim_changed_fields: bool,
    ) -> Result<Option<Receipt>, String> {
        let app = old.app.as_str();
        if app == "pi" && !old.suspended {
            crate::pi_config::session::ensure_installed();
        }
        let model = selected
            .or_else(|| menu.stand_in_direct(&old.model))
            .or_else(|| {
                menu.models
                    .values()
                    .any(|model| model.alias == old.model)
                    .then_some(old.model.as_str())
            })
            .or(menu.default_model.as_deref())
            .or_else(|| menu.models.values().map(|model| model.alias.as_str()).min())
            .unwrap_or(&old.model);
        let visibility = self.visibility_for(app)?;
        if app == "bosagent" && !bosagent::uses_root(&old, &bosagent::root()?) {
            if selected.is_none() || !reclaim_changed_fields {
                return Ok(None);
            }
            let next = build_with_token(app, menu, origin, model, new_token(), &visibility, None)?;
            self.release_for_reapply(app)?;
            self.install(next.clone())?;
            return Ok(Some(next));
        }
        if old.suspended {
            // Suspension already restored the projection, so fields edited after
            // that point are no longer ours. Keep them as the baseline instead of
            // failing on the receipt's now-stale original.
            for file in old.files.iter().rev() {
                file.restore_fields(true)?;
            }
            let mut next = build_with_token(
                app,
                menu,
                origin,
                model,
                old.token.clone(),
                &visibility,
                Some(&old),
            )?;
            desktop_config::restore_settings(&self.root, &mut next)?;
            // Restoring an unchanged projection after a gateway restart is not a new edit.
            // A client opened while the native configuration was restored must still reload.
            let reopened = if !desktop::supports_restart(app)
                || !startup::restoration_changed(&old).unwrap_or(true)
            {
                Some(false)
            } else {
                read(&self.desktop_freshness_path(app)?)
                    .ok()
                    .flatten()
                    .and_then(|text| serde_json::from_str::<DesktopFreshness>(&text).ok())
                    .filter(|freshness| freshness.app == app && freshness.applied_at_ms > 0)
                    .and_then(|freshness| desktop::launched_since(app, freshness.applied_at_ms))
            };
            next.applied_at_ms = startup::resumed_applied_at(&old, &next, reopened);
            atomic_write_private(
                &self.path(app)?,
                &serde_json::to_vec(&next).map_err(|_| FAILED)?,
            )
            .map_err(|_| FAILED)?;
            for file in &next.files {
                file.write()?;
            }
            self.sync_model_control(&next, false)?;
            self.remember_model(app, Some(&next.model));
            return Ok(Some(next));
        }
        if !old.files.iter().all(|file| {
            if app == "claude-desktop" {
                desktop_config::refreshable(file).unwrap_or(false)
            } else {
                file.intact().unwrap_or(false)
            }
        }) {
            if app == "deepseek-harness" {
                if let Some(next) = harness_credentials::rebuild_stripped(self, &old, || {
                    build_with_token(
                        app,
                        menu,
                        origin,
                        model,
                        old.token.clone(),
                        &visibility,
                        Some(&old),
                    )
                })? {
                    return Ok(Some(next));
                }
            }
            if !reclaim_changed_fields {
                return Ok(None);
            }
            // Desktop's gateway profile is the user's own routing choice:
            // endpoint/provider/protocol changes still require an explicit
            // recovery instead of being reclaimed by a passive refresh.
            if app == "claude-desktop" && selected.is_none() {
                return Err(CONFLICT.into());
            }
            // An explicit connection replaces changed routing fields. Validate
            // the new projection before archiving and releasing the old one.
            // External tools may rewrite shared config files at
            // any time; silently rebuild instead of surfacing a conflict.
            build_with_token(
                app,
                menu,
                origin,
                model,
                old.token.clone(),
                &visibility,
                Some(&old),
            )?;
            self.release_for_reapply(app)?;
            let next = build_with_token(
                app,
                menu,
                origin,
                model,
                old.token.clone(),
                &visibility,
                Some(&old),
            )?;
            self.install(next.clone())?;
            return Ok(Some(next));
        }
        let mut next = build_with_token(
            app,
            menu,
            origin,
            model,
            old.token.clone(),
            &visibility,
            Some(&old),
        )?;
        if next.files.len() != old.files.len()
            && !harness_credentials::upgrades(&old, &next)
            && !(app == "claude-desktop"
                && old
                    .files
                    .iter()
                    .all(|prior| next.files.iter().any(|file| file.path == prior.path))
                && next
                    .files
                    .iter()
                    .filter(|file| !old.files.iter().any(|prior| prior.path == file.path))
                    .all(|file| matches!(file.desktop, Some(desktop_config::Kind::Carry))))
        {
            if !reclaim_changed_fields {
                return Err(CONFLICT.into());
            }
            self.release_for_reapply(app)?;
            let rebuilt = build_with_token(
                app,
                menu,
                origin,
                model,
                old.token.clone(),
                &visibility,
                Some(&old),
            )?;
            self.install(rebuilt.clone())?;
            return Ok(Some(rebuilt));
        }
        if selected.is_none() {
            selection::preserve(&old, &mut next)?;
            if app == "bosagent" {
                bosagent::preserve_provider(&old, &mut next)?;
            }
        }
        let writes = next.files.clone();
        let unchanged = writes.iter().all(|file| {
            file.format
                .parse(file.original.as_deref())
                .is_ok_and(|original| original == file.installed)
                && !file.needs_jsonc_repair()
        });
        if unchanged {
            next.applied_at_ms = old.applied_at_ms;
        }
        for file in &mut next.files {
            let prior = old.files.iter().find(|prior| prior.path == file.path);
            let Some(prior) = prior else {
                continue;
            };
            file.original = prior.original.clone();
            file.previous = Some(prior.installed.clone());
            file.fields.extend(prior.fields.iter().cloned());
            file.fields.sort();
            file.fields.dedup();
            let mut owned: Vec<Vec<String>> = Vec::new();
            for field in std::mem::take(&mut file.fields) {
                if !owned.iter().any(|parent| field.starts_with(parent)) {
                    owned.push(field);
                }
            }
            file.fields = owned;
        }
        if !startup::changed(&old, &next) {
            next.applied_at_ms = old.applied_at_ms;
        }
        if unchanged
            && next.model == old.model
            && next.model_map == old.model_map
            && next.visible_models == old.visible_models
            && next
                .files
                .iter()
                .zip(&old.files)
                .all(|(next, old)| next.installed == old.installed)
        {
            self.sync_model_control(&old, false)?;
            return Ok(Some(old));
        }
        atomic_write_private(
            &self.path(app)?,
            &serde_json::to_vec(&next).map_err(|_| FAILED)?,
        )
        .map_err(|_| FAILED)?;
        for file in &writes {
            if let Err(error) = file.write() {
                if error == CONFLICT && reclaim_changed_fields {
                    self.release_for_reapply(app)?;
                    let rebuilt = build_with_token(
                        app,
                        menu,
                        origin,
                        model,
                        old.token.clone(),
                        &visibility,
                        Some(&old),
                    )?;
                    self.install(rebuilt.clone())?;
                    return Ok(Some(rebuilt));
                }
                return Err(error);
            }
        }
        self.sync_model_control(&next, false)?;
        self.remember_model(app, Some(&next.model));
        Ok(Some(next))
    }
    pub fn disconnect(&self, app: &str) -> Result<(), String> {
        let Some(receipt) = self.load(app)? else {
            return Ok(());
        };
        let all_restorable = receipt
            .files
            .iter()
            .all(|file| file.restorable().unwrap_or(false));
        if !all_restorable {
            let archive = self
                .root
                .join(format!("{app}-disconnect-recovery-{}.json", new_token()));
            atomic_write_private(&archive, &serde_json::to_vec(&receipt).map_err(|_| FAILED)?)
                .map_err(|_| FAILED)?;
        }
        desktop_config::save_settings(&self.root, &receipt)?;
        let before = Self::desktop_restoration_snapshot(&receipt)?;
        for file in receipt.files.iter().rev() {
            if all_restorable {
                file.restore()?;
            } else {
                file.restore_fields(true)?;
            }
        }
        self.record_desktop_restoration(&receipt, before)?;
        self.sync_model_control(&receipt, true)?;
        self.remember_model(app, Some(&receipt.model));
        fs::remove_file(self.path(app)?).map_err(|error| io_error(&error))
    }
    pub fn release_for_reapply(&self, app: &str) -> Result<(), String> {
        let receipt = self.load(app)?.ok_or(CONFLICT)?;
        if app == "deepseek-harness" {
            return harness_credentials::release(self, &receipt);
        }
        // Explicit reapplication retains external edits as the next connection's baseline.
        for file in &receipt.files {
            file.format.parse(read(&file.path)?.as_deref())?;
            if let Some(kind) = file.desktop {
                desktop_config::restoration(file, kind, true)?;
            }
        }
        let archive = self
            .root
            .join(format!("{app}-reapply-recovery-{}.json", new_token()));
        atomic_write_private(&archive, &serde_json::to_vec(&receipt).map_err(|_| FAILED)?)
            .map_err(|_| FAILED)?;
        desktop_config::save_settings(&self.root, &receipt)?;
        for file in receipt.files.iter().rev() {
            file.restore_fields(true)?;
        }
        if app == "zcode" {
            // Restoring owned fields can leave a required sibling array missing.
            for file in &receipt.files {
                if read(&file.path)?.is_none() {
                    continue;
                }
                FileEdit::prepare(file.path.clone(), |value| {
                    for parts in [
                        vec!["config", "providerConfigRules", "providerRules"],
                        vec!["config", "modelConfigRules", "providerModelRules"],
                        vec!["config", "modelConfigRules", "manualProviderModelRules"],
                    ] {
                        let parts = parts.into_iter().map(str::to_owned).collect::<Vec<_>>();
                        if at(value, &parts).is_none() {
                            put(value, &parts, Some(json!([])))?;
                        }
                    }
                    Ok(())
                })?
                .write()?;
            }
        }
        self.remember_model(app, Some(&receipt.model));
        fs::remove_file(self.path(app)?).map_err(|_| FAILED.into())
    }
    pub fn suspend(&self, app: &str) -> Result<(), String> {
        let Some(mut receipt) = self.load(app)? else {
            return Ok(());
        };
        if receipt.suspended {
            return Ok(());
        }
        if !receipt
            .files
            .iter()
            .all(|file| file.restorable().unwrap_or(false))
        {
            return Err(CONFLICT.into());
        }
        desktop_config::save_settings(&self.root, &receipt)?;
        receipt.suspended = true;
        atomic_write_private(
            &self.path(app)?,
            &serde_json::to_vec(&receipt).map_err(|_| FAILED)?,
        )
        .map_err(|_| FAILED)?;
        let before = Self::desktop_restoration_snapshot(&receipt)?;
        for file in receipt.files.iter().rev() {
            file.restore()?;
        }
        self.record_desktop_restoration(&receipt, before)?;
        Ok(())
    }
    pub fn codex_intent(&self) -> Result<Option<Option<String>>, String> {
        read(&self.root.join("codex-intent.json"))?
            .map(|text| serde_json::from_str(&text).map_err(|_| FAILED.into()))
            .transpose()
    }
    pub fn set_codex_intent(&self, selected: Option<&str>, enabled: bool) -> Result<(), String> {
        let path = self.root.join("codex-intent.json");
        if enabled {
            atomic_write_private(&path, &serde_json::to_vec(&selected).map_err(|_| FAILED)?)
                .map_err(|_| FAILED.to_owned())?;
            self.record_codex_desktop_application()?;
            self.remember_model("codex", selected);
            Ok(())
        } else {
            let selected = selected
                .map(str::to_owned)
                .or_else(|| self.codex_intent().ok().flatten().flatten());
            self.remember_model("codex", selected.as_deref());
            // Capture the restored configuration so a disconnected app can still
            // offer a restart to load the recovered settings.
            let _ = self.record_codex_desktop_application();
            match fs::remove_file(path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(_) => Err(FAILED.into()),
            }
        }
    }

    fn codex_desktop_freshness_path(&self) -> PathBuf {
        self.root.join("codex-desktop-freshness.json")
    }

    #[cfg(any(target_os = "macos", windows, test))]
    pub fn codex_startup_freshness(
        &self,
        config: &Path,
    ) -> Result<super::codex_app_server::freshness::Snapshot, String> {
        super::codex_app_server::freshness::sample(
            config,
            &self.root.join("codex-startup-freshness.json"),
        )
        .map_err(|_| FAILED.to_owned())
    }

    pub fn record_codex_desktop_application(&self) -> Result<(), String> {
        #[cfg(any(target_os = "macos", windows, test))]
        self.codex_startup_freshness(&crate::codex_config::get_codex_config_path())?;
        #[cfg(not(any(target_os = "macos", windows, test)))]
        {
            let freshness = DesktopFreshness {
                app: "codex".into(),
                applied_at_ms: chrono::Utc::now().timestamp_millis(),
                files: vec![DesktopFingerprint::capture(
                    crate::codex_config::get_codex_config_path(),
                )?],
            };
            atomic_write_private(
                &self.codex_desktop_freshness_path(),
                &serde_json::to_vec(&freshness).map_err(|_| FAILED)?,
            )
            .map_err(|_| FAILED.to_owned())?;
        }
        Ok(())
    }

    fn codex_applied_at_ms(&self) -> Result<Option<i64>, String> {
        // Preserve legacy receipts as a fallback until a semantic snapshot exists.
        #[cfg(any(target_os = "macos", windows, test))]
        if let Some(snapshot) = super::codex_app_server::freshness::load(
            &self.root.join("codex-startup-freshness.json"),
        )
        .map_err(|_| FAILED)?
        {
            return Ok(snapshot.applied_ms());
        }
        let Some(text) = read(&self.codex_desktop_freshness_path())? else {
            return Ok(None);
        };
        let freshness: DesktopFreshness = serde_json::from_str(&text).map_err(|_| FAILED)?;
        if freshness.app != "codex" || freshness.applied_at_ms <= 0 {
            return Err(FAILED.into());
        }
        Ok(Some(freshness.applied_at_ms))
    }

    pub fn codex_desktop_state(&self, status: &Status) -> Result<Option<desktop::State>, String> {
        if status.recovery_pending {
            return Ok(None);
        }
        let applied = self.codex_applied_at_ms()?;
        if applied.is_none() {
            return Ok(None);
        }
        // Connected, pending-intent, and restored fingerprints all need the same
        // desktop freshness check so the restart action stays consistent.
        Ok(desktop::state("codex", applied))
    }

    pub fn codex_model_restart_required(&self, status: &Status) -> Result<bool, String> {
        if status.recovery_pending {
            return Ok(false);
        }
        #[cfg(any(target_os = "macos", windows, test))]
        let applied = super::codex_app_server::freshness::load(
            &self.root.join("codex-startup-freshness.json"),
        )
        .map_err(|_| FAILED)?
        .and_then(|snapshot| snapshot.model_applied_ms());
        #[cfg(not(any(target_os = "macos", windows, test)))]
        let applied: Option<i64> = None;
        Ok(applied.is_some_and(|applied| {
            desktop::state("codex", Some(applied)) == Some(desktop::State::RestartRequired)
        }))
    }

    pub fn restart_codex_desktop(&self) -> Result<(), String> {
        desktop::restart("codex", None, || true)
    }

    fn doubaowork_freshness_path(&self) -> PathBuf {
        self.root.join("doubaowork-desktop-freshness.json")
    }

    pub fn record_doubaowork_desktop_application(&self) -> Result<(), String> {
        let freshness = DesktopFreshness {
            app: "doubaowork".into(),
            applied_at_ms: chrono::Utc::now().timestamp_millis(),
            files: vec![],
        };
        atomic_write_private(
            &self.doubaowork_freshness_path(),
            &serde_json::to_vec(&freshness).map_err(|_| FAILED)?,
        )
        .map_err(|_| FAILED.to_owned())
    }

    pub fn doubaowork_desktop_state(
        &self,
        enabled: bool,
    ) -> Result<Option<desktop::State>, String> {
        if !enabled {
            return Ok(None);
        }
        let applied = read(&self.doubaowork_freshness_path())?
            .and_then(|text| serde_json::from_str::<DesktopFreshness>(&text).ok())
            .filter(|freshness| freshness.app == "doubaowork" && freshness.applied_at_ms > 0)
            .map(|freshness| freshness.applied_at_ms);
        Ok(desktop::state("doubaowork", applied))
    }
}
#[cfg(any(test, feature = "test-support"))]
pub fn build(app: &str, menu: &Menu, origin: &str, selected: &str) -> Result<Receipt, String> {
    build_with_token(
        app,
        menu,
        origin,
        selected,
        new_token(),
        &ModelVisibility::default(),
        None,
    )
}
fn new_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}
fn build_with_token(
    app: &str,
    menu: &Menu,
    origin: &str,
    selected: &str,
    token: String,
    visibility: &ModelVisibility,
    previous: Option<&Receipt>,
) -> Result<Receipt, String> {
    let catalog = models(menu);
    if !catalog.iter().any(|m| m.id == selected) {
        return Err(EMPTY.into());
    }
    let base = format!("{origin}/connections/{app}");
    if app == "claude" {
        claude_policy::check()?;
    }
    let mut receipt = Receipt {
        app: app.into(),
        token: token.clone(),
        model: selected.into(),
        model_map: previous
            .map(|old| old.model_map.clone())
            .unwrap_or_default(),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: Some(chrono::Utc::now().timestamp_millis()),
    };
    if let Some(adapter) = crate::agent_plugin::global_registry()
        .and_then(|registry| registry.get_by_str(app))
        .and_then(|plugin| plugin.integration())
    {
        let mut ctx = crate::agent_plugin::ProjectionContext {
            catalog: &catalog,
            menu,
            base_url: &base,
            token: &token,
            selected,
            visibility,
            receipt: &mut receipt,
            previous,
        };
        adapter.project(&mut ctx)?;
        return Ok(receipt);
    }
    match app {
        "bosagent" => {
            bosagent::project(&bosagent::root()?, &catalog, &base, &mut receipt, previous)?
        }
        "t3code" => t3code::project(
            &t3code::settings_path(),
            &crate::services::intent_routing::client::menu_catalog(menu, "")?,
            &base,
            &mut receipt,
        )?,
        "claude" => {
            let (catalog, selected) =
                projections::named_catalog(&catalog, selected, &mut receipt.model_map);
            let selected_label = catalog
                .iter()
                .find(|model| model.id == selected)
                .map(|model| model.name.as_str())
                .ok_or(EMPTY)?;
            let path = crate::config::get_claude_settings_path();
            let previous_settings = previous
                .filter(|old| !old.suspended)
                .and_then(|old| old.files.iter().find(|file| file.path == path));
            receipt.files.push(FileEdit::prepare(path, |value| {
                for key in [
                    "ANTHROPIC_BASE_URL",
                    "ANTHROPIC_AUTH_TOKEN",
                    "ANTHROPIC_DEFAULT_SONNET_MODEL",
                    "ANTHROPIC_DEFAULT_OPUS_MODEL",
                    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                ] {
                    let next = if key == "ANTHROPIC_BASE_URL" {
                        base.as_str()
                    } else if key == "ANTHROPIC_AUTH_TOKEN" {
                        &token
                    } else {
                        &selected
                    };
                    put(value, &["env".into(), key.into()], Some(json!(next)))?;
                }
                for role in ["SONNET", "OPUS", "HAIKU"] {
                    put(
                        value,
                        &["env".into(), format!("ANTHROPIC_DEFAULT_{role}_MODEL_NAME")],
                        Some(json!(selected_label)),
                    )?;
                }
                for &key in claude_policy::CLOUD_SWITCHES {
                    put(value, &["env".into(), key.into()], Some(json!("0")))?;
                }
                put(value, &["env".into(), "ANTHROPIC_MODEL".into()], None)?;
                put(value, &["model".into()], Some(json!(selected)))?;
                let mut options = value
                    .pointer("/modelPicker/options")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                options.retain(|row| {
                    !row["model"].as_str().is_some_and(|id| {
                        id.starts_with("vary-provider/")
                            || id.starts_with("vary-auto/")
                            || previous.is_some_and(|old| old.model_map.contains_key(id))
                    })
                });
                options.extend(catalog.iter().map(
                    |model| json!({"model":model.id,"label":model.name,"description":"via VaryAI"}),
                ));
                put(
                    value,
                    &["modelPicker".into(), "options".into()],
                    Some(json!(options)),
                )?;
                put(
                    value,
                    &["modelPicker".into(), "replaceBuiltInOptions".into()],
                    Some(json!(true)),
                )?;
                if let Some(available) = value.get_mut("availableModels") {
                    let available = available.as_array_mut().ok_or(FAILED)?;
                    available.retain(|id| {
                        !id.as_str().is_some_and(|id| {
                            previous.is_some_and(|old| old.model_map.contains_key(id))
                        })
                    });
                    for model in &catalog {
                        let id = json!(model.id);
                        if !available.contains(&id) {
                            available.push(id);
                        }
                    }
                }
                let context = catalog
                    .iter()
                    .find(|m| m.id == selected)
                    .and_then(working_window);
                project_claude_window(value, context, previous_settings)?;
                let capabilities = reasoning::claude_capabilities(&catalog);
                put(
                    value,
                    &["env".into(), "CLAUDE_CODE_MODEL_CAPABILITIES".into()],
                    (!capabilities.is_empty()).then(|| json!(capabilities)),
                )?;
                put(value, &["env".into(), "ANTHROPIC_API_KEY".into()], None)
            })?);
        }
        "pi" => {
            let (catalog, selected) =
                projections::pi_catalog(&catalog, selected, &mut receipt.model_map);
            receipt.visible_models = Some(catalog.iter().map(|model| model.id.clone()).collect());
            receipt.files.push(FileEdit::prepare(crate::pi_config::get_pi_models_path().map_err(|_| FAILED)?, |value| {
                let models = catalog.iter().map(|model| {
                    let mut row = pi_model(model);
                    if model.api == "anthropic-messages" { row["baseUrl"] = json!(base); }
                    row
                }).collect::<Vec<_>>();
                put(value, &["providers".into(), "varyai".into()], Some(json!({"baseUrl":format!("{base}/v1"),"apiKey":token,"api":"openai-completions","models":models})))
            })?);
            receipt.files.push(FileEdit::prepare(
                crate::pi_config::get_pi_settings_path().map_err(|_| FAILED)?,
                |value| {
                    put(value, &["defaultProvider".into()], Some(json!("varyai")))?;
                    put(value, &["defaultModel".into()], Some(json!(selected)))?;
                    if let Some(scope) =
                        value.get_mut("enabledModels").and_then(Value::as_array_mut)
                    {
                        for entry in scope.iter_mut() {
                            if let Some(alias) =
                                entry.as_str().and_then(|id| id.strip_prefix("varyai/"))
                            {
                                let internal =
                                    receipt.model_map.get(alias).map_or(alias, String::as_str);
                                let name = model_wire(
                                    &receipt.model_map,
                                    receipt.visible_models.as_deref(),
                                    internal,
                                );
                                if name != alias {
                                    *entry = json!(format!("varyai/{name}"));
                                }
                            }
                        }
                        if !scope.is_empty() {
                            let reference = json!(format!("varyai/{selected}"));
                            if !scope.contains(&reference) {
                                scope.push(reference);
                            }
                        }
                    }
                    Ok(())
                },
            )?);
        }
        "workbuddy" | "workbuddy-ai" => {
            let path = workbuddy_connection_path(app)?.ok_or(FAILED)?;
            // WorkBuddy can show request IDs alongside names. Publish current
            // labels as IDs while retaining old aliases for existing chats.
            let (named, _) =
                projections::current_catalog(&catalog, selected, &mut receipt.model_map);
            receipt.visible_models = Some(named.iter().map(|model| model.id.clone()).collect());
            let named_models = named
                .iter()
                .map(|model| (model.id.clone(), model))
                .collect::<Vec<_>>();
            receipt.files.push(FileEdit::prepare_document(path, true, |value| {
            let array = value.is_array();
            if array { *value = json!({"models":value.take()}); }
            if value.get("models").is_some_and(|rows| !rows.is_array()) { return Err(FAILED.into()); }
            let mut rows = value.get("models").and_then(Value::as_array).cloned().unwrap_or_default();
            let previous = rows.iter().filter(|row| row["apiKey"].as_str() == Some(&token)).filter_map(|row| row["id"].as_str().map(str::to_owned)).collect::<Vec<_>>();
            rows.retain(|row| row["apiKey"].as_str() != Some(&token) && !named_models.iter().any(|(name, _)| row["id"] == *name));
            for (name, model) in &named_models {
                // The current source label must not be replaced by a retained
                // historical request ID, even when the client also shows it.
                let mut row = json!({"id":name,"name":model.name,"vendor":"Vary AI","apiKey":token,"url":format!("{base}/v1/chat/completions"),"supportsToolCall":true});
                reasoning::workbuddy(&mut row, model);
                if let Some(context) = model.context_window {
                    row["maxInputTokens"] = json!(context);
                    if context > 200_000 { row["contextWindow"] = json!({"supportedLengths":[200_000,context],"defaultLength":context}); }
                }
                rows.push(row);
            }
            value["models"] = json!(rows);
            if let Some(available) = value.get_mut("availableModels") { let available = available.as_array_mut().ok_or(FAILED)?; available.retain(|id| !id.as_str().is_some_and(|id| previous.iter().any(|old| old == id))); for (name, _) in &named_models { let id = json!(name); if !available.contains(&id) { available.push(id); } } }
            if array { *value = value["models"].take(); }
            Ok(())
        })?);
        }
        "opencode" => {
            let (catalog, selected) =
                projections::named_catalog(&catalog, selected, &mut receipt.model_map);
            receipt.files.push(FileEdit::prepare_format(crate::opencode_config::get_opencode_projection_path(), Format::Jsonc, |value| {
            let models = catalog.iter().map(|m| (m.id.clone(), opencode_model(m))).collect::<serde_json::Map<_,_>>();
            put(value, &["provider".into(), "varyai".into()], Some(json!({"npm":"@ai-sdk/openai-compatible","name":"Vary AI","options":{"baseURL":format!("{base}/v1"),"apiKey":token},"models":models})))?;
            put(value, &["model".into()], Some(json!(format!("varyai/{selected}"))))
        })?);
        }
        "claude-desktop" => {
            let visible = visibility.desktop_models(&catalog, selected);
            if let Some(default) = visible.first() {
                receipt.model = default.id.clone();
            }
            let (mut files, _) = crate::claude_desktop_config::shared_catalog_edits(
                &base,
                &token,
                previous
                    .filter(|old| !old.suspended)
                    .map(|old| old.token.as_str()),
                &visible,
            )?;
            desktop_config::seed_tool_search(&mut files, previous);
            desktop_config::preserve_carried(&mut files, previous)?;
            receipt.files = files;
            receipt.visible_models = Some(visible.iter().map(|m| m.id.clone()).collect());
            // Keep hidden models addressable by existing Desktop conversations.
            receipt.model_map = catalog
                .iter()
                .map(|m| {
                    (
                        crate::claude_desktop_config::shared_model_wire(m),
                        m.id.clone(),
                    )
                })
                .collect();
        }
        _ => projections::build(
            app,
            &catalog,
            &base,
            &token,
            selected,
            &mut receipt,
            previous,
        )?,
    }
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnected_desktop_freshness_is_token_free_and_rechecks_restored_files(
    ) -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let path = dir.path().join("models.json");
        let original = r#"{"models":[],"apiKey":"synthetic-original"}"#;
        fs::write(&path, original).map_err(|_| FAILED)?;
        let file = FileEdit::prepare(path.clone(), |value| {
            value["models"] = json!([{"id":"synthetic-model","apiKey":"synthetic-local"}]);
            Ok(())
        })?;
        manager.install(Receipt {
            app: "workbuddy".into(),
            token: "synthetic-local".into(),
            model: "shared".into(),
            model_map: BTreeMap::new(),
            visible_models: None,
            files: vec![file],
            suspended: false,
            applied_at_ms: Some(2000),
        })?;
        manager.disconnect("workbuddy")?;
        assert_eq!(read(&path)?.as_deref(), Some(original));
        let freshness = read(&manager.desktop_freshness_path("workbuddy")?)?.ok_or(FAILED)?;
        assert!(!freshness.contains("synthetic-original"));
        assert!(!freshness.contains("synthetic-local"));
        let status = manager.status_with_desktop("workbuddy", |_, applied| {
            assert!(applied.is_some());
            Some(desktop::State::RestartRequired)
        })?;
        assert!(!status.enabled && !status.configured && !status.recovery_pending);
        assert!(status.restart_required);
        assert_eq!(
            serde_json::to_value(status).map_err(|_| FAILED)?["desktopState"],
            "restart_required"
        );
        manager.restart_desktop_with("workbuddy", |applied, valid| {
            assert!(applied.is_some());
            assert!(valid());
            fs::write(&path, r#"{"models":[{"id":"external"}]}"#).map_err(|_| FAILED)?;
            assert!(!valid());
            Ok(())
        })?;
        let status = manager.status_with_desktop("workbuddy", |_, _| {
            panic!("changed restored config must not query apps")
        })?;
        assert!(status.desktop_state.is_none());
        assert!(!status.restart_required);
        assert_eq!(
            manager.restart_desktop_with("workbuddy", |_, _| panic!("must refuse changed config")),
            Err(CONFLICT.into())
        );
        Ok(())
    }

    #[test]
    fn workbuddy_runtime_selection_must_match_the_managed_projection_path() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let managed = dir.path().join(".workbuddy");
        let other = dir.path().join(".workbuddy-ai");
        let file = FileEdit::prepare(managed.join("models.json"), |value| {
            value["model"] = json!("shared");
            Ok(())
        })?;
        manager.install(Receipt {
            app: "workbuddy".into(),
            token: "synthetic-local".into(),
            model: "shared".into(),
            model_map: BTreeMap::new(),
            visible_models: None,
            files: vec![file],
            suspended: false,
            applied_at_ms: Some(2000),
        })?;
        crate::workbuddy_config::with_test_dir(&managed, || {
            assert!(manager.desktop_selection_matches("workbuddy"))
        });
        crate::workbuddy_config::with_test_dir(&other, || {
            assert!(!manager.desktop_selection_matches("workbuddy"));
            assert!(manager.status("workbuddy").unwrap().desktop_state.is_none());
            // Native actions are disabled in tests; config selection must not block a manual restart.
            assert_ne!(manager.restart_desktop("workbuddy"), Err(CONFLICT.into()));
        });
        manager.disconnect("workbuddy")?;
        crate::workbuddy_config::with_test_dir(&managed, || {
            assert!(manager.desktop_selection_matches("workbuddy"))
        });
        crate::workbuddy_config::with_test_dir(&other, || {
            assert!(!manager.desktop_selection_matches("workbuddy"))
        });
        Ok(())
    }

    #[test]
    fn disconnecting_an_already_suspended_desktop_preserves_the_real_restoration_time(
    ) -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let file = FileEdit::prepare(dir.path().join("models.json"), |value| {
            value["model"] = json!("shared");
            Ok(())
        })?;
        manager.install(Receipt {
            app: "workbuddy".into(),
            token: "synthetic-local".into(),
            model: "shared".into(),
            model_map: BTreeMap::new(),
            visible_models: None,
            files: vec![file],
            suspended: false,
            applied_at_ms: Some(2000),
        })?;
        manager.suspend("workbuddy")?;
        let path = manager.desktop_freshness_path("workbuddy")?;
        let mut freshness = manager.desktop_freshness("workbuddy")?.ok_or(FAILED)?;
        freshness.applied_at_ms = 1234;
        atomic_write_private(&path, &serde_json::to_vec(&freshness).map_err(|_| FAILED)?)
            .map_err(|_| FAILED)?;
        let before = read(&path)?;
        manager.disconnect("workbuddy")?;
        assert_eq!(read(&path)?, before);
        manager.disconnect("workbuddy")?;
        assert_eq!(read(&path)?, before);
        Ok(())
    }

    #[test]
    fn desktop_restart_rechecks_receipt_identity_and_owned_configuration() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let path = dir.path().join("models.json");
        let file = FileEdit::prepare(path.clone(), |value| {
            value["model"] = json!("shared");
            Ok(())
        })?;
        manager.install(Receipt {
            app: "workbuddy".into(),
            token: "synthetic-local".into(),
            model: "shared".into(),
            model_map: BTreeMap::new(),
            visible_models: None,
            files: vec![file],
            suspended: false,
            applied_at_ms: Some(2000),
        })?;
        manager.restart_desktop_with("workbuddy", |_, valid| {
            assert!(valid());
            let mut receipt = manager.load("workbuddy")?.ok_or(FAILED)?;
            receipt.token = "synthetic-replacement".into();
            atomic_write_private(
                &manager.path("workbuddy")?,
                &serde_json::to_vec(&receipt).map_err(|_| FAILED)?,
            )
            .map_err(|_| FAILED)?;
            assert!(!valid());
            Ok(())
        })?;
        manager.restart_desktop_with("workbuddy", |_, valid| {
            assert!(valid());
            fs::write(&path, r#"{"model":"external"}"#).map_err(|_| FAILED)?;
            assert!(!valid());
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn native_formats_restore_owned_fields_and_preserve_external_edits() -> Result<(), String> {
        for (format, original, external) in [
            (
                Format::Toml,
                "# keep\ntheme = 'light'\n",
                "theme = 'dark'\n",
            ),
            (Format::Yaml, "# keep\ntheme: light\n", "theme: dark\n"),
            (Format::Env, "# keep\nTHEME=light\n", "THEME=dark\n"),
            (Format::Json5, "{theme: 'light',}", "{theme: 'dark',}"),
        ] {
            let dir = tempfile::tempdir().map_err(|_| FAILED)?;
            let path = dir.path().join("native");
            fs::write(&path, original).map_err(|_| FAILED)?;
            let edit = FileEdit::prepare_format(path.clone(), format, |value| {
                value["LOCAL"] = json!("synthetic");
                Ok(())
            })?;
            edit.write()?;
            assert!(edit.intact()?);
            let mut value = format.parse(Some(external))?;
            value["LOCAL"] = json!("synthetic");
            fs::write(&path, format.encode(Some(external), &value)?).map_err(|_| FAILED)?;
            edit.restore()?;
            assert_eq!(
                format.parse(read(&path)?.as_deref())?,
                format.parse(Some(external))?
            );
            let next = FileEdit::prepare_format(path.clone(), format, |value| {
                value["LOCAL"] = json!("synthetic");
                Ok(())
            })?;
            next.write()?;
            let mut changed = format.parse(read(&path)?.as_deref())?;
            changed["LOCAL"] = json!("external");
            fs::write(&path, format.encode(read(&path)?.as_deref(), &changed)?)
                .map_err(|_| FAILED)?;
            assert_eq!(next.restore(), Err(CONFLICT.into()));
        }
        Ok(())
    }
    #[test]
    fn mixed_format_receipts_reopen_and_restore_without_legacy_imports() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let root = dir.path().join("receipts");
        let manager = Manager { root: root.clone() };
        for (app, format, source) in [
            ("grokbuild", Format::Toml, "theme = 'light'\n"),
            ("hermes", Format::Yaml, "theme: light\n"),
            ("gemini", Format::Env, "THEME=light\n"),
            ("openclaw", Format::Json5, "{// keep\ntheme:'light'}"),
        ] {
            let path = dir.path().join(app);
            fs::write(&path, source).map_err(|_| FAILED)?;
            let file = FileEdit::prepare_format(path.clone(), format, |value| {
                value["LOCAL"] = json!("synthetic");
                Ok(())
            })?;
            manager.install(Receipt {
                app: app.into(),
                token: concat!("synthetic", "-local").into(),
                model: "shared".into(),
                model_map: Default::default(),
                visible_models: None,
                files: vec![file],
                suspended: false,
                applied_at_ms: None,
            })?;
            let reopened = Manager { root: root.clone() };
            assert!(reopened.status(app)?.configured);
            reopened.suspend(app)?;
            assert!(reopened.load(app)?.is_some_and(|receipt| receipt.suspended));
            assert_eq!(fs::read_to_string(&path).map_err(|_| FAILED)?, source);
            reopened.disconnect(app)?;
            assert!(!reopened.owns(app));
        }
        let mut legacy =
            serde_json::to_value(FileEdit::prepare(dir.path().join("legacy"), |value| {
                value["LOCAL"] = json!(true);
                Ok(())
            })?)
            .map_err(|_| FAILED)?;
        legacy.as_object_mut().ok_or(FAILED)?.remove("format");
        let legacy: FileEdit = serde_json::from_value(legacy).map_err(|_| FAILED)?;
        legacy.write()?;
        legacy.restore()?;
        Ok(())
    }
    #[test]
    fn array_documents_restore_without_changing_the_native_shape() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("models.json");
        fs::write(&path, r#"[{"id":"native"}]"#).map_err(|_| FAILED)?;
        let edit = FileEdit::prepare_document(path.clone(), true, |value| {
            value
                .as_array_mut()
                .ok_or(FAILED)?
                .push(json!({"id":"shared"}));
            Ok(())
        })?;
        edit.write()?;
        assert!(parse(read(&path)?.as_deref())?.is_array());
        edit.restore()?;
        assert_eq!(read(&path)?.as_deref(), Some(r#"[{"id":"native"}]"#));
        Ok(())
    }
    #[test]
    fn explicit_null_is_not_confused_with_an_absent_container() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("config.json");
        fs::write(&path, r#"{"provider":null}"#).map_err(|_| FAILED)?;
        let edit = FileEdit::prepare(path.clone(), |value| {
            value["provider"] = json!({"model":"shared"});
            Ok(())
        })?;
        edit.write()?;
        edit.restore()?;
        assert_eq!(parse(read(&path)?.as_deref())?, json!({"provider":null}));
        Ok(())
    }
    #[test]
    fn replacing_a_scalar_container_restores_its_original_value() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("client.json");
        fs::write(&path, r#"{"provider":"original"}"#).map_err(|_| FAILED)?;
        let edit = FileEdit::prepare(path.clone(), |value| {
            value["provider"] = json!({"varyai":{"model":"shared"}});
            Ok(())
        })?;
        edit.write()?;
        edit.restore()?;
        assert_eq!(
            parse(read(&path)?.as_deref())?,
            json!({"provider":"original"})
        );
        Ok(())
    }
    #[test]
    fn partially_restored_receipts_can_finish_recovery() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let a = dir.path().join("a.json");
        let b = dir.path().join("b.json");
        let receipt = Receipt {
            app: "claude".into(),
            token: "synthetic".into(),
            model: "shared".into(),
            model_map: BTreeMap::new(),
            visible_models: None,
            suspended: false,
            applied_at_ms: None,
            files: vec![
                FileEdit::prepare(a.clone(), |v| {
                    v["model"] = json!("shared");
                    Ok(())
                })?,
                FileEdit::prepare(b.clone(), |v| {
                    v["model"] = json!("shared");
                    Ok(())
                })?,
            ],
        };
        manager.install(receipt.clone())?;
        manager.suspend("claude")?;
        assert!(manager.load("claude")?.is_some_and(|r| r.suspended));
        assert!(!a.exists());
        assert!(!b.exists());
        assert!(!manager.status("claude")?.recovery_pending);
        manager.disconnect("claude")?;
        manager.install(receipt.clone())?;
        receipt.files[1].restore()?;
        manager.disconnect("claude")?;
        assert!(!a.exists());
        assert!(!b.exists());
        assert!(manager.load("claude")?.is_none());
        Ok(())
    }
    #[test]
    fn newly_created_nested_fields_do_not_own_unrelated_siblings() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("client.json");
        let edit = FileEdit::prepare(path.clone(), |v| {
            v["env"] = json!({"LOCAL":"synthetic"});
            Ok(())
        })?;
        edit.write()?;
        let mut v = parse(read(&path)?.as_deref())?;
        v["env"]["USER_SETTING"] = json!(true);
        fs::write(&path, v.to_string()).map_err(|_| FAILED)?;
        edit.restore()?;
        assert_eq!(
            parse(read(&path)?.as_deref())?,
            json!({"env":{"USER_SETTING":true}})
        );
        Ok(())
    }

    #[test]
    fn disconnect_restores_owned_fields_and_keeps_unrelated_edits() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("client.json");
        fs::write(
            &path,
            r#"{"env":{"TOKEN":"synthetic-original"},"theme":"light"}"#,
        )
        .map_err(|_| FAILED)?;
        let file = FileEdit::prepare(path.clone(), |v| {
            v["env"]["TOKEN"] = json!("synthetic-local");
            v["model"] = json!("shared-model");
            Ok(())
        })?;
        file.write()?;
        let mut live = parse(read(&path)?.as_deref())?;
        live["theme"] = json!("dark");
        fs::write(&path, live.to_string()).map_err(|_| FAILED)?;
        file.restore()?;
        assert_eq!(
            parse(read(&path)?.as_deref())?,
            json!({"env":{"TOKEN":"synthetic-original"},"theme":"dark"})
        );
        Ok(())
    }
    #[test]
    fn disconnect_preserves_each_native_agents_last_model_without_retaining_connection_intent(
    ) -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let root = dir.path().join("receipts");
        let manager = Manager { root: root.clone() };
        for &app in APPS.iter().filter(|&&app| app != "codex") {
            let path = dir.path().join(format!("{app}-native.json"));
            let file = FileEdit::prepare(path.clone(), |value| {
                value["syntheticRoute"] = json!("http://127.0.0.1:1");
                Ok(())
            })?;
            let chosen = format!("vary-auto/second-{app}");
            manager.install(Receipt {
                app: app.into(),
                token: "synthetic-token".into(),
                model: chosen.clone(),
                model_map: BTreeMap::new(),
                visible_models: None,
                files: vec![file],
                suspended: false,
                applied_at_ms: None,
            })?;
            manager.disconnect(app)?;
            let reopened = Manager { root: root.clone() };
            let status = reopened.status_with_desktop(app, |_, _| None)?;
            assert_eq!(
                status.model.as_deref(),
                Some(chosen.as_str()),
                "{app} remembered choice"
            );
            assert!(
                !status.enabled && !status.configured && !status.recovery_pending,
                "{app} stays disconnected"
            );
            assert!(!reopened.owns(app));
            assert!(!path.exists());
        }
        Ok(())
    }

    #[test]
    fn changed_owned_fields_are_never_overwritten() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("client.json");
        let file = FileEdit::prepare(path.clone(), |v| {
            v["model"] = json!("shared");
            Ok(())
        })?;
        file.write()?;
        fs::write(&path, r#"{"model":"user-choice"}"#).map_err(|_| FAILED)?;
        assert_eq!(file.restore(), Err(CONFLICT.into()));
        assert_eq!(parse(read(&path)?.as_deref())?["model"], "user-choice");
        Ok(())
    }
    #[test]
    fn explicit_reapply_release_checks_all_files_before_preserving_external_changes(
    ) -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let a = dir.path().join("a.json");
        let b = dir.path().join("b.json");
        let mut files = Vec::new();
        for path in [&a, &b] {
            files.push(FileEdit::prepare(path.clone(), |value| {
                value["model"] = json!("shared");
                Ok(())
            })?);
        }
        manager.install(Receipt {
            app: "claude".into(),
            token: "fixture-reapply-token".into(),
            model: "shared".into(),
            model_map: BTreeMap::new(),
            visible_models: None,
            files,
            suspended: false,
            applied_at_ms: None,
        })?;
        fs::write(&a, r#"{"model":"external","theme":"keep"}"#).map_err(|_| FAILED)?;
        fs::write(&b, "malformed").map_err(|_| FAILED)?;
        assert!(manager.release_for_reapply("claude").is_err());
        assert_eq!(
            read(&a)?.as_deref(),
            Some(r#"{"model":"external","theme":"keep"}"#)
        );
        assert!(manager.load("claude")?.is_some());
        fs::write(&b, r#"{"model":"shared","theme":"keep"}"#).map_err(|_| FAILED)?;
        manager.release_for_reapply("claude")?;
        assert_eq!(
            parse(read(&a)?.as_deref())?,
            json!({"model":"external","theme":"keep"})
        );
        assert_eq!(parse(read(&b)?.as_deref())?, json!({"theme":"keep"}));
        assert!(manager.load("claude")?.is_none());
        Ok(())
    }
    #[test]
    fn explicit_reapply_accepts_a_changed_array_as_the_next_baseline() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let path = dir.path().join("models.json");
        let edit = FileEdit::prepare_document(path.clone(), true, |value| {
            *value = json!([{"id":"shared"}]);
            Ok(())
        })?;
        manager.install(Receipt {
            app: "workbuddy".into(),
            token: "fixture-array-token".into(),
            model: "shared".into(),
            model_map: BTreeMap::new(),
            visible_models: None,
            files: vec![edit],
            suspended: false,
            applied_at_ms: None,
        })?;
        let changed = r#"[{"id":"shared"},{"id":"external"}]"#;
        fs::write(&path, changed).map_err(|_| FAILED)?;
        manager.release_for_reapply("workbuddy")?;
        assert_eq!(read(&path)?.as_deref(), Some(changed));
        assert!(manager.load("workbuddy")?.is_none());
        assert!(fs::read_dir(&manager.root)
            .map_err(|_| FAILED)?
            .filter_map(Result::ok)
            .any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("workbuddy-reapply-recovery-")
            }));
        Ok(())
    }
    pub(super) fn fixture_menu() -> Menu {
        use crate::{
            proxy::intent::{MenuModel, Session, Target},
            services::intent_routing::RoutingGroup,
        };
        use std::{collections::HashMap, sync::Arc, time::Instant};
        let group: RoutingGroup = serde_json::from_value(json!({
            "id":"fixture","name":"Fixture","revision":0,"enabled":true,"members":[],
            "defaultMemberId":"a","fallbackMemberIds":[],"intentRecognitionEnabled":false,
            "classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
        }))
        .expect("fixture group");
        let alias = group.alias();
        let target = Target {
            provider_id: "fixture".into(),
            model: "exact".into(),
            upstream: None,
            effort: Default::default(),
            url: "http://127.0.0.1:1/responses".parse().expect("fixture url"),
            headers: Default::default(),
            official: false,
            credentials: None,
            scheduling: Arc::default(),
            fixed_effort: None,
        };
        Menu {
            token: String::new(),
            models: HashMap::from([(
                alias.clone(),
                MenuModel {
                    alias: alias.clone(),
                    label: "Fixture".into(),
                    description: "VaryAI routing group",
                    order: 0,
                },
            )]),
            default_model: Some(alias.clone()),
            omitted_entries: 0,
            context_settings: Default::default(),
            groups: HashMap::from([(
                alias,
                Arc::new(Session {
                    group,
                    targets: vec![target],
                    classifier: None,
                    client: reqwest::Client::new(),
                    created: Instant::now(),
                    bindings: Arc::default(),
                }),
            )]),
        }
    }

    #[test]
    #[serial_test::serial]
    fn unrelated_route_publication_preserves_each_agents_explicit_selection(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        struct Home(Option<std::ffi::OsString>);
        impl Drop for Home {
            fn drop(&mut self) {
                match self.0.take() {
                    Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                    None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
                }
                let _ = crate::settings::reload_settings();
            }
        }
        let _home = Home(std::env::var_os("CC_SWITCH_TEST_HOME"));
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        crate::settings::reload_settings()?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let mut menu = fixture_menu();
        let original = menu.default_model.clone().ok_or(FAILED)?;
        let session = menu.groups.get(&original).ok_or(FAILED)?.clone();
        for (id, name) in [("second", "Second group"), ("third", "Third group")] {
            let mut group = session.group.clone();
            group.id = id.into();
            group.name = name.into();
            let alias = group.alias();
            menu.models.insert(
                alias.clone(),
                crate::proxy::intent::MenuModel {
                    alias: alias.clone(),
                    label: name.into(),
                    description: "VaryAI routing group",
                    order: menu.models.len(),
                },
            );
            menu.groups.insert(
                alias,
                std::sync::Arc::new(crate::proxy::intent::Session {
                    group,
                    targets: session.targets.clone(),
                    classifier: None,
                    client: reqwest::Client::new(),
                    created: std::time::Instant::now(),
                    bindings: std::sync::Arc::default(),
                }),
            );
        }
        let chosen = "vary-auto/second";
        let origin = "http://127.0.0.1:9";
        for app in [
            "claude",
            "pi",
            "gemini",
            "opencode",
            "grokbuild",
            "openclaw",
            "hermes",
            "kimi",
            "qwen",
            "zcode",
        ] {
            let initial = manager.build(app, &menu, origin, &original)?;
            manager.install(initial)?;
            let selected = manager
                .update(app, &menu, origin, Some(chosen))?
                .ok_or(FAILED)?;
            assert_eq!(
                manager.status(app)?.model.as_deref(),
                Some(chosen),
                "{app} explicit model selection"
            );
            let mut revised = menu.clone();
            revised.models.remove("vary-auto/third");
            revised.groups.remove("vary-auto/third");
            for publication in [&revised, &menu] {
                let refreshed = manager.refresh(app, publication, origin)?.ok_or(FAILED)?;
                assert_eq!(refreshed.model, chosen, "{app} refreshed selection");
                assert_eq!(
                    manager.status(app)?.model.as_deref(),
                    Some(chosen),
                    "{app} visible selection"
                );
                for (old, next) in selected.files.iter().zip(&refreshed.files) {
                    for path in selection::paths(app) {
                        let path = path.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>();
                        assert_eq!(
                            at(&old.installed, &path),
                            at(&next.installed, &path),
                            "{app} native selection"
                        );
                    }
                }
            }
            manager.disconnect(app)?;
        }
        Ok(())
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn explicit_connections_replace_changed_routes_for_all_native_agents(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        struct Home(Vec<(&'static str, Option<std::ffi::OsString>)>);
        impl Drop for Home {
            fn drop(&mut self) {
                for (key, value) in self.0.drain(..) {
                    match value {
                        Some(value) => std::env::set_var(key, value),
                        None => std::env::remove_var(key),
                    }
                }
                let _ = crate::settings::reload_settings();
            }
        }
        let keys = [
            "CC_SWITCH_TEST_HOME",
            "HERMES_HOME",
            "LOCALAPPDATA",
            "KIMI_CODE_HOME",
            "QWEN_HOME",
            "PI_CODING_AGENT_DIR",
        ];
        let _home = Home(
            keys.into_iter()
                .map(|key| (key, std::env::var_os(key)))
                .collect(),
        );
        for key in keys {
            std::env::set_var(key, dir.path().join(key));
        }
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        crate::settings::reload_settings()?;
        let provider = crate::provider::Provider::with_id(
            "fixture".into(),
            "Synthetic".into(),
            json!({
                "apiFormat":"openai_responses",
                "auth":{"OPENAI_API_KEY":"synthetic-only"},
                "config":"model_provider='fixture'\n[model_providers.fixture]\nbase_url='https://synthetic.invalid/v1'\nwire_api='responses'",
                "modelCatalog":{"models":[{"model":"first"}]}
            }),
            None,
        );
        let menu = crate::services::intent_routing::menu::prepare(
            std::sync::Arc::new(
                crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(
                    dir.path().join("accounts"),
                ),
            ),
            vec![provider],
            vec![],
            None,
        )
        .await?;
        let selected = menu.default_model.as_deref().ok_or("fixture model")?;
        for &app in APPS.iter().filter(|&&app| app != "codex") {
            let manager = Manager {
                root: dir.path().join(format!("receipts-{app}")),
            };
            #[cfg(not(any(target_os = "macos", windows)))]
            if app == "claude-desktop" {
                assert!(matches!(
                    manager.build(app, &menu, "http://127.0.0.1:1", selected),
                    Err(error) if error == FAILED
                ));
                assert!(!manager.owns(app));
                continue;
            }
            manager.install(
                manager
                    .build(app, &menu, "http://127.0.0.1:1", selected)
                    .map_err(|error| format!("{app} initial build: {error}"))?,
            )?;
            let old = manager.load(app)?.ok_or("receipt")?;
            let reapplied = manager
                .refresh_for_reapply(app, &menu, "http://127.0.0.1:1", selected)?
                .ok_or("missing stable receipt")?;
            assert!(reapplied.token == old.token, "{app} cached credential");
            let mut changed = false;
            for file in &old.files {
                let before = read(&file.path)?.ok_or("installed file")?;
                let edited = before.replace("http://127.0.0.1:1", "http://127.0.0.1:2");
                if edited != before {
                    fs::write(&file.path, edited)?;
                    changed = true;
                }
            }
            assert!(changed, "{app} fixture must change a route");
            assert!(
                manager
                    .refresh_for_reapply(app, &menu, "http://127.0.0.1:3", selected)?
                    .is_none(),
                "{app} changed endpoint requires a fresh connection"
            );
            if app == "claude-desktop" {
                // Desktop's external gateway takeover still requires explicit
                // recovery; a passive refresh must defer to it.
                assert!(
                    matches!(
                        manager.refresh(app, &menu, "http://127.0.0.1:3"),
                        Err(error) if error == CONFLICT
                    ),
                    "{app} passive refresh defers to explicit recovery"
                );
            } else {
                // Passive refresh silently merges external changes back instead of
                // surfacing a conflict.
                manager
                    .refresh(app, &menu, "http://127.0.0.1:3")
                    .map_err(|error| format!("{app} passive refresh: {error}"))?;
                assert!(
                    manager.status_with_desktop(app, |_, _| None)?.configured,
                    "{app} passive refresh restores connection"
                );
            }
            manager
                .update(app, &menu, "http://127.0.0.1:3", Some(selected))
                .map_err(|error| format!("{app} explicit connect: {error}"))?
                .ok_or("connected receipt")?;
            assert!(
                manager.status_with_desktop(app, |_, _| None)?.configured,
                "{app} explicit connection"
            );
            manager.disconnect(app)?;
            assert!(manager.load(app)?.is_none(), "{app} restored connection");
            // A stale catalog without a receipt is replaced when ownership is recoverable.
            manager.install(manager.build(app, &menu, "http://127.0.0.1:3", selected)?)?;
            fs::remove_file(manager.path(app)?)?;
            if app == "bosagent" {
                assert_eq!(
                    manager
                        .build(app, &menu, "http://127.0.0.1:4", selected)
                        .err(),
                    Some(CONFLICT.into()),
                    "do not reclaim a native credential without a receipt"
                );
                continue;
            }
            manager.install(
                manager
                    .build(app, &menu, "http://127.0.0.1:4", selected)
                    .map_err(|error| format!("{app} stale catalog: {error}"))?,
            )?;
            assert!(
                manager.status_with_desktop(app, |_, _| None)?.configured,
                "{app} orphan replacement"
            );
            manager.disconnect(app)?;
        }
        Ok(())
    }

    #[test]
    #[serial_test::serial]
    fn workbuddy_editions_connect_and_restore_independently(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        struct Home(Option<std::ffi::OsString>);
        impl Drop for Home {
            fn drop(&mut self) {
                match self.0.take() {
                    Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                    None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
                }
                let _ = crate::settings::reload_settings();
            }
        }
        let _home = Home(std::env::var_os("CC_SWITCH_TEST_HOME"));
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        crate::settings::reload_settings()?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let menu = fixture_menu();
        let model = menu.default_model.as_deref().ok_or("fixture model")?;
        let paths = [
            dir.path().join(".workbuddy/models.json"),
            dir.path().join(".workbuddy-ai/models.json"),
        ];
        let original = r#"{"models":[],"custom":"synthetic-user-setting"}"#;
        for path in &paths {
            fs::create_dir_all(path.parent().ok_or("parent")?)?;
            fs::write(path, original)?;
        }
        for (index, app) in ["workbuddy", "workbuddy-ai"].into_iter().enumerate() {
            let receipt = manager.build(app, &menu, "http://127.0.0.1:1", model)?;
            assert_eq!(receipt.files[0].path, paths[index]);
            manager.install(receipt)?;
            let value: Value = serde_json::from_slice(&fs::read(&paths[index])?)?;
            assert_eq!(
                value["models"][0]["url"],
                format!("http://127.0.0.1:1/connections/{app}/v1/chat/completions")
            );
        }
        let domestic = manager.load("workbuddy")?.ok_or("domestic receipt")?;
        let international = manager
            .load("workbuddy-ai")?
            .ok_or("international receipt")?;
        assert!(domestic.token != international.token);
        let international_bytes = fs::read(&paths[1])?;
        manager.disconnect("workbuddy")?;
        assert_eq!(fs::read_to_string(&paths[0])?, original);
        assert_eq!(fs::read(&paths[1])?, international_bytes);
        assert!(manager.status("workbuddy-ai")?.enabled);
        manager.disconnect("workbuddy-ai")?;
        assert_eq!(fs::read_to_string(&paths[1])?, original);
        // Enabling a connection replaces colliding native IDs and retains their
        // original configuration in the receipt for disconnect restoration.
        for (index, app) in ["workbuddy", "workbuddy-ai"].into_iter().enumerate() {
            for array in [true, false] {
                fs::write(&paths[index], "[]")?;
                let stale = manager.build(app, &menu, "http://127.0.0.1:1", model)?;
                let mut rows = stale.files[0]
                    .installed
                    .as_array()
                    .ok_or("model array")?
                    .clone();
                if !array {
                    rows[0]["vendor"] = json!("Synthetic original");
                    rows[0]["apiKey"] = json!("synthetic-original");
                    rows[0]["url"] = json!("https://synthetic.invalid/v1/chat/completions");
                }
                rows.push(json!({"id":"synthetic-unrelated","url":"https://synthetic.invalid/v1","apiKey":"synthetic-private"}));
                let baseline = if array {
                    json!(rows)
                } else {
                    json!({"models":rows,"availableModels":[rows[0]["id"],"synthetic-unrelated"],"custom":true})
                };
                let original_bytes = serde_json::to_vec(&baseline)?;
                fs::write(&paths[index], &original_bytes)?;
                assert!(manager.load(app)?.is_none());
                let receipt = manager.build(app, &menu, "http://127.0.0.1:2", model)?;
                let token = receipt.token.clone();
                manager.install(receipt)?;
                assert!(manager.status_with_desktop(app, |_, _| None)?.enabled);
                let live: Value = serde_json::from_slice(&fs::read(&paths[index])?)?;
                assert_eq!(live.is_array(), array);
                let models = if array { &live } else { &live["models"] };
                let models = models.as_array().ok_or("installed models")?;
                assert_eq!(models.len(), rows.len());
                let native = rows.last().ok_or("native row")?;
                assert!(models.iter().any(|row| row == native));
                assert!(models
                    .iter()
                    .filter(|row| row["id"] != "synthetic-unrelated")
                    .all(|row| {
                        row["apiKey"] == token
                            && row["url"]
                                == format!(
                                    "http://127.0.0.1:2/connections/{app}/v1/chat/completions"
                                )
                    }));
                if !array {
                    assert_eq!(live["availableModels"], baseline["availableModels"]);
                    assert_eq!(live["custom"], true);
                }
                manager.disconnect(app)?;
                assert!(fs::read(&paths[index])? == original_bytes);
            }
            fs::write(&paths[index], original)?;
        }
        crate::workbuddy_config::with_test_dir(paths[1].parent().ok_or("parent")?, || {
            assert!(
                matches!(manager.build("workbuddy-ai", &menu, "http://127.0.0.1:1", model), Err(error) if error == CONFLICT)
            );
        });
        let mut legacy = manager.build("workbuddy", &menu, "http://127.0.0.1:1", model)?;
        legacy.files[0].path = paths[1].clone();
        manager.install(legacy)?;
        assert!(
            matches!(manager.build("workbuddy-ai", &menu, "http://127.0.0.1:1", model), Err(error) if error == CONFLICT)
        );
        manager.disconnect("workbuddy")?;
        assert_eq!(fs::read_to_string(&paths[1])?, original);
        Ok(())
    }
    #[test]
    fn zcode_reconnect_preserves_version_metadata_and_native_rules() -> Result<(), String> {
        for version in [
            None,
            Some(json!(4)),
            Some(json!("future")),
            Some(Value::Null),
        ] {
            let dir = tempfile::tempdir().map_err(|_| FAILED)?;
            let path = dir.path().join("provider_config.json");
            let manager = Manager {
                root: dir.path().join("receipts"),
            };
            let menu = fixture_menu();
            let model = menu.default_model.as_deref().ok_or(FAILED)?;
            let origin = "http://127.0.0.1:9";
            let mut native = json!({"config":{
                "providerConfigRules":{"providerRules":[{"providerId":"native"}]},
                "modelConfigRules":{"providerModelRules":[{"providerId":"native","modelId":"keep"}]}
            }});
            if let Some(v) = &version {
                native["schemaVersion"] = v.clone();
            }
            fs::write(&path, native.to_string()).map_err(|_| FAILED)?;
            crate::services::agent_clients::with_test_config(&path, || -> Result<(), String> {
                manager.install(manager.build("zcode", &menu, origin, model)?)?;
                manager.suspend("zcode")?;
                assert_eq!(parse(read(&path)?.as_deref())?, native);
                manager
                    .update("zcode", &menu, origin, Some(model))?
                    .ok_or(FAILED)?;
                let live = parse(read(&path)?.as_deref())?;
                assert_eq!(live.get("schemaVersion"), version.as_ref());
                for pointer in [
                    "/config/providerConfigRules/providerRules",
                    "/config/modelConfigRules/providerModelRules",
                ] {
                    let rules = live
                        .pointer(pointer)
                        .and_then(Value::as_array)
                        .ok_or(FAILED)?;
                    assert!(rules.contains(&native.pointer(pointer).ok_or(FAILED)?[0]));
                    assert!(rules
                        .iter()
                        .any(|rule| rule["providerId"] == "varyai-shared-catalog"));
                }
                manager.disconnect("zcode")?;
                assert_eq!(parse(read(&path)?.as_deref())?, native);
                Ok(())
            })?;
        }
        Ok(())
    }

    #[test]
    fn suspended_receipts_reconnect_after_a_restored_field_is_edited() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "default_model = \"native/one\"\n\n[providers.native]\ntype = \"kimi\"\napi_key = \"synthetic-native\"\n\n[models.\"native/one\"]\nprovider = \"native\"\nmodel = \"one\"\nmax_context_size = 128000\n",
        )
        .map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().join("receipts"),
        };
        let menu = fixture_menu();
        let selected = menu.default_model.clone().ok_or(FAILED)?;
        let origin = "http://127.0.0.1:9";
        let receipt = crate::services::agent_clients::with_test_config(&path, || {
            manager.build("kimi", &menu, origin, &selected)
        })?;
        manager.install(receipt)?;
        manager.suspend("kimi")?;
        assert!(manager
            .load("kimi")?
            .is_some_and(|receipt| receipt.suspended));
        // Kimi Code rewrites default_model when the user picks another model
        // while the shared projection is suspended.
        fs::write(
            &path,
            "default_model = \"native/two\"\n\n[providers.native]\ntype = \"kimi\"\napi_key = \"synthetic-native\"\n\n[models.\"native/one\"]\nprovider = \"native\"\nmodel = \"one\"\nmax_context_size = 128000\n",
        )
        .map_err(|_| FAILED)?;
        crate::services::agent_clients::with_test_config(&path, || {
            manager.update("kimi", &menu, origin, Some(&selected))
        })?
        .ok_or(FAILED)?;
        assert!(manager.status("kimi")?.configured);
        let live = Format::Toml.parse(read(&path)?.as_deref())?;
        assert_eq!(live["default_model"], json!("Fixture"));
        assert_eq!(
            live["providers"]["native"]["api_key"],
            json!("synthetic-native")
        );
        assert!(live["providers"].get("Vary AI").is_some());
        Ok(())
    }
    #[test]
    fn original_absence_and_unrelated_siblings_survive_disconnect() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("client.json");
        let file = FileEdit::prepare(path.clone(), |v| {
            v["env"] = json!({"LOCAL":"synthetic"});
            Ok(())
        })?;
        file.write()?;
        let mut value = parse(read(&path)?.as_deref())?;
        value["theme"] = json!("dark");
        fs::write(&path, value.to_string()).map_err(|_| FAILED)?;
        file.restore()?;
        assert_eq!(parse(read(&path)?.as_deref())?, json!({"theme":"dark"}));
        Ok(())
    }
    #[test]
    fn update_rebuilds_when_managed_file_count_changes() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("kimi.toml");
        let extra_path = dir.path().join("extra.json");
        fs::write(&extra_path, "{}").map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().join("connections"),
        };
        let menu = fixture_menu();
        let selected = menu.default_model.clone().ok_or(FAILED)?;
        let origin = "http://127.0.0.1:9";
        let mut receipt = crate::services::agent_clients::with_test_config(&path, || {
            manager.build("kimi", &menu, origin, &selected)
        })?;
        let extra_edit = FileEdit::prepare(extra_path.clone(), |v| {
            v["legacy"] = json!(true);
            Ok(())
        })?;
        receipt.files.push(extra_edit);
        manager.install(receipt)?;
        let updated = crate::services::agent_clients::with_test_config(&path, || {
            manager.update("kimi", &menu, origin, Some(&selected))
        })?
        .ok_or(FAILED)?;
        assert_eq!(updated.files.len(), 1);
        assert_eq!(parse(read(&extra_path)?.as_deref())?, json!({}));
        Ok(())
    }
    #[test]
    fn invalid_config_syntax_returns_invalid_config_error() {
        assert_eq!(
            Format::Json.parse(Some("{invalid-json")).unwrap_err(),
            INVALID_CONFIG
        );
        assert_eq!(
            Format::Toml.parse(Some("[unclosed")).unwrap_err(),
            INVALID_CONFIG
        );
        assert_eq!(
            Format::Yaml.parse(Some(":\n  - : [")).unwrap_err(),
            INVALID_CONFIG
        );
    }
    #[test]
    fn read_tolerates_concurrent_atomic_replacements() -> Result<(), String> {
        assert!(is_transient_windows_file_error(Some(5)));
        assert!(is_transient_windows_file_error(Some(32)));
        assert!(is_transient_windows_file_error(Some(33)));
        assert!(!is_transient_windows_file_error(Some(2)));
        assert!(!is_transient_windows_file_error(None));

        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let path = dir.path().join("gemini.json");
        atomic_write_private(&path, br#"{"generation":0}"#).map_err(|_| FAILED)?;

        let writer_path = path.clone();
        let writer = std::thread::spawn(move || -> Result<(), String> {
            for generation in 1..=60 {
                let payload = format!(r#"{{"generation":{generation}}}"#);
                atomic_write_private(&writer_path, payload.as_bytes()).map_err(|_| FAILED)?;
            }
            Ok(())
        });

        while !writer.is_finished() {
            if let Some(text) = read(&path)? {
                let parsed: Value = serde_json::from_str(&text).map_err(|_| FAILED)?;
                assert!(parsed["generation"].is_u64());
            }
        }
        writer.join().map_err(|_| FAILED)??;
        let final_text = read(&path)?.ok_or(FAILED)?;
        assert_eq!(
            serde_json::from_str::<Value>(&final_text).map_err(|_| FAILED)?,
            json!({"generation": 60})
        );
        Ok(())
    }
}
