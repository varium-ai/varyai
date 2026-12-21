//! Paginated desktop history. Credentials remain inside the signed-in client.
use super::*;
use serde::Deserialize;
use serde_json::{json, Value};

const ACCOUNT_ERROR: &str = "sessionHistory.doubaoAccountUnavailable";
const SCRIPT: &str = include_str!("../../../../resources/doubao-history.js");

#[derive(Deserialize, Serialize)]
pub struct DesktopPage {
    messages: Vec<Message>,
    next: Option<String>,
    complete: bool,
    preserved: bool,
}

#[derive(Deserialize)]
struct NativePage {
    outcome: String,
    reason: Option<String>,
    #[serde(default)]
    diagnostics: Option<Value>,
    #[serde(default)]
    messages: Vec<Message>,
    next: Option<String>,
    #[serde(default)]
    complete: bool,
    #[serde(default)]
    preserved: bool,
}

fn format_diagnostics(diagnostics: Option<&Value>) -> String {
    let Some(value) = diagnostics else {
        return "none".into();
    };
    let text = serde_json::to_string(value).unwrap_or_else(|_| "<unserializable>".into());
    text.chars().take(1500).collect()
}

fn cursor_valid(cursor: &str) -> bool {
    !cursor.is_empty()
        && cursor.len() <= 16
        && cursor.bytes().all(|byte| byte.is_ascii_digit())
        && cursor
            .parse::<u64>()
            .is_ok_and(|value| value <= 9_007_199_254_740_991)
}

fn project(value: Value, cursor: Option<&str>) -> Result<DesktopPage> {
    let page: NativePage = serde_json::from_value(value).map_err(|err| {
        log::warn!("[DoubaoHistory] project failed to deserialize native page: {err}");
        ACCOUNT_ERROR
    })?;
    if page.outcome == "unavailable" && page.reason.as_deref() == Some("accountMismatch") {
        log::warn!(
            "[DoubaoHistory] project accountMismatch cursor={cursor:?} diagnostics={}",
            format_diagnostics(page.diagnostics.as_ref())
        );
        return Err("sessionHistory.doubaoAccountMismatch");
    }
    if page.outcome != "ok" {
        log::warn!(
            "[DoubaoHistory] project unavailable outcome={} reason={:?} cursor={cursor:?} diagnostics={}",
            page.outcome,
            page.reason,
            format_diagnostics(page.diagnostics.as_ref())
        );
        return Err(ACCOUNT_ERROR);
    }
    if let Some(next) = page.next.as_deref() {
        if !cursor_valid(next) {
            log::warn!(
                "[DoubaoHistory] project invalid next cursor next={next} cursor={cursor:?} diagnostics={}",
                format_diagnostics(page.diagnostics.as_ref())
            );
            return Err(ACCOUNT_ERROR);
        }
        if cursor.is_some_and(|cursor| next.parse::<u64>().ok() >= cursor.parse::<u64>().ok()) {
            log::warn!(
                "[DoubaoHistory] project non-decreasing next cursor next={next} cursor={cursor:?} diagnostics={}",
                format_diagnostics(page.diagnostics.as_ref())
            );
            return Err(ACCOUNT_ERROR);
        }
    }
    if page.complete && (page.next.is_some() || !page.preserved) {
        log::warn!(
            "[DoubaoHistory] project inconsistent complete flag next={:?} preserved={} cursor={cursor:?}",
            page.next,
            page.preserved
        );
        return Err(ACCOUNT_ERROR);
    }
    if let Some(bad) = page
        .messages
        .iter()
        .find(|message| !matches!(message.role.as_str(), "user" | "assistant"))
    {
        log::warn!(
            "[DoubaoHistory] project invalid message role={} cursor={cursor:?}",
            bad.role
        );
        return Err(ACCOUNT_ERROR);
    }
    let mut remaining_image_bytes = 24 * 1024 * 1024usize;
    let mut messages = page.messages;
    for message in &mut messages {
        let mut valid = Vec::new();
        for url in message.image_urls.drain(..) {
            if native::valid_image(&url) && url.len() <= remaining_image_bytes {
                remaining_image_bytes -= url.len();
                valid.push(url);
            }
        }
        message.images = message.images.max(valid.len());
        message.image_urls = valid;
    }
    log::info!(
        "[DoubaoHistory] project ok cursor={cursor:?} messages={} next={:?} complete={} preserved={} diagnostics={}",
        messages.len(),
        page.next,
        page.complete,
        page.preserved,
        format_diagnostics(page.diagnostics.as_ref())
    );
    Ok(DesktopPage {
        messages,
        next: page.next,
        complete: page.complete,
        preserved: page.preserved,
    })
}

