//! Optional vendor rewards, isolated from routing and synchronized configuration.
use varyai_backend::services::checkin_history::CheckinHistory;
#[cfg(target_os = "macos")]
mod qoder_native;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{io::AsyncWriteExt, sync::Mutex};

const APPS: [&str; 3] = ["trae", "qoder", "zcode"];
const ERROR: &str = "agentRewards.operationFailed";
const STORAGE: &str = "agentRewards.storageError";
const SCRIPT: &str = include_str!("../../../../resources/agent-rewards.cjs");
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    NotChecked,
    Claimed,
    AlreadyChecked,
    Inactive,
    Ineligible,
    OwnAppRequired,
    SignInRequired,
    CredentialsProtected,
    CredentialsUnavailable,
    ConnectionRequired,
    SwitchRequired,
    Unsupported,
    Failed,
}
impl Outcome {
    fn confirmed(self) -> bool {
        matches!(self, Self::Claimed | Self::AlreadyChecked)
    }
    fn unavailable(self) -> bool {
        matches!(
            self,
            Self::ConnectionRequired
                | Self::SignInRequired
                | Self::CredentialsProtected
                | Self::CredentialsUnavailable
                | Self::Unsupported
                | Self::Failed
        )
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Observation {
    browser_account_id: Option<String>,
    source: Option<AccountSource>,
    #[serde(default)]
    native_available: bool,
    account_id: Option<String>,
    label: Option<String>,
    outcome: Outcome,
    credit: Option<f64>,
    until: Option<i64>,
    window_key: Option<String>,
    reward_day: Option<String>,
}
impl Observation {
    fn outcome(outcome: Outcome) -> Self {
        Self {
            browser_account_id: None,
            source: None,
            native_available: false,
            account_id: None,
            label: None,
            outcome,
            credit: None,
            until: None,
            window_key: None,
            reward_day: None,
        }
    }
    fn validate(mut self) -> Result<Self, String> {
        if self
            .account_id
            .as_ref()
            .is_some_and(|id| id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()))
            || self
                .browser_account_id
                .as_ref()
                .is_some_and(|id| id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()))
            || self
                .window_key
                .as_ref()
                .is_some_and(|key| key.len() > 128 || key.chars().any(char::is_control))
            || self
                .credit
                .is_some_and(|n| !n.is_finite() || n <= 0.0 || n > 1e15)
            || (self.outcome.confirmed() && self.account_id.is_none())
        {
            return Err(ERROR.into());
        }
        self.label = self.label.map(|label| {
            label
                .chars()
                .filter(|c| !c.is_control())
                .take(256)
                .collect()
        });
        Ok(self)
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct Record {
    outcome: Outcome,
    credit: Option<f64>,
    checked_at: i64,
    until: i64,
    window: Option<String>,
}
#[derive(Default, Deserialize, Serialize)]
struct Store {
    enabled: BTreeMap<String, bool>,
    records: BTreeMap<String, Record>,
    #[serde(default)]
    qoder_dates: BTreeMap<String, BTreeSet<String>>,
    #[serde(default)]
    trae_dates: BTreeMap<String, BTreeSet<String>>,
    #[serde(default)]
    confirmed_checkins: CheckinHistory,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    browser_account_id: Option<String>,
    source: Option<AccountSource>,
    native_available: bool,
    app: String,
    account_id: Option<String>,
    label: Option<String>,
    auto_enabled: bool,
    auto_configured: bool,
    outcome: Outcome,
    saved_outcome: Option<Outcome>,
    credit: Option<f64>,
    checked_at: Option<i64>,
    next_check_at: Option<i64>,
    reward_day: Option<String>,
    confirmed_dates: Vec<String>,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum AccountSource {
    Native,
    Browser,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginStart {
    login_id: String,
    url: String,
}
#[derive(Serialize, Deserialize)]
pub struct LoginStatus {
    complete: bool,
}
pub struct Manager {
    path: PathBuf,
    db: Arc<varyai_backend::database::Database>,
    lock: Mutex<()>,
    accounts_and_settings: Mutex<BTreeMap<String, Observation>>,
    #[cfg(target_os = "macos")]
    native_cache: Arc<std::sync::Mutex<qoder_native::Cache>>,
}
fn valid_app(app: &str) -> Result<(), String> {
    APPS.contains(&app)
        .then_some(())
        .ok_or_else(|| ERROR.into())
}
fn key(app: &str, account: &str) -> String {
    format!("{app}|{account}")
}
fn cached(record: &Record, native: &Observation, now: i64) -> bool {
    // A read-only offer is not evidence that the client's verification was completed.
    if record.outcome == Outcome::OwnAppRequired {
        return now < record.until
            && native.outcome == Outcome::NotChecked
            && record.window.is_some()
            && record.window == native.window_key;
    }
    record.outcome.confirmed()
        && now < record.until
        && (record.window == native.window_key || native.outcome == Outcome::Inactive)
        && matches!(
            native.outcome,
            Outcome::NotChecked | Outcome::AlreadyChecked | Outcome::Inactive
        )
}
// A reward date names the official 10:00 UTC+8 window, not the time we observed it.
fn qoder_reward_day(now: i64) -> String {
    chrono::DateTime::from_timestamp_millis(now - 2 * 3_600_000)
        .map(|date| date.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}
const DAY_MS: i64 = 86_400_000;
const UTC8_OFFSET: i64 = 8 * 3_600_000;

fn trae_day_start(time: i64) -> Option<i64> {
    time.checked_add(UTC8_OFFSET)?
        .div_euclid(DAY_MS)
        .checked_mul(DAY_MS)
}

fn trae_confirmed_day(outcome: Outcome, checked: i64, until: Option<i64>) -> Option<String> {
    let start = trae_day_start(checked)?;
    let reset = start.checked_add(DAY_MS - UTC8_OFFSET)?;
    (outcome.confirmed() && until == Some(reset)).then_some(())?;
    Some(
        chrono::DateTime::from_timestamp_millis(start)?
            .date_naive()
            .to_string(),
    )
}

fn remember_reward_dates(app: &str, store: &mut Store, native: &Observation, now: i64) -> bool {
    if app != "trae" {
        return remember_qoder_date(app, store, native, now);
    }
    let Some(account) = &native.account_id else {
        return false;
    };
    let id = key(app, account);
    let mut changed = false;
    if let Some((day, checked_at)) = store.records.get(&id).and_then(|record| {
        trae_confirmed_day(record.outcome, record.checked_at, Some(record.until))
            .map(|day| (day, record.checked_at))
    }) {
        changed |= store.confirmed_checkins.remember(&id, &day, checked_at);
    }
    if let Some(day) = trae_confirmed_day(native.outcome, now, native.until) {
        changed |= store.confirmed_checkins.remember(&id, &day, now);
    }
    changed
}

fn remember_qoder_date(app: &str, store: &mut Store, native: &Observation, now: i64) -> bool {
    if app != "qoder" {
        return false;
    }
    let (Some(account), Some(day)) = (&native.account_id, &native.reward_day) else {
        return false;
    };
    if day != &qoder_reward_day(now) {
        return false;
    }
    store
        .confirmed_checkins
        .remember(&key(app, account), day, now)
}

#[cfg(target_os = "windows")]
fn apply_windows_no_window(command: &mut tokio::process::Command, flags: u32) {
    command.creation_flags(flags);
}

#[cfg(not(target_os = "windows"))]
fn apply_windows_no_window(_command: &mut tokio::process::Command, _flags: u32) {}

fn build_helper_command(
    runtime: &std::path::Path,
    apply_windows_flags: impl FnOnce(&mut tokio::process::Command, u32),
) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(runtime);
    apply_windows_flags(&mut command, CREATE_NO_WINDOW);
    command
        .args(["-e", SCRIPT])
        .env_clear()
        .env("VARYAI_AGENT_REWARD_HELPER", "1");
    // An explicit native credential secret remains in the child process only.
    if let Some(secret) = std::env::var_os("ZCODE_CREDENTIAL_SECRET") {
        command.env("ZCODE_CREDENTIAL_SECRET", secret);
    }
    #[cfg(target_os = "windows")]
    for name in ["SYSTEMROOT", "USERPROFILE", "LOCALAPPDATA"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    command
}

fn helper_command(runtime: &std::path::Path) -> tokio::process::Command {
    build_helper_command(runtime, apply_windows_no_window)
}

impl Manager {
    pub fn new(path: PathBuf, db: Arc<varyai_backend::database::Database>) -> Self {
        Self {
            path,
            db,
            lock: Mutex::new(()),
            accounts_and_settings: Mutex::default(),
            #[cfg(target_os = "macos")]
            native_cache: Arc::new(std::sync::Mutex::new(qoder_native::Cache::default())),
        }
    }
    async fn read(&self) -> Result<Store, String> {
        match tokio::fs::read(&self.path).await {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| STORAGE.into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Store::default()),
            Err(_) => Err(STORAGE.into()),
        }
    }
    async fn save(&self, store: &Store) -> Result<(), String> {
        let bytes = serde_json::to_vec(store).map_err(|_| STORAGE.to_owned())?;
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || {
            varyai_backend::config::atomic_write_private(&path, &bytes)
                .map_err(|_| STORAGE.to_owned())
        })
        .await
        .map_err(|_| STORAGE.to_owned())?
    }
    async fn save_observation(&self, store: &mut Store) -> Result<(), String> {
        let _guard = self.accounts_and_settings.lock().await;
        store.enabled = self.read().await?.enabled;
        self.save(store).await
    }
    async fn remember_account(&self, app: &str, native: &Observation) {
        let mut accounts = self.accounts_and_settings.lock().await;
        if native.account_id.is_some() {
            accounts.insert(app.into(), native.clone());
        } else {
            accounts.remove(app);
        }
    }
    async fn helper(&self, app: &str, mut input: Value) -> Result<Value, String> {
        valid_app(app)?;
        if app == "trae" {
            if !self
                .db
                .get_bool_flag(varyai_backend::services::trae_bridge::CONSENT_KEY)
                .unwrap_or(false)
            {
                return Ok(json!({"outcome":"connection_required"}));
            }
            return tokio::task::spawn_blocking(move || {
                varyai_backend::services::trae_bridge::rewards(input)
            })
            .await
            .map_err(|_| ERROR.to_owned())?
            .or_else(|_| Ok(json!({"outcome":"connection_required"})));
        }
        let directory = self.path.parent().ok_or(ERROR)?.join("agent-rewards");
        #[cfg(target_os = "macos")]
        if app == "qoder"
            && matches!(
                input["mode"].as_str(),
                Some("identity" | "status" | "claim")
            )
        {
            let cache = self.native_cache.clone();
            let home = varyai_backend::config::get_home_dir();
            let interactive = input["nativeInteractive"] == true;
            if let Some(native) = tokio::task::spawn_blocking(move || {
                let mut cache = cache.lock().ok()?;
                qoder_native::input(&home, &mut cache, interactive)
            })
            .await
            .map_err(|_| ERROR.to_owned())?
            {
                input["native"] = native;
            }
        }
        input["app"] = json!(app);
        input["directory"] = json!(directory);
        #[cfg(target_os = "windows")]
        if app == "zcode" && matches!(input["mode"].as_str(), Some("status" | "claim")) {
            let version =
                tokio::task::spawn_blocking(varyai_backend::commands::windows_zcode_version)
                    .await
                    .ok()
                    .flatten();
            input["installedVersion"] = json!(version);
        }
        let runtime = tokio::task::spawn_blocking(varyai_backend::commands::reward_node_runtime)
            .await
            .map_err(|_| ERROR.to_owned())?;
        let Some(runtime) = runtime else {
            return Ok(json!({"outcome":"unsupported"}));
        };
        let mut child = helper_command(&runtime)
            .spawn()
            .map_err(|_| ERROR.to_owned())?;
        let bytes = serde_json::to_vec(&input).map_err(|_| ERROR.to_owned())?;
        let mut stdin = child.stdin.take().ok_or(ERROR)?;
        stdin
            .write_all(&bytes)
            .await
            .map_err(|_| ERROR.to_owned())?;
        drop(stdin);
        let output = tokio::time::timeout(Duration::from_secs(45), child.wait_with_output())
            .await
            .map_err(|_| ERROR.to_owned())?
            .map_err(|_| ERROR.to_owned())?;
        if !output.status.success() || output.stdout.len() > 1024 * 1024 {
            return Err(ERROR.into());
        }
        let value: Value = serde_json::from_slice(&output.stdout).map_err(|_| ERROR.to_owned())?;
        #[cfg(target_os = "macos")]
        if app == "qoder"
            && input["native"]["password"].is_string()
            && value["source"] == "native"
            && value["outcome"] == "credentials_protected"
        {
            // A rejected cached key may have rotated; the next explicit read can reauthorize.
            if let Ok(mut cache) = self.native_cache.lock() {
                cache.clear();
            }
        }
        if value["outcome"] == "storage_error" {
            return Err(STORAGE.into());
        }
        Ok(value)
    }
    async fn observe(&self, app: &str, claim: Option<&str>) -> Result<Observation, String> {
        let value = self.helper(app, json!({"mode":if claim.is_some() {"claim"} else {"status"}, "expectedAccountId":claim})).await?;
        serde_json::from_value::<Observation>(value)
            .map_err(|_| ERROR.to_owned())?
            .validate()
    }
    fn snapshot(app: &str, store: &Store, native: &Observation) -> Status {
        let now = chrono::Utc::now().timestamp_millis();
        let id = native.account_id.as_ref().map(|id| key(app, id));
        let record = id.as_ref().and_then(|id| store.records.get(id));
        let confirmed = record.filter(|record| {
            // An absent ZCode offer is distinct from a previously confirmed claim.
            !(app == "zcode" && native.outcome == Outcome::Inactive) && cached(record, native, now)
        });
        let saved = native
            .outcome
            .unavailable()
            .then(|| {
                if native.account_id.is_some() {
                    record
                } else {
                    store
                        .records
                        .iter()
                        .filter(|(id, r)| {
                            id.starts_with(&format!("{app}|"))
                                && r.outcome.confirmed()
                                && now < r.until
                        })
                        .max_by_key(|(_, r)| r.checked_at)
                        .map(|(_, r)| r)
                }
            })
            .flatten()
            .filter(|r| {
                r.outcome.confirmed()
                    && now < r.until
                    && native
                        .window_key
                        .as_ref()
                        .is_none_or(|window| r.window.as_ref() == Some(window))
            });
        let reward = confirmed.or(saved);
        let reward_day = (app == "qoder").then(|| qoder_reward_day(now));
        let confirmed_dates = id
            .as_ref()
            .map(|id| match app {
                "trae" => {
                    let today = trae_day_start(now)
                        .and_then(chrono::DateTime::from_timestamp_millis)
                        .map(|day| day.date_naive().to_string())
                        .unwrap_or_default();
                    store.confirmed_checkins.recent_dates(
                        id,
                        &today,
                        store
                            .trae_dates
                            .get(id)
                            .into_iter()
                            .flatten()
                            .map(String::as_str),
                    )
                }
                "qoder" => store.confirmed_checkins.recent_dates(
                    id,
                    reward_day.as_deref().unwrap_or_default(),
                    store
                        .qoder_dates
                        .get(id)
                        .into_iter()
                        .flatten()
                        .map(String::as_str),
                ),
                _ => Vec::new(),
            })
            .unwrap_or_default();
        Status {
            browser_account_id: native.browser_account_id.clone(),
            source: native.source,
            native_available: native.native_available,
            app: app.into(),
            account_id: native.account_id.clone(),
            label: native.label.clone(),
            auto_enabled: id
                .as_ref()
                .and_then(|id| store.enabled.get(id))
                .copied()
                .unwrap_or(false),
            auto_configured: store
                .enabled
                .iter()
                .any(|(id, enabled)| *enabled && id.starts_with(&format!("{app}|"))),
            outcome: confirmed.map_or(native.outcome, |r| r.outcome),
            saved_outcome: saved.map(|r| r.outcome),
            credit: native.credit.or_else(|| reward.and_then(|r| r.credit)),
            checked_at: record.or(saved).map(|r| r.checked_at),
            next_check_at: native.until.or_else(|| record.or(saved).map(|r| r.until)),
            reward_day,
            confirmed_dates,
        }
    }
    async fn remember_confirmed(
        &self,
        app: &str,
        store: &mut Store,
        native: &Observation,
    ) -> Result<(), String> {
        let now = chrono::Utc::now().timestamp_millis();
        let mut changed = remember_reward_dates(app, store, native, now);
        let id = native
            .account_id
            .as_ref()
            .filter(|_| native.outcome.confirmed())
            .map(|id| key(app, id));
        if let (Some(id), Some(until)) = (id, native.until.filter(|until| *until > now)) {
            if !store
                .records
                .get(&id)
                .is_some_and(|r| cached(r, native, now))
            {
                store.records.insert(
                    id,
                    Record {
                        outcome: native.outcome,
                        credit: native.credit,
                        checked_at: now,
                        until,
                        window: native.window_key.clone(),
                    },
                );
                changed = true;
            }
        }
        if changed {
            self.save_observation(store).await?;
        }
        Ok(())
    }
    pub async fn status(&self, app: &str) -> Result<Status, String> {
        valid_app(app)?;
        let _guard = self.lock.lock().await;
        let native = match self.observe(app, None).await {
            Ok(native) => native,
            Err(error) if error == STORAGE => return Err(error),
            Err(_) => Observation::outcome(Outcome::Failed),
        };
        let mut store = self.read().await?;
        self.remember_confirmed(app, &mut store, &native).await?;
        self.remember_account(app, &native).await;
        Ok(Self::snapshot(app, &store, &native))
    }
    pub async fn connect_qoder_native(&self) -> Result<Status, String> {
        let _guard = self.lock.lock().await;
        let mut store = self.read().await?;
        let value = self
            .helper("qoder", json!({"mode":"status","nativeInteractive":true}))
            .await?;
        let native = serde_json::from_value::<Observation>(value)
            .map_err(|_| ERROR.to_owned())?
            .validate()?;
        self.remember_confirmed("qoder", &mut store, &native)
            .await?;
        self.remember_account("qoder", &native).await;
        Ok(Self::snapshot("qoder", &store, &native))
    }
    pub async fn set_auto(&self, app: &str, id: &str, enabled: bool) -> Result<Status, String> {
        valid_app(app)?;
        let accounts = self.accounts_and_settings.lock().await;
        let native = accounts
            .get(app)
            .filter(|native| native.account_id.as_deref() == Some(id))
            .ok_or("agentRewards.accountChanged")?;
        let mut store = self.read().await?;
        store.enabled.insert(key(app, id), enabled);
        self.save(&store).await?;
        Ok(Self::snapshot(app, &store, native))
    }
    async fn claim_locked(
        &self,
        app: &str,
        id: &str,
        store: &mut Store,
        native: Observation,
    ) -> Result<Status, String> {
        if native.account_id.as_deref() != Some(id) {
            return Err("agentRewards.accountChanged".into());
        }
        let now = chrono::Utc::now().timestamp_millis();
        if store
            .records
            .get(&key(app, id))
            .is_some_and(|r| cached(r, &native, now))
        {
            self.remember_confirmed(app, store, &native).await?;
            return Ok(Self::snapshot(app, store, &native));
        }
        let result = if native.outcome == Outcome::NotChecked {
            self.observe(app, Some(id)).await?
        } else {
            native
        };
        if result.account_id.as_deref() == Some(id)
            && !(result.outcome.unavailable()
                && store
                    .records
                    .get(&key(app, id))
                    .is_some_and(|r| r.outcome.confirmed() && now < r.until))
        {
            remember_reward_dates(app, store, &result, chrono::Utc::now().timestamp_millis());
            store.records.insert(
                key(app, id),
                Record {
                    outcome: result.outcome,
                    credit: result.credit,
                    checked_at: now,
                    until: result
                        .until
                        .filter(|until| *until > now)
                        .unwrap_or(now + 30 * 60 * 1000),
                    window: result.window_key.clone(),
                },
            );
            self.save_observation(store).await?;
        }
        Ok(Self::snapshot(app, store, &result))
    }
    pub async fn claim(&self, app: &str, id: &str) -> Result<Status, String> {
        valid_app(app)?;
        let _guard = self.lock.lock().await;
        let mut store = self.read().await?;
        let native = self.observe(app, None).await?;
        self.remember_account(app, &native).await;
        self.claim_locked(app, id, &mut store, native).await
    }
    pub async fn start_login(&self, app: &str) -> Result<LoginStart, String> {
        if app != "qoder" {
            return Err(ERROR.into());
        }
        let _guard = self.lock.lock().await;
        let result = self.helper(app, json!({"mode":"login_start"})).await?;
        let login: LoginStart = serde_json::from_value(result).map_err(|_| ERROR.to_owned())?;
        let url = url::Url::parse(&login.url).map_err(|_| ERROR.to_owned())?;
        if url.scheme() != "https"
            || url.host_str() != Some("qoder.cn")
            || url.path() != "/device/selectAccounts"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.fragment().is_some()
        {
            return Err(ERROR.into());
        }
        Ok(login)
    }
    pub async fn poll_login(&self, app: &str, login_id: &str) -> Result<LoginStatus, String> {
        if app != "qoder" {
            return Err(ERROR.into());
        }
        let _guard = self.lock.lock().await;
        serde_json::from_value(
            self.helper(app, json!({"mode":"login_poll","loginId":login_id}))
                .await?,
        )
        .map_err(|_| ERROR.into())
    }
    pub async fn cancel_login(&self, app: &str, login_id: &str) -> Result<(), String> {
        if app != "qoder" {
            return Err(ERROR.into());
        }
        let _guard = self.lock.lock().await;
        let value = self
            .helper(app, json!({"mode":"login_cancel","loginId":login_id}))
            .await?;
        if value["complete"] != true {
            return Err(ERROR.into());
        }
        Ok(())
    }
    pub async fn forget(&self, app: &str, id: &str) -> Result<(), String> {
        if app != "qoder" {
            return Err(ERROR.into());
        }
        let _guard = self.lock.lock().await;
        let value = self
            .helper(app, json!({"mode":"forget","expectedAccountId":id}))
            .await?;
        if value["complete"] != true {
            return Err(ERROR.into());
        }
        let mut accounts = self.accounts_and_settings.lock().await;
        if accounts
            .get(app)
            .is_some_and(|native| native.account_id.as_deref() == Some(id))
        {
            accounts.remove(app);
        }
        let mut store = self.read().await?;
        store.enabled.remove(&key(app, id));
        self.save(&store).await
    }
    async fn run_auto(&self) -> Result<(), String> {
        let _guard = self.lock.lock().await;
        let mut store = self.read().await?;
        let now = chrono::Utc::now().timestamp_millis();
        for app in APPS {
            if !store.enabled.iter().any(|(id, on)| {
                *on && id.starts_with(&format!("{app}|"))
                    && store.records.get(id).is_none_or(|r| now >= r.until)
            }) {
                continue;
            }
            let Ok(native) = self.observe(app, None).await else {
                continue;
            };
            store.enabled = self.read().await?.enabled;
            let Some(id) = native
                .account_id
                .clone()
                .filter(|id| store.enabled.get(&key(app, id)) == Some(&true))
            else {
                continue;
            };
            let _ = self.claim_locked(app, &id, &mut store, native).await;
        }
        Ok(())
    }
    pub fn start_worker(self: Arc<Self>) {
        tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(60));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                let _ = self.run_auto().await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn auto_preferences_use_the_displayed_account_without_waiting_for_observations() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::new(
            dir.path().join("rewards.json"),
            Arc::new(varyai_backend::database::Database::memory().unwrap()),
        );
        let _observation = manager.lock.lock().await;
        let account = "a".repeat(64);
        let mut native = Observation::outcome(Outcome::NotChecked);
        native.account_id = Some(account.clone());
        for app in APPS {
            manager.remember_account(app, &native).await;
            assert!(manager.set_auto(app, &"b".repeat(64), true).await.is_err());
            for enabled in [true, false] {
                let status = tokio::time::timeout(
                    Duration::from_secs(1),
                    manager.set_auto(app, &account, enabled),
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(status.auto_enabled, enabled);
                assert_eq!(
                    manager.read().await.unwrap().enabled[&key(app, &account)],
                    enabled
                );
            }
            manager
                .remember_account(app, &Observation::outcome(Outcome::SignInRequired))
                .await;
            assert!(manager.set_auto(app, &account, true).await.is_err());
        }
    }

    #[tokio::test]
    async fn an_in_flight_reward_write_keeps_the_latest_check_in_preference() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let manager = Manager::new(
            dir.path().join("rewards.json"),
            Arc::new(varyai_backend::database::Database::memory().expect("database")),
        );
        let id = key("qoder", "synthetic-account");
        let mut observation = manager.read().await.expect("initial state");
        let mut preference = manager.read().await.expect("preference state");
        preference.enabled.insert(id.clone(), true);
        manager.save(&preference).await.expect("save preference");
        observation
            .qoder_dates
            .entry(id.clone())
            .or_default()
            .insert("2026-11-17".into());
        manager
            .save_observation(&mut observation)
            .await
            .expect("save observation");
        let saved = manager.read().await.expect("saved state");
        assert_eq!(saved.enabled.get(&id), Some(&true));
        assert!(saved.qoder_dates[&id].contains("2026-11-17"));
    }

    #[tokio::test]
    async fn qoder_dates_persist_per_account_without_inventing_legacy_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rewards.json");
        let db = Arc::new(varyai_backend::database::Database::memory().unwrap());
        let manager = Manager::new(path.clone(), db.clone());
        let mut store: Store = serde_json::from_value(json!({"enabled":{}, "records":{}})).unwrap();
        let mut native = Observation::outcome(Outcome::AlreadyChecked);
        native.account_id = Some("a".repeat(64));
        native.until = Some(chrono::Utc::now().timestamp_millis() + 60_000);
        native.window_key = Some("daily".into());
        manager
            .remember_confirmed("qoder", &mut store, &native)
            .await
            .unwrap();
        assert!(Manager::snapshot("qoder", &store, &native)
            .confirmed_dates
            .is_empty());
        // The daily check-in is confirmed even though a separate offer is available.
        native.outcome = Outcome::NotChecked;
        native.reward_day = Some(qoder_reward_day(chrono::Utc::now().timestamp_millis()));
        manager
            .remember_confirmed("qoder", &mut store, &native)
            .await
            .unwrap();
        manager
            .remember_confirmed("qoder", &mut store, &native)
            .await
            .unwrap();
        let store = Manager::new(path, db).read().await.unwrap();
        assert_eq!(
            Manager::snapshot("qoder", &store, &native).confirmed_dates,
            vec![native.reward_day.clone().unwrap()]
        );
        native.account_id = Some("b".repeat(64));
        assert!(Manager::snapshot("qoder", &store, &native)
            .confirmed_dates
            .is_empty());
        native.account_id = None;
        assert!(Manager::snapshot("qoder", &store, &native)
            .confirmed_dates
            .is_empty());
    }

    #[test]
    fn daily_rewards_merge_date_only_history_without_creating_timestamps_for_it() {
        let now = chrono::Utc::now().timestamp_millis();
        for (app, day) in [
            ("qoder", qoder_reward_day(now)),
            (
                "trae",
                chrono::DateTime::from_timestamp_millis(trae_day_start(now).unwrap())
                    .unwrap()
                    .date_naive()
                    .to_string(),
            ),
        ] {
            let mut native = Observation::outcome(Outcome::NotChecked);
            native.account_id = Some("a".repeat(64));
            let id = key(app, native.account_id.as_deref().unwrap());
            let mut store = Store::default();
            let legacy = if app == "qoder" {
                &mut store.qoder_dates
            } else {
                &mut store.trae_dates
            };
            legacy.insert(id.clone(), BTreeSet::from([day.clone()]));
            assert_eq!(
                Manager::snapshot(app, &store, &native).confirmed_dates,
                [day]
            );
            assert_eq!(store.confirmed_checkins, CheckinHistory::default());
        }
        let mut native = Observation::outcome(Outcome::Claimed);
        native.account_id = Some("a".repeat(64));
        native.reward_day = Some(qoder_reward_day(now));
        let mut store = Store::default();
        assert!(!remember_reward_dates("zcode", &mut store, &native, now));
        assert_eq!(store.confirmed_checkins, CheckinHistory::default());
    }

    #[tokio::test]
    async fn qoder_claim_paths_remember_confirmed_dates_without_cross_account_writes() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Manager::new(
            dir.path().join("rewards.json"),
            Arc::new(varyai_backend::database::Database::memory().unwrap()),
        );
        let mut native = Observation::outcome(Outcome::AlreadyChecked);
        let account = "a".repeat(64);
        native.account_id = Some(account.clone());
        native.reward_day = Some(qoder_reward_day(chrono::Utc::now().timestamp_millis()));
        native.until = Some(chrono::Utc::now().timestamp_millis() + 60_000);
        native.window_key = Some("daily".into());
        let mut store = Store::default();
        assert!(manager
            .claim_locked("qoder", "other-account", &mut store, native.clone())
            .await
            .is_err());
        assert_eq!(store.confirmed_checkins, CheckinHistory::default());
        let status = manager
            .claim_locked("qoder", &account, &mut store, native.clone())
            .await
            .unwrap();
        assert_eq!(
            status.confirmed_dates,
            vec![native.reward_day.clone().unwrap()]
        );
        store.confirmed_checkins = CheckinHistory::default();
        let status = manager
            .claim_locked("qoder", &account, &mut store, native.clone())
            .await
            .unwrap();
        assert_eq!(status.confirmed_dates, vec![native.reward_day.unwrap()]);
        assert_eq!(
            manager.read().await.unwrap().confirmed_checkins,
            store.confirmed_checkins
        );
    }

