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
    messages: Vec<Message>,
    next: Option<String>,
    #[serde(default)]
    complete: bool,
    #[serde(default)]
    preserved: bool,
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
    let page: NativePage = serde_json::from_value(value).map_err(|_| ACCOUNT_ERROR)?;
    if page.outcome == "unavailable" && page.reason.as_deref() == Some("accountMismatch") {
        return Err("sessionHistory.doubaoAccountMismatch");
    }
    if page.outcome != "ok"
        || page.next.as_deref().is_some_and(|next| {
            !cursor_valid(next)
                || cursor
                    .is_some_and(|cursor| next.parse::<u64>().ok() >= cursor.parse::<u64>().ok())
        })
        || (page.complete && (page.next.is_some() || !page.preserved))
        || page
            .messages
            .iter()
            .any(|message| !matches!(message.role.as_str(), "user" | "assistant"))
    {
        return Err(ACCOUNT_ERROR);
    }
    Ok(DesktopPage {
        messages: page.messages,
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
        return Err(STALE);
    }
    if !db
        .get_bool_flag(varyai_backend::services::doubao_work::CONSENT_KEY)
        .unwrap_or(false)
    {
        return Err(ACCOUNT_ERROR);
    }
    let (grant, id, owner, reference) =
        tauri::async_runtime::spawn_blocking(move || -> Result<_> {
            let grant = Grant::acquire(Agent::DoubaoWork)?;
            let home = store(&grant.root)?;
            let file = locate(&home, &grant.root, &reference)?;
            if file.id.is_empty()
                || file.id.len() > 32
                || !file.id.bytes().all(|byte| byte.is_ascii_digit())
            {
                return Err(STALE);
            }
            let owner = sources::readonly::doubao_account_owner(&home, &file)?;
            grant.finish(|| trash::ensure_visible(&grant, &file.id))?;
            Ok((grant, file.id, owner, reference))
        })
        .await
        .map_err(|_| FAILED)??;
    let endpoint = varyai_ops::services::doubao_work::discover()
        .await
        .ok_or(ACCOUNT_ERROR)?;
    let input = json!({"conversationId":id,"expectedAccountId":owner,"cursor":cursor});
    let value = tokio::time::timeout(
        std::time::Duration::from_secs(25),
        varyai_ops::services::doubao_checkin::evaluate_script(&endpoint, SCRIPT, input),
    )
    .await
    .map_err(|_| ACCOUNT_ERROR)?
    .map_err(|_| ACCOUNT_ERROR)?;
    let page = project(value, cursor.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || {
        if !db
            .get_bool_flag(varyai_backend::services::doubao_work::CONSENT_KEY)
            .unwrap_or(false)
        {
            return Err(ACCOUNT_ERROR);
        }
        grant.finish(|| {
            trash::ensure_visible(&grant, &id)?;
            let home = store(&grant.root)?;
            let file = locate(&home, &grant.root, &reference)?;
            if sources::readonly::doubao_account_owner(&home, &file)? != owner {
                return Err(ACCOUNT_ERROR);
            }
            Ok(page)
        })
    })
    .await
    .map_err(|_| FAILED)?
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
    }
}