fn prompt_count(page: &DesktopPage, count: usize) -> Option<(usize, bool)> {
    if !page.preserved {
        return None;
    }
    let count = count.checked_add(page.messages.iter().filter(|m| m.role == "user").count())?;
    Some((count, count >= 2 || page.complete))
}

pub async fn is_short(
    reference: Reference,
    db: std::sync::Arc<varyai_backend::database::Database>,
) -> Result<bool> {
    let mut cursor = None;
    let mut count = 0;
    loop {
        let page = read(reference.clone(), cursor, db.clone()).await?;
        let (next_count, done) = prompt_count(&page, count).ok_or(ACCOUNT_ERROR)?;
        count = next_count;
        if done {
            return Ok(count < 2);
        }
        cursor = Some(page.next.ok_or(ACCOUNT_ERROR)?);
    }
}

pub async fn read(
    reference: Reference,
    cursor: Option<String>,
    db: std::sync::Arc<varyai_backend::database::Database>,
) -> Result<DesktopPage> {
    if reference.agent != Agent::DoubaoWork {
        return Err(STALE);
    }
    if cursor
        .as_deref()
        .is_some_and(|cursor| !cursor_valid(cursor))
    {
        log::warn!("[DoubaoHistory] read rejected invalid cursor={cursor:?}");
        return Err(STALE);
    }
    if !db
        .get_bool_flag(varyai_backend::services::doubao_work::CONSENT_KEY)
        .unwrap_or(false)
    {
        log::warn!("[DoubaoHistory] read blocked: local connection consent is disabled");
        return Err(ACCOUNT_ERROR);
    }
    let (grant, id, owner, reference) =
        tauri::async_runtime::spawn_blocking(move || -> Result<_> {
            let grant = Grant::acquire(Agent::DoubaoWork).inspect_err(|&err| {
                log::warn!("[DoubaoHistory] read Grant::acquire failed: {err}");
            })?;
            let home = store(&grant.root).inspect_err(|&err| {
                log::warn!("[DoubaoHistory] read store() failed: {err}");
            })?;
            let file = locate(&home, &grant.root, &reference).inspect_err(|&err| {
                log::warn!("[DoubaoHistory] read locate() failed: {err}");
            })?;
            if file.id.is_empty()
                || file.id.len() > 32
                || !file.id.bytes().all(|byte| byte.is_ascii_digit())
            {
                log::warn!(
                    "[DoubaoHistory] read rejected non-decimal conversation id len={}",
                    file.id.len()
                );
                return Err(STALE);
            }
            let owner =
                sources::readonly::doubao_account_owner(&home, &file).inspect_err(|&err| {
                    log::warn!(
                        "[DoubaoHistory] read doubao_account_owner failed conversation_id={}: {err}",
                        file.id
                    );
                })?;
            grant
                .finish(|| trash::ensure_visible(&grant, &file.id))
                .inspect_err(|&err| {
                    log::warn!(
                        "[DoubaoHistory] read visibility check failed conversation_id={}: {err}",
                        file.id
                    );
                })?;
            Ok((grant, file.id, owner, reference))
        })
        .await
        .map_err(|err| {
            log::warn!("[DoubaoHistory] read pre-check join failed: {err}");
            FAILED
        })??;
    log::info!("[DoubaoHistory] read start conversation_id={id} cursor={cursor:?}");
    let endpoint = varyai_ops::services::doubao_work::discover()
        .await
        .ok_or_else(|| {
            log::warn!(
                "[DoubaoHistory] read discover returned none conversation_id={id} cursor={cursor:?}"
            );
            ACCOUNT_ERROR
        })?;
    let input = json!({"conversationId":id,"expectedAccountId":owner,"cursor":cursor});
    let value = tokio::time::timeout(
        std::time::Duration::from_secs(25),
        varyai_ops::services::doubao_checkin::evaluate_script(&endpoint, SCRIPT, input),
    )
    .await
    .map_err(|_| {
        log::warn!(
            "[DoubaoHistory] read evaluate_script timed out after 25s conversation_id={id} cursor={cursor:?}"
        );
        ACCOUNT_ERROR
    })?
    .map_err(|_| {
        log::warn!(
            "[DoubaoHistory] read evaluate_script failed conversation_id={id} cursor={cursor:?}"
        );
        ACCOUNT_ERROR
    })?;
    let page = project(value, cursor.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || {
        if !db
            .get_bool_flag(varyai_backend::services::doubao_work::CONSENT_KEY)
            .unwrap_or(false)
        {
            log::warn!(
                "[DoubaoHistory] read post-check failed: consent disabled conversation_id={id}"
            );
            return Err(ACCOUNT_ERROR);
        }
        grant.finish(|| {
            trash::ensure_visible(&grant, &id).inspect_err(|&err| {
                log::warn!(
                    "[DoubaoHistory] read post-check visibility failed conversation_id={id}: {err}"
                );
            })?;
            let home = store(&grant.root).inspect_err(|&err| {
                log::warn!(
                    "[DoubaoHistory] read post-check store() failed conversation_id={id}: {err}"
                );
            })?;
            let file = locate(&home, &grant.root, &reference).inspect_err(|&err| {
                log::warn!(
                    "[DoubaoHistory] read post-check locate() failed conversation_id={id}: {err}"
                );
            })?;
            if sources::readonly::doubao_account_owner(&home, &file).inspect_err(|&err| {
                log::warn!(
                    "[DoubaoHistory] read post-check owner lookup failed conversation_id={id}: {err}"
                );
            })? != owner
            {
                log::warn!(
                    "[DoubaoHistory] read post-check owner changed conversation_id={id}"
                );
                return Err(ACCOUNT_ERROR);
            }
            Ok(page)
        })
    })
    .await
    .map_err(|err| {
        log::warn!("[DoubaoHistory] read post-check join failed: {err}");
        FAILED
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_selection_requires_complete_desktop_history_or_two_confirmed_prompts() {
        let page = |users: usize, complete: bool, preserved: bool| DesktopPage {
            messages: (0..users)
                .map(|_| Message {
                    role: "user".into(),
                    text: "Synthetic prompt".into(),
                    images: 0,
                    image_urls: Vec::new(),
                })
                .collect(),
            next: (!complete).then(|| "20".into()),
            complete,
            preserved,
        };
        assert_eq!(prompt_count(&page(1, false, true), 0), Some((1, false)));
        assert_eq!(prompt_count(&page(0, true, true), 1), Some((1, true)));
        assert_eq!(prompt_count(&page(1, false, true), 1), Some((2, true)));
        assert_eq!(prompt_count(&page(0, true, true), 0), Some((0, true)));
        assert_eq!(prompt_count(&page(1, true, false), 0), None);
    }
    #[test]
    fn desktop_pages_preserve_text_and_validate_pagination_and_projection() {
        assert!(matches!(
            project(
                json!({"outcome":"unavailable","reason":"accountMismatch"}),
                None
            ),
            Err("sessionHistory.doubaoAccountMismatch")
        ));
        let page = project(json!({"outcome":"ok","messages":[{"role":"user","text":"Synthetic question","images":0},{"role":"assistant","text":"Synthetic answer","images":0}],"next":null,"complete":true,"preserved":true}),None).unwrap();
        assert_eq!(page.messages[1].text, "Synthetic answer");
        assert!(page.complete);
        for invalid in [
            json!({"outcome":"unavailable"}),
            json!({"outcome":"ok","messages":[],"next":"20","complete":true,"preserved":true}),
            json!({"outcome":"ok","messages":[],"next":"20","complete":false,"preserved":true}),
            json!({"outcome":"ok","messages":[{"role":"tool","text":"Synthetic","images":0}],"next":null,"complete":true,"preserved":true}),
        ] {
            assert!(project(invalid, Some("20")).is_err());
        }
        assert!(!cursor_valid("9007199254740992"));
        assert!(!cursor_valid("-1"));
        let large_text = "x".repeat(260 * 1024);
        let large_messages: Vec<_> = (0..25)
            .map(|_| json!({"role":"assistant","text":large_text,"images":1500}))
            .collect();
        let large = project(
            json!({"outcome":"ok","messages":large_messages,"next":null,"complete":true,"preserved":true}),
            None,
        )
        .unwrap();
        assert_eq!(large.messages.len(), 25);
        assert!(large.complete);

        let valid_png = "data:image/png;base64,iVBORw0KGgo=";
        let img_page = project(
            json!({
                "outcome": "ok",
                "messages": [{
                    "role": "user",
                    "text": "",
                    "images": 3,
                    "imageUrls": [
                        valid_png,
                        "https://cdn.invalid/raw.png",
                        "data:image/svg+xml;base64,PHN2Zz4="
                    ]
                }],
                "next": null,
                "complete": true,
                "preserved": true
            }),
            None,
        )
        .unwrap();
        assert_eq!(img_page.messages[0].images, 3);
        assert_eq!(img_page.messages[0].image_urls, vec![valid_png]);
    }
}
