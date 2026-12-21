//! Daily rewards through the connected official client's SDK and native accounts.
use super::checkin_history::CheckinHistory;
use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::Mutex;
use tokio_tungstenite::{tungstenite::Message, MaybeTlsStream, WebSocketStream};

const SCRIPT: &str = include_str!("../../../../resources/doubao-checkin.js");
const STORAGE_ERROR: &str = "doubaowork.checkin.storageError";
const ACCOUNT_ERROR: &str = "doubaowork.checkin.accountUnavailable";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    NotChecked,
    Claimed,
    AlreadyChecked,
    Inactive,
    SwitchRequired,
    SignInRequired,
    ConnectionRequired,
    Unsupported,
    Failed,
}

impl Outcome {
    fn confirmed(self) -> bool {
        matches!(self, Self::Claimed | Self::AlreadyChecked)
    }
}

#[derive(Deserialize)]
struct NativeAccount {
    id: String,
    label: String,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeSnapshot {
    #[serde(default)]
    accounts: Vec<NativeAccount>,
    current_account_id: Option<String>,
    outcome: Option<Outcome>,
    credit: Option<f64>,
    streak: Option<u32>,
    total_days: Option<u32>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    day: String,
    checked_at: i64,
    outcome: Outcome,
    credit: Option<f64>,
    streak: Option<u32>,
    total_days: Option<u32>,
}
#[derive(Default, Deserialize, Serialize)]
struct Store {
    enabled: BTreeMap<String, bool>,
    records: BTreeMap<String, Record>,
    #[serde(default)]
    confirmed_checkins: CheckinHistory,
}

impl Store {
    fn dates(&self, id: &str, today: &str) -> Vec<String> {
        self.confirmed_checkins.recent_dates(
            id,
            today,
            self.records
                .get(id)
                .filter(|r| r.outcome.confirmed())
                .map(|r| r.day.as_str()),
        )
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountStatus {
    id: String,
    label: String,
    current: bool,
    auto_enabled: bool,
    outcome: Outcome,
    checked_at: Option<i64>,
    credit: Option<f64>,
    streak: Option<u32>,
    total_days: Option<u32>,
    confirmed_dates: Vec<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    connected: bool,
    auto_configured: bool,
    day: String,
    outcome: Outcome,
    accounts: Vec<AccountStatus>,
}

pub struct Manager {
    path: PathBuf,
    db: Arc<varyai_backend::database::Database>,
    lock: Mutex<()>,
    #[cfg(any(test, feature = "test-support"))]
    test_endpoint: Option<String>,
}

fn key(id: &str) -> String {
    format!("{:x}", Sha256::digest(format!("doubaowork|{id}")))
}
fn day(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp.saturating_add(8 * 3600), 0)
        .map(|time| time.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

impl Manager {
    pub fn new(path: PathBuf, db: Arc<varyai_backend::database::Database>) -> Self {
        Self {
            path,
            db,
            lock: Mutex::new(()),
            #[cfg(any(test, feature = "test-support"))]
            test_endpoint: None,
        }
    }

    async fn read_store(&self) -> Result<Store, String> {
        match tokio::fs::read(&self.path).await {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| STORAGE_ERROR.into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Store::default()),
            Err(_) => Err(STORAGE_ERROR.into()),
        }
    }
    async fn write_store(&self, store: &Store) -> Result<(), String> {
        let path = self.path.clone();
        let bytes = serde_json::to_vec(store).map_err(|_| STORAGE_ERROR.to_owned())?;
        tokio::task::spawn_blocking(move || {
            varyai_backend::config::atomic_write_private(&path, &bytes)
                .map_err(|_| STORAGE_ERROR.to_owned())
        })
        .await
        .map_err(|_| STORAGE_ERROR.to_owned())?
    }

    async fn bridge(&self, input: Value) -> Result<Value, ()> {
        if !self
            .db
            .get_bool_flag(super::doubao_work::CONSENT_KEY)
            .unwrap_or(false)
        {
            return Err(());
        }
        #[cfg(any(test, feature = "test-support"))]
        let endpoint = self.test_endpoint.clone().ok_or(())?;
        #[cfg(not(any(test, feature = "test-support")))]
        let endpoint = super::doubao_work::discover().await.ok_or(())?;
        tokio::time::timeout(Duration::from_secs(25), evaluate(&endpoint, input))
            .await
            .map_err(|_| ())?
    }

    async fn native(&self) -> Result<NativeSnapshot, ()> {
        let value = self.bridge(json!({"mode":"accounts"})).await?;
        let native: NativeSnapshot = serde_json::from_value(value).map_err(|_| ())?;
        if native.accounts.len() > 64 || native.accounts.iter().any(|account| account.id.is_empty())
        {
            return Err(());
        }
        Ok(native)
    }

    async fn native_with_status(&self) -> Result<NativeSnapshot, ()> {
        let mut native = self.native().await?;
        if let Some(current) = native.current_account_id.as_ref() {
            if let Ok(value) = self
                .bridge(json!({"mode":"status","expectedAccountId":current}))
                .await
            {
                if let Ok(status) = serde_json::from_value::<NativeSnapshot>(value) {
                    if matches!(
                        status.outcome,
                        Some(Outcome::NotChecked | Outcome::AlreadyChecked | Outcome::Inactive)
                    ) {
                        native.outcome = status.outcome;
                        native.credit = status.credit;
                        native.streak = status.streak;
                        native.total_days = status.total_days;
                    }
                }
            }
        }
        Ok(native)
    }

    fn snapshot(store: &Store, native: Option<&NativeSnapshot>) -> Snapshot {
        let today = day(chrono::Utc::now().timestamp());
        let accounts = native
            .map(|native| {
                native
                    .accounts
                    .iter()
                    .map(|account| {
                        let id = key(&account.id);
                        let record = store.records.get(&id).filter(|r| r.day == today);
                        let current = native.current_account_id.as_deref() == Some(&account.id);
                        let observed = current.then_some(native);
                        let confirmed = record.filter(|r| r.outcome.confirmed()).map(|r| r.outcome);
                        AccountStatus {
                            auto_enabled: store.enabled.get(&id).copied().unwrap_or(false),
                            outcome: confirmed
                                .or_else(|| observed.and_then(|s| s.outcome))
                                .or_else(|| record.map(|r| r.outcome))
                                .unwrap_or(Outcome::NotChecked),
                            checked_at: record.map(|r| r.checked_at),
                            credit: observed
                                .and_then(|s| s.credit)
                                .or_else(|| record.and_then(|r| r.credit)),
                            streak: observed
                                .and_then(|s| s.streak)
                                .or_else(|| record.and_then(|r| r.streak)),
                            total_days: observed
                                .and_then(|s| s.total_days)
                                .or_else(|| record.and_then(|r| r.total_days)),
                            confirmed_dates: store.dates(&id, &today),
                            id,
                            label: account.label.chars().take(256).collect(),
                            current,
                        }
                    })
                    .collect()
            })
            .unwrap_or_else(|| {
                store
                    .records
                    .iter()
                    .filter(|(_, r)| r.day == today && r.outcome.confirmed())
                    .map(|(id, r)| AccountStatus {
                        id: id.clone(),
                        label: format!("Doubao Work · {}", id.chars().take(6).collect::<String>()),
                        current: false,
                        auto_enabled: store.enabled.get(id).copied().unwrap_or(false),
                        outcome: r.outcome,
                        checked_at: Some(r.checked_at),
                        credit: r.credit,
                        streak: r.streak,
                        total_days: r.total_days,
                        confirmed_dates: store.dates(id, &today),
                    })
                    .collect()
            });
        Snapshot {
            connected: native.is_some(),
            auto_configured: store.enabled.values().any(|enabled| *enabled),
            day: today,
            outcome: native
                .map(|n| {
                    n.outcome.unwrap_or(if n.current_account_id.is_some() {
                        Outcome::NotChecked
                    } else {
                        Outcome::SignInRequired
                    })
                })
                .unwrap_or(Outcome::ConnectionRequired),
            accounts,
        }
    }

    pub async fn status(&self) -> Result<Snapshot, String> {
        let _guard = self.lock.lock().await;
        let mut store = self.read_store().await?;
        let native = self.native_with_status().await.ok();
        if let Some(native) = native
            .as_ref()
            .filter(|n| n.outcome == Some(Outcome::AlreadyChecked))
        {
            if let Some(id) = native.current_account_id.as_ref() {
                let id = key(id);
                if Self::due(&store, &id, true) {
                    self.save_result(
                        &mut store,
                        &id,
                        NativeSnapshot {
                            outcome: native.outcome,
                            credit: native.credit,
                            streak: native.streak,
                            total_days: native.total_days,
                            ..NativeSnapshot::default()
                        },
                    )
                    .await?;
                }
            }
        }
        Ok(Self::snapshot(&store, native.as_ref()))
    }

    pub async fn set_auto(&self, id: &str, enabled: bool) -> Result<Snapshot, String> {
        let _guard = self.lock.lock().await;
        let mut store = self.read_store().await?;
        let native = self.native().await.map_err(|_| ACCOUNT_ERROR.to_owned())?;
        if !native.accounts.iter().any(|account| key(&account.id) == id) {
            return Err(ACCOUNT_ERROR.into());
        }
        store.enabled.insert(id.into(), enabled);
        self.write_store(&store).await?;
        Ok(Self::snapshot(&store, Some(&native)))
    }

    fn due(store: &Store, id: &str, manual: bool) -> bool {
        let now = chrono::Utc::now().timestamp();
        store.records.get(id).is_none_or(|record| {
            record.day != day(now)
                || (!record.outcome.confirmed()
                    && now >= record.checked_at
                    && (manual || now - record.checked_at >= 30 * 60))
        })
    }

    async fn select_account(
        &self,
        native: &NativeSnapshot,
        account: &NativeAccount,
    ) -> Result<(), Outcome> {
        let current = native
            .current_account_id
            .as_ref()
            .ok_or(Outcome::SignInRequired)?;
        if current == &account.id {
            return Ok(());
        }
        let result = self
            .bridge(
                json!({"mode":"switch","expectedAccountId":current,"targetAccountId":account.id}),
            )
            .await;
        if let Ok(value) = result {
            match value.get("outcome").and_then(Value::as_str) {
                Some("switched") => {}
                Some("sign_in_required") => return Err(Outcome::SignInRequired),
                Some("switch_required") => return Err(Outcome::SwitchRequired),
                Some("unsupported") => return Err(Outcome::Unsupported),
                _ => return Err(Outcome::Failed),
            }
        }
        // The official switch may reload its page and destroy the evaluation context.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(after) = self.native().await {
                if after.current_account_id.as_ref() == Some(&account.id) {
                    return Ok(());
                }
                if after
                    .current_account_id
                    .as_ref()
                    .is_some_and(|id| id != current)
                {
                    return Err(Outcome::SwitchRequired);
                }
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(Outcome::Failed);
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    async fn save_result(
        &self,
        store: &mut Store,
        id: &str,
        result: NativeSnapshot,
    ) -> Result<(), String> {
        let now = chrono::Utc::now().timestamp();
        let record = Record {
            day: day(now),
            checked_at: now,
            outcome: result.outcome.unwrap_or(Outcome::Failed),
            credit: result.credit,
            streak: result.streak,
            total_days: result.total_days,
        };
        for confirmed in store.records.get(id).into_iter().chain([&record]) {
            if confirmed.outcome.confirmed() {
                store.confirmed_checkins.remember(
                    id,
                    &confirmed.day,
                    confirmed.checked_at.saturating_mul(1000),
                );
            }
        }
        store.records.insert(id.into(), record);
        self.write_store(store).await
    }

    async fn claim(&self, store: &mut Store, account: &NativeAccount) -> Result<Outcome, String> {
        let result = self
            .bridge(json!({"mode":"checkin","expectedAccountId":account.id}))
            .await
            .ok()
            .and_then(|v| serde_json::from_value::<NativeSnapshot>(v).ok())
            .unwrap_or_default();
        let outcome = result.outcome.unwrap_or(Outcome::Failed);
        self.save_result(store, &key(&account.id), result).await?;
        Ok(outcome)
    }

    async fn process_account(
        &self,
        store: &mut Store,
        native: &NativeSnapshot,
        account: &NativeAccount,
    ) -> Result<Outcome, String> {
        if let Err(outcome) = self.select_account(native, account).await {
            self.save_result(
                store,
                &key(&account.id),
                NativeSnapshot {
                    outcome: Some(outcome),
                    ..NativeSnapshot::default()
                },
            )
            .await?;
            return Ok(outcome);
        }
        self.claim(store, account).await
    }

    pub async fn check_in(&self, id: &str) -> Result<Snapshot, String> {
        let _guard = self.lock.lock().await;
        let mut store = self.read_store().await?;
        let native = self.native().await.map_err(|_| ACCOUNT_ERROR.to_owned())?;
        let account = native
            .accounts
            .iter()
            .find(|account| key(&account.id) == id)
            .ok_or(ACCOUNT_ERROR)?;
        if Self::due(&store, id, true) {
            self.process_account(&mut store, &native, account).await?;
        }
        Ok(Self::snapshot(&store, self.native().await.ok().as_ref()))
    }

    pub async fn run_auto(&self) -> Result<(), String> {
        let _guard = self.lock.lock().await;
        let mut store = self.read_store().await?;
        if !store.enabled.values().any(|enabled| *enabled) {
            return Ok(());
        }
        let Ok(native) = self.native().await else {
            return Ok(());
        };
        let ids: Vec<_> = native
            .accounts
            .iter()
            .map(|account| key(&account.id))
            .filter(|id| {
                store.enabled.get(id).copied().unwrap_or(false) && Self::due(&store, id, false)
            })
            .collect();
        for id in ids {
            let Ok(native) = self.native().await else {
                break;
            };
            let Some(account) = native.accounts.iter().find(|a| key(&a.id) == id) else {
                continue;
            };
            let outcome = self.process_account(&mut store, &native, account).await?;
            if !matches!(
                outcome,
                Outcome::Claimed | Outcome::AlreadyChecked | Outcome::Inactive
            ) {
                break;
            }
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

const MAX_RPC_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

fn safe_log_text(input: &str, max_chars: usize) -> String {
    input
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .take(max_chars)
        .collect()
}

fn sanitize_target_url(raw: &str) -> String {
    url::Url::parse(raw)
        .map(|url| {
            format!(
                "{}://{}{}",
                url.scheme(),
                url.host_str().unwrap_or(""),
                url.path()
            )
        })
        .unwrap_or_else(|_| "<invalid-url>".into())
}

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
#[allow(clippy::result_unit_err)]
pub async fn rpc(
    socket: &mut Socket,
    next: &mut u64,
    session: Option<&str>,
    method: &str,
    params: Value,
) -> Result<Value, ()> {
    *next += 1;
    let id = *next;
    let mut command = json!({"id":id,"method":method,"params":params});
    if let Some(session) = session {
        command["sessionId"] = session.into();
    }
    if let Err(err) = socket.send(Message::Text(command.to_string().into())).await {
        log::warn!("[DoubaoHistory] CDP send failed method={method} id={id}: {err}");
        return Err(());
    }
    while let Some(frame) = socket.next().await {
        let message = match frame {
            Ok(message) => message,
            Err(err) => {
                log::warn!("[DoubaoHistory] CDP receive failed method={method} id={id}: {err}");
                return Err(());
            }
        };
        let Message::Text(raw) = message else {
            continue;
        };
        if raw.len() > MAX_RPC_RESPONSE_BYTES {
            log::warn!(
                "[DoubaoHistory] CDP response exceeded {} bytes method={method} id={id} size={}",
                MAX_RPC_RESPONSE_BYTES,
                raw.len()
            );
            return Err(());
        }
        let value: Value = match serde_json::from_str(&raw) {
            Ok(value) => value,
            Err(err) => {
                log::warn!(
                    "[DoubaoHistory] CDP invalid JSON method={method} id={id} size={}: {err}",
                    raw.len()
                );
                return Err(());
            }
        };
        if value["id"].as_u64() == Some(id) {
            if let Some(result) = value.get("result") {
                return Ok(result.clone());
            }
            let err_code = value.pointer("/error/code").and_then(Value::as_i64);
            let err_msg = value
                .pointer("/error/message")
                .and_then(Value::as_str)
                .map(|s| safe_log_text(s, 300))
                .unwrap_or_default();
            log::warn!(
                "[DoubaoHistory] CDP error method={method} id={id} code={err_code:?} message={err_msg}"
            );
            return Err(());
        }
    }
    log::warn!("[DoubaoHistory] CDP socket closed before response method={method} id={id}");
    Err(())
}

async fn evaluate(endpoint: &str, input: Value) -> Result<Value, ()> {
    evaluate_script(endpoint, SCRIPT, input).await
}

#[allow(clippy::result_unit_err)]
pub async fn evaluate_script(endpoint: &str, script: &str, input: Value) -> Result<Value, ()> {
    let (mut socket, _) = match tokio_tungstenite::connect_async(endpoint).await {
        Ok(pair) => pair,
        Err(err) => {
            log::warn!("[DoubaoHistory] CDP connect failed: {err}");
            return Err(());
        }
    };
    let mut next = 0;
    let targets = rpc(&mut socket, &mut next, None, "Target.getTargets", json!({})).await?;
    let Some(target_infos) = targets["targetInfos"].as_array() else {
        log::warn!("[DoubaoHistory] CDP Target.getTargets missing targetInfos array");
        return Err(());
    };
    let target = target_infos
        .iter()
        .find(|target| {
            target["type"] == "page"
                && target["url"]
                    .as_str()
                    .and_then(|s| url::Url::parse(s).ok())
                    .is_some_and(|url| {
                        matches!(url.scheme(), "doubaowork" | "chrome")
                            && url.host_str() == Some("doubaowork-chat")
                            && (url.path() == "/chat" || url.path().starts_with("/chat/"))
                    })
        })
        .and_then(|t| t["targetId"].as_str());
    let Some(target) = target else {
        let available: Vec<String> = target_infos
            .iter()
            .take(16)
            .map(|t| {
                let kind = t["type"].as_str().unwrap_or("?");
                let url = t["url"].as_str().map(sanitize_target_url).unwrap_or_default();
                format!("{kind}:{url}")
            })
            .collect();
        log::warn!(
            "[DoubaoHistory] CDP chat target not found; available={available:?}"
        );
        return Err(());
    };
    let attached = rpc(
        &mut socket,
        &mut next,
        None,
        "Target.attachToTarget",
        json!({"targetId":target,"flatten":true}),
    )
    .await?;
    let Some(session) = attached["sessionId"].as_str() else {
        log::warn!("[DoubaoHistory] CDP Target.attachToTarget missing sessionId");
        return Err(());
    };
    let result = rpc(&mut socket,&mut next,Some(session),"Runtime.evaluate",json!({"expression":format!("({script})(/* VARYAI_CHECKIN_INPUT */{input})"),"awaitPromise":true,"returnByValue":true})).await;
    let _ = rpc(
        &mut socket,
        &mut next,
        None,
        "Target.detachFromTarget",
        json!({"sessionId":session}),
    )
    .await;
    let _ = socket.close(None).await;
    let payload = result?;
    if let Some(exception) = payload.get("exceptionDetails") {
        let text = exception["text"]
            .as_str()
            .map(|s| safe_log_text(s, 300))
            .unwrap_or_default();
        let desc = exception
            .pointer("/exception/description")
            .and_then(Value::as_str)
            .map(|s| safe_log_text(s, 300))
            .unwrap_or_default();
        log::warn!("[DoubaoHistory] CDP Runtime.evaluate exception text={text} description={desc}");
    }
    match payload.pointer("/result/value").cloned() {
        Some(value) => Ok(value),
        None => {
            log::warn!(
                "[DoubaoHistory] CDP Runtime.evaluate missing result.value type={:?} subtype={:?}",
                payload.pointer("/result/type").and_then(Value::as_str),
                payload.pointer("/result/subtype").and_then(Value::as_str),
            );
            Err(())
        }
    }
}

#[cfg(test)]
mod tests;