    #[test]
    fn trae_calendar_preserves_legacy_confirmation_across_accounts_and_months() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-01T00:00:00+08:00")
            .unwrap()
            .timestamp_millis();
        let mut store: Store = serde_json::from_value(json!({"enabled":{}, "records": {
            "trae|a": {"outcome":"already_checked","credit":null,"checked_at":now-1,"until":now,"window":now.to_string()}
        }})).unwrap();
        let mut native = Observation::outcome(Outcome::Failed);
        native.account_id = Some("a".into());
        native.until = Some(now + DAY_MS);
        assert!(remember_reward_dates("trae", &mut store, &native, now));
        let saved = serde_json::to_value(&store).unwrap();
        assert_eq!(
            saved["confirmed_checkins"]["trae|a"],
            json!({"2026-11-30":now-1})
        );
        native.outcome = Outcome::Claimed;
        assert!(remember_reward_dates("trae", &mut store, &native, now));
        let mut reopened: Store =
            serde_json::from_slice(&serde_json::to_vec(&store).unwrap()).unwrap();
        let saved = serde_json::to_value(&reopened).unwrap();
        assert_eq!(saved["confirmed_checkins"]["trae|a"]["2026-12-01"], now);
        native.account_id = Some("b".into());
        assert!(remember_reward_dates("trae", &mut reopened, &native, now));
        let saved = serde_json::to_value(&reopened).unwrap();
        assert_eq!(
            saved["confirmed_checkins"]["trae|b"],
            json!({"2026-12-01":now})
        );
        native.account_id = Some("a".into());
        assert!(!remember_reward_dates(
            "trae",
            &mut reopened,
            &native,
            now + 6 * DAY_MS
        ));
        native.until = Some(now + 7 * DAY_MS);
        assert!(remember_reward_dates(
            "trae",
            &mut reopened,
            &native,
            now + 6 * DAY_MS
        ));
        assert_eq!(
            reopened
                .confirmed_checkins
                .recent_dates("trae|a", "2026-12-07", []),
            ["2026-12-01", "2026-12-07"]
        );
        assert_eq!(
            serde_json::to_value(&reopened).unwrap()["confirmed_checkins"]["trae|a"]["2026-11-30"],
            now - 1
        );
        native.outcome = Outcome::OwnAppRequired;
        assert!(!remember_reward_dates(
            "trae",
            &mut reopened,
            &native,
            now + 6 * DAY_MS
        ));
    }

    #[test]
    fn qoder_calendar_uses_ten_am_boundary_and_only_confirmed_current_windows() {
        let before = chrono::DateTime::parse_from_rfc3339("2026-11-16T09:59:59+08:00")
            .unwrap()
            .timestamp_millis();
        let now = before + 1000;
        assert_eq!(qoder_reward_day(before), "2026-11-15");
        assert_eq!(qoder_reward_day(now), "2026-11-16");
        let mut store = Store::default();
        let mut native = Observation::outcome(Outcome::Claimed);
        native.account_id = Some("a".repeat(64));
        native.reward_day = Some("2026-11-16".into());
        assert!(remember_qoder_date("qoder", &mut store, &native, now));
        assert!(!remember_qoder_date("qoder", &mut store, &native, now + 1));
        native.outcome = Outcome::Failed;
        assert!(!remember_qoder_date("qoder", &mut store, &native, now));
        native.outcome = Outcome::AlreadyChecked;
        assert!(!remember_qoder_date("trae", &mut store, &native, now));
        native.reward_day = Some("2026-11-17".into());
        assert!(!remember_qoder_date("qoder", &mut store, &native, now));
        native.reward_day = Some("2026-11-15".into());
        assert!(!remember_qoder_date("qoder", &mut store, &native, now));
        for offset in 1..9 {
            let time = now + offset * 86_400_000;
            native.reward_day = Some(qoder_reward_day(time));
            assert!(remember_qoder_date("qoder", &mut store, &native, time));
        }
        let id = key("qoder", &"a".repeat(64));
        assert_eq!(
            store
                .confirmed_checkins
                .recent_dates(&id, "2026-11-24", [])
                .len(),
            7
        );
        let saved = serde_json::to_value(&store).unwrap();
        assert_eq!(saved["confirmed_checkins"][&id]["2026-11-16"], now);
    }

    #[tokio::test]
    async fn official_confirmation_survives_reopening_without_a_native_account() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rewards.json");
        let db = Arc::new(varyai_backend::database::Database::memory().unwrap());
        let manager = Manager::new(path.clone(), db.clone());
        let mut store = Store::default();
        let mut native = Observation::outcome(Outcome::AlreadyChecked);
        native.account_id = Some("a".repeat(64));
        native.until = Some(chrono::Utc::now().timestamp_millis() + 60_000);
        native.window_key = Some("daily".into());
        manager
            .remember_confirmed("trae", &mut store, &native)
            .await
            .unwrap();
        let reopened = Manager::new(path, db);
        let store = reopened.read().await.unwrap();
        let status = Manager::snapshot(
            "trae",
            &store,
            &Observation::outcome(Outcome::ConnectionRequired),
        );
        assert_eq!(status.saved_outcome, Some(Outcome::AlreadyChecked));
    }

    #[test]
    fn unavailable_clients_keep_only_unexpired_confirmed_rewards_for_the_account() {
        let now = chrono::Utc::now().timestamp_millis();
        let mut store = Store::default();
        store.records.insert(
            key("trae", "saved-account"),
            Record {
                outcome: Outcome::Claimed,
                credit: Some(200.0),
                checked_at: now - 1000,
                until: now + 60_000,
                window: Some("daily".into()),
            },
        );
        let mut native = Observation::outcome(Outcome::ConnectionRequired);
        let status = Manager::snapshot("trae", &store, &native);
        assert_eq!(status.outcome, Outcome::ConnectionRequired);
        assert_eq!(status.saved_outcome, Some(Outcome::Claimed));
        assert_eq!(status.credit, Some(200.0));
        assert!(status.account_id.is_none());
        assert!(Manager::snapshot("qoder", &store, &native)
            .saved_outcome
            .is_none());
        native.account_id = Some("another-account".into());
        assert!(Manager::snapshot("trae", &store, &native)
            .saved_outcome
            .is_none());
        native.account_id = Some("saved-account".into());
        assert_eq!(
            Manager::snapshot("trae", &store, &native).saved_outcome,
            Some(Outcome::Claimed)
        );
        native.outcome = Outcome::NotChecked;
        native.window_key = Some("new-window".into());
        assert!(Manager::snapshot("trae", &store, &native)
            .saved_outcome
            .is_none());
        native = Observation::outcome(Outcome::ConnectionRequired);
        store
            .records
            .get_mut(&key("trae", "saved-account"))
            .unwrap()
            .until = now;
        assert!(Manager::snapshot("trae", &store, &native)
            .saved_outcome
            .is_none());
    }

    #[tokio::test]
    async fn saved_auto_mode_survives_reopening_without_a_native_account() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rewards.json");
        let db = Arc::new(varyai_backend::database::Database::memory().unwrap());
        let manager = Manager::new(path.clone(), db.clone());
        let mut store = Store::default();
        store
            .enabled
            .insert(key("qoder", "synthetic-account"), true);
        manager.save(&store).await.unwrap();
        let reopened = Manager::new(path, db);
        let store = reopened.read().await.unwrap();
        for outcome in [Outcome::CredentialsProtected, Outcome::ConnectionRequired] {
            let native = Observation::outcome(outcome);
            let value = serde_json::to_value(Manager::snapshot("qoder", &store, &native)).unwrap();
            assert_eq!(value["autoConfigured"], true);
            assert_eq!(value["autoEnabled"], false);
            let other = serde_json::to_value(Manager::snapshot("trae", &store, &native)).unwrap();
            assert_eq!(other["autoConfigured"], false);
        }
        let mut native = Observation::outcome(Outcome::NotChecked);
        native.account_id = Some("another-account".into());
        assert!(!Manager::snapshot("qoder", &store, &native).auto_enabled);
    }
    #[test]
    fn zcode_inactive_offer_is_distinct_from_a_cached_claim() {
        let now = chrono::Utc::now().timestamp_millis();
        let mut store = Store::default();
        store.records.insert(
            key("zcode", "synthetic-account"),
            Record {
                outcome: Outcome::Claimed,
                credit: None,
                checked_at: now - 1000,
                until: now + 60_000,
                window: Some("synthetic-offer".into()),
            },
        );
        let mut native = Observation::outcome(Outcome::Inactive);
        native.account_id = Some("synthetic-account".into());
        let status = Manager::snapshot("zcode", &store, &native);
        assert_eq!(status.outcome, Outcome::Inactive);
        assert_eq!(status.saved_outcome, None);
        assert_eq!(store.records.len(), 1);
        native.outcome = Outcome::NotChecked;
        native.window_key = Some("synthetic-offer".into());
        assert_eq!(
            Manager::snapshot("zcode", &store, &native).outcome,
            Outcome::Claimed
        );
        native.outcome = Outcome::SignInRequired;
        assert_eq!(
            Manager::snapshot("zcode", &store, &native).saved_outcome,
            Some(Outcome::Claimed)
        );
    }

    #[test]
    fn confirmed_rewards_expire_at_the_activity_boundary_and_never_mask_a_new_offer() {
        let record = Record {
            outcome: Outcome::Claimed,
            credit: Some(100.0),
            checked_at: 1,
            until: 20,
            window: Some("one".into()),
        };
        let mut native = Observation::outcome(Outcome::NotChecked);
        native.window_key = Some("one".into());
        assert!(cached(&record, &native, 19));
        assert!(!cached(&record, &native, 20));
        native.window_key = Some("two".into());
        assert!(!cached(&record, &native, 19));
        native.outcome = Outcome::SignInRequired;
        assert!(!cached(&record, &native, 19));
    }
    #[tokio::test]
    async fn corrupt_records_are_preserved_and_invalid_agents_cannot_start_helpers() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("records.json");
        std::fs::write(&file, b"synthetic-corrupt").unwrap();
        let manager = Manager::new(
            file.clone(),
            Arc::new(varyai_backend::database::Database::memory().unwrap()),
        );
        assert!(manager.read().await.is_err());
        assert!(manager.status("unrecognized").await.is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"synthetic-corrupt");
    }

    #[test]
    fn helper_command_hides_windows_console_and_isolates_environment() {
        let mut captured = None;
        let command = build_helper_command(std::path::Path::new("node"), |_, flags| {
            captured = Some(flags);
        });
        assert_eq!(captured, Some(CREATE_NO_WINDOW));

        let std_cmd = command.as_std();
        assert_eq!(std_cmd.get_program(), std::ffi::OsStr::new("node"));
        let args: Vec<_> = std_cmd.get_args().collect();
        assert_eq!(
            args,
            vec![std::ffi::OsStr::new("-e"), std::ffi::OsStr::new(SCRIPT)]
        );
        let envs: Vec<_> = std_cmd.get_envs().collect();
        assert!(envs.contains(&(
            std::ffi::OsStr::new("VARYAI_AGENT_REWARD_HELPER"),
            Some(std::ffi::OsStr::new("1"))
        )));
        assert!(!envs
            .iter()
            .any(|(key, _)| *key == std::ffi::OsStr::new("PATH")));

        let concrete = helper_command(std::path::Path::new("node"));
        let concrete_std = concrete.as_std();
        assert_eq!(concrete_std.get_program(), std::ffi::OsStr::new("node"));
        let concrete_envs: Vec<_> = concrete_std.get_envs().collect();
        assert!(concrete_envs.contains(&(
            std::ffi::OsStr::new("VARYAI_AGENT_REWARD_HELPER"),
            Some(std::ffi::OsStr::new("1"))
        )));
    }
}
