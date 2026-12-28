//! Paginated desktop history. Credentials remain inside the signed-in client.
use super::*;
use serde::Deserialize;
use serde_json::{json, Value};

pub(super) mod media;

const ACCOUNT_ERROR: &str = "sessionHistory.doubaoAccountUnavailable";
const DISCONNECTED: &str = "sessionHistory.bodyNativeDisconnected";
const SCRIPT: &str = include_str!("../../../../resources/doubao-history.js");

#[derive(Deserialize, Serialize)]
pub struct DesktopPage {
    messages: Vec<Message>,
    next: Option<String>,
    complete: bool,
    preserved: bool,
}

#[derive(Deserialize)]
struct NativeMessage {
    #[serde(default)]
    steps: Vec<HistoryStep>,
    role: String,
    text: String,
    images: usize,
    #[serde(default, rename = "imageUrls")]
    image_urls: Vec<String>,
    #[serde(default, rename = "localImagePaths")]
    local_image_paths: Vec<String>,
    #[serde(default, rename = "svgOutputs")]
    svg_outputs: Vec<PathBuf>,
}

fn chat_svg(home: &Path, path: &Path, remaining: &mut usize) -> Option<String> {
    let relative = path.strip_prefix(home.join("DoubaoWork/chats")).ok()?;
    if relative.components().count() != 3 || !path.extension()?.eq_ignore_ascii_case("svg") {
        return None;
    }
    images::Attachment::Project(path.to_owned()).resolve(&[], Some(home), remaining)
}

#[derive(Deserialize)]
struct NativePage {
    outcome: String,
    reason: Option<String>,
    #[serde(default)]
    diagnostics: Option<Value>,
    #[serde(default)]
    messages: Vec<NativeMessage>,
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

fn classify_local_path(path: &Path, grant_roots: &[PathBuf]) -> &'static str {
    if grant_roots.iter().any(|root| path.starts_with(root)) {
        return "grant_root";
    }
    if path.starts_with(std::env::temp_dir())
        || path.starts_with("/tmp")
        || path.starts_with("/private/tmp")
    {
        return "temp";
    }
    let home = varyai_backend::config::get_home_dir();
    if path.starts_with(home.join("Downloads")) {
        return "downloads";
    }
    if path.starts_with(home.join("Desktop")) {
        return "desktop";
    }
    if path.starts_with(home.join("Pictures")) {
        return "pictures";
    }
    if path.starts_with(home.join("Documents")) {
        return "documents";
    }
    "other"
}

#[cfg(test)]
fn project(value: Value, cursor: Option<&str>) -> Result<DesktopPage> {
    project_with_roots(value, cursor, &[])
}

#[cfg(test)]
fn project_with_roots(
    value: Value,
    cursor: Option<&str>,
    local_roots: &[PathBuf],
) -> Result<DesktopPage> {
    futures::executor::block_on(project_with_media(
        value,
        cursor,
        local_roots,
        &media::Receipts::default(),
        |_, _| std::future::ready(None),
    ))
}

async fn project_with_media<F>(
    value: Value,
    cursor: Option<&str>,
    local_roots: &[PathBuf],
    receipts: &media::Receipts,
    mut download: impl FnMut(url::Url, usize) -> F,
) -> Result<DesktopPage>
where
    F: std::future::Future<Output = Option<String>>,
{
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
    let mut local_resolved = 0usize;
    let mut local_rejected: Vec<&'static str> = Vec::new();
    let mut remaining_downloads = media::DOWNLOAD_LIMIT;
    let mut messages = Vec::with_capacity(page.messages.len());
    for message in page.messages {
        let assistant = message.role == "assistant";
        let mut valid = Vec::new();
        if assistant && message.svg_outputs.len() == 1 {
            let home = varyai_backend::config::get_home_dir();
            if let Some(url) = chat_svg(&home, &message.svg_outputs[0], &mut remaining_image_bytes)
            {
                valid.push(url);
            }
        }
        for url in message.image_urls {
            if let Some(url) = images::preview_url(&url, assistant, &mut remaining_image_bytes) {
                valid.push(url);
            }
        }
        for raw in message.local_image_paths {
            let path = Path::new(&raw);
            if !path.is_absolute()
                || path
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
                || !images::is_raster_extension(path)
            {
                if local_rejected.len() < 8 {
                    local_rejected.push("invalid_path_or_ext");
                }
                continue;
            }
            let resolved = images::local_image(path, local_roots, &mut remaining_image_bytes);
            #[cfg(target_os = "macos")]
            let resolved = resolved.or_else(|| {
                let s = path.to_str()?;
                (s.starts_with("/tmp/") || s.starts_with("/var/folders/"))
                    .then(|| {
                        images::local_image(
                            Path::new(&format!("/private{s}")),
                            local_roots,
                            &mut remaining_image_bytes,
                        )
                    })
                    .flatten()
            });
            if let Some(data_url) = resolved {
                local_resolved += 1;
                valid.push(data_url);
                continue;
            }
            if !assistant && remaining_downloads > 0 && remaining_image_bytes > 32 {
                if let Some(link) = receipts.url(path) {
                    remaining_downloads -= 1;
                    if let Some(data_url) =
                        download(link, remaining_image_bytes).await.and_then(|url| {
                            images::preview_url(&url, false, &mut remaining_image_bytes)
                        })
                    {
                        valid.push(data_url);
                        continue;
                    }
                }
            }
            if local_rejected.len() < 8 {
                local_rejected.push(classify_local_path(path, local_roots));
            }
        }
        let mut images = message.images.max(valid.len());
        let mut text = message.text;
        if text.contains("!&#91;") || (assistant && text.contains("![")) {
            let (rewritten, urls) = images::resolve_markdown_images(
                &text,
                images::MarkdownSource::DoubaoAccount { assistant },
                None,
                local_roots,
                &mut remaining_image_bytes,
            );
            text = rewritten;
            images = images.saturating_add(urls.len());
            valid.extend(urls);
        }
        let steps = message
            .steps
            .into_iter()
            .map(|step| match step {
                HistoryStep::ToolCall {
                    name, call_index, ..
                } => HistoryStep::ToolCall {
                    name,
                    call_index,
                    detail: None,
                },
                other => other,
            })
            .filter(|step| {
                assistant
                    && match step {
                        HistoryStep::Elapsed { seconds } => (1..=86400).contains(seconds),
                        HistoryStep::FileRead { file, .. } => {
                            file.len() <= 180
                                && !file.is_empty()
                                && !file.contains(['/', '\\', ':'])
                                && !file.chars().any(char::is_control)
                        }
                        HistoryStep::Thinking => true,
                        HistoryStep::ToolCall { name, .. }
                        | HistoryStep::ToolResult { name, .. } => {
                            name.is_empty() || valid_tool_name(name)
                        }
                        HistoryStep::Progress { text } => {
                            !text.trim().is_empty() && text.len() <= 65536
                        }
                    }
            })
            .take(2048)
            .collect();
        messages.push(Message {
            steps,
            role: message.role,
            text,
            images,
            image_urls: valid,
        });
    }
    log::info!(
        "[DoubaoHistory] project ok cursor={cursor:?} messages={} next={:?} complete={} preserved={} local_resolved={} local_rejected={:?} diagnostics={}",
        messages.len(),
        page.next,
        page.complete,
        page.preserved,
        local_resolved,
        local_rejected,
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
        let page = read_page(reference.clone(), cursor, db.clone(), false).await?;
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
    read_page(reference, cursor, db, true).await
}

async fn read_page(
    reference: Reference,
    cursor: Option<String>,
    db: std::sync::Arc<varyai_backend::database::Database>,
    recover_previews: bool,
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
    let (grant, id, owner, reference, receipts) =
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
            let receipts = if recover_previews {
                sources::readonly::media_journal_prefix(&home, &file)
                    .map(|prefix| media::receipts(&prefix))
                    .unwrap_or_default()
            } else {
                media::Receipts::default()
            };
            Ok((grant, file.id, owner, reference, receipts))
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
            DISCONNECTED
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
    let image_roots = images::roots(
        &std::iter::once(grant.root.clone())
            .chain(grant.additional_roots.iter().cloned())
            .collect::<Vec<_>>(),
    );
    let local_roots = images::assistant_roots(&image_roots, None);
    let mut media_client = None;
    let page = project_with_media(
        value,
        cursor.as_deref(),
        &local_roots,
        &receipts,
        |url, remaining| {
            let client = media_client.get_or_insert_with(media::client).clone();
            async move { media::download(client?, url, remaining).await }
        },
    )
    .await?;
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

    #[tokio::test]
    async fn desktop_user_image_can_use_only_its_own_journal_receipt_as_fallback() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let clipboard = root.join("clipboard");
        std::fs::create_dir(&clipboard).unwrap();
        let local = clipboard.join("local.png");
        std::fs::write(&local, b"\x89PNG\r\n\x1a\n").unwrap();
        let outside = root.join("outside.png");
        let other = root.join("other.png");
        let url =
            "https://p9-flow-sign.byteimg.com/fixture?x-expires=4102444800&x-signature=fixture";
        let journal = [
                json!({"role":"assistant","tool_calls":[
                    {"id":"read-one","type":"function","function":{"name":"Read","arguments":{"file_path":outside}}},
                    {"id":"read-local","type":"function","function":{"name":"Read","arguments":{"file_path":local}}}
                ]}),
                json!({"role":"tool","tool_call_id":"read-one","content":format!("Read media file {} (image).", outside.display()),"image_link_list":[url]}),
                json!({"role":"tool","tool_call_id":"read-local","content":format!("Read media file {} (image).", local.display()),"image_link_list":[url]}),
                json!({"role":"tool","tool_call_id":"read-other","content":format!("Read media file {} (image).", other.display()),"image_link_list":[url]}),
            ]
            .map(|row| row.to_string())
            .join("\n");
        let relative = PathBuf::from(
            "Default/.doubaowork/agent_mode/workspace/.sessions/123/agents/m_fixture/system/trajectory.jsonl",
        );
        let journal_path = root.join(&relative);
        std::fs::create_dir_all(journal_path.parent().unwrap()).unwrap();
        std::fs::write(journal_path, journal).unwrap();
        let home = store(&root).unwrap();
        let owning_file = FileEntry::for_id_and_path("123".into(), relative.clone());
        let unrelated_file = FileEntry::for_id_and_path("321".into(), relative);
        let prefix = sources::readonly::media_journal_prefix(&home, &owning_file).unwrap();
        assert!(sources::readonly::media_journal_prefix(&home, &unrelated_file).is_none());
        let links = media::receipts(&prefix);
        let data = json!({"outcome":"ok","next":null,"complete":true,"preserved":true,"messages":[
            {"role":"user","text":"Synthetic question","images":1,"localImagePaths":[local]},
            {"role":"assistant","text":"Synthetic reply","images":1,"localImagePaths":[outside]},
            {"role":"user","text":"","images":2,"localImagePaths":[other,outside]}
        ]});
        let mut calls = Vec::new();
        let page = project_with_media(data, None, &[clipboard], &links, |url, _| {
            calls.push(url);
            std::future::ready(Some("data:image/png;base64,iVBORw0KGgo=".into()))
        })
        .await
        .unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(page.messages[0].text, "Synthetic question");
        assert_eq!(page.messages[0].image_urls.len(), 1);
        assert_eq!(page.messages[1].text, "Synthetic reply");
        assert!(page.messages[1].image_urls.is_empty());
        assert_eq!(page.messages[2].images, 2);
        assert_eq!(page.messages[2].image_urls.len(), 1);
        let serialized = serde_json::to_string(&page).unwrap();
        assert!(!serialized.contains("x-signature"));
        assert!(!serialized.contains("outside.png"));
    }
    #[test]
    fn desktop_steps_require_assistant_and_valid_names() {
        let page=project(json!({"outcome":"ok","messages":[
            {"role":"user","text":"Question","images":0,"steps":[{"kind":"thinking"}]},
            {"role":"assistant","text":"","images":0,"steps":[{"kind":"thinking"},{"kind":"toolCall","name":"Read"},{"kind":"toolCall","name":"/invalid/path"}]}
        ],"complete":true,"preserved":true}),None).unwrap();
        assert!(page.messages[0].steps.is_empty());
        assert_eq!(page.messages[1].steps.len(), 2);
    }

    #[test]
    fn doubao_encoded_image_delimiters_preserve_text_and_image_counts() {
        let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAADAAAAAcAQMAAAAdoq6JAAAABlBMVEUQpqbma00S3bToAAAAEklEQVR42mNgYGD4//8/w1CmAIzrU61qu0xnAAAAAElFTkSuQmCC";
        let photo = format!("!&#91;swatch&#93;&#40;{png}&#41;");
        let page = project(json!({"outcome":"ok","messages":[
            {"role":"user","text":format!("Before {photo} after"),"images":0},
            {"role":"assistant","text":format!("OK\n\n```svg\n<svg><circle r=\"1\"/></svg>\n```\n\n{photo}"),"images":0},
            {"role":"assistant","text":format!("{photo} ![plain]({png})"),"images":2,"imageUrls":[png]}
        ]}),None).unwrap();
        assert_eq!(page.messages[0].text, "Before  after");
        assert_eq!(
            page.messages[1].text.trim_end(),
            "OK\n\n```svg\n<svg><circle r=\"1\"/></svg>\n```"
        );
        for message in &page.messages[..2] {
            assert_eq!(message.images, 1);
            assert_eq!(message.image_urls, [png]);
        }
        assert_eq!(page.messages[2].images, 4);
        assert_eq!(page.messages[2].image_urls, [png; 3]);
    }

    #[test]
    fn doubao_encoded_images_do_not_decode_arbitrary_entities_or_code() {
        let png = "!&#91;demo&#93;&#40;data:image/png;base64,iVBORw0KGgo=&#41;";
        let ignored = format!("`{png}`\n~~~md\n{png}\n~~~\n!&#91;x&#93;&#40;https://example.invalid/x.png&#41;\n!&#91;x&#93;&#40;file:///tmp/example.png&#41;\n!&#91;x&#93;&#40;data:image/png;base64,broken&#41;\n&#60;script&#62;");
        let svg = "!&#91;figure&#93;&#40;data:image/svg+xml,%3Csvg%3E%3Ccircle%20r%3D%225%22/%3E%3C/svg%3E&#41;";
        let page = project(
            json!({"outcome":"ok","messages":[
                {"role":"assistant","text":ignored,"images":0},
                {"role":"user","text":svg,"images":0},
                {"role":"assistant","text":svg,"images":0}
            ]}),
            None,
        )
        .unwrap();
        assert_eq!(page.messages[0].text, ignored);
        assert_eq!(page.messages[0].images, 0);
        assert!(page.messages[1].image_urls.is_empty());
        assert_eq!(page.messages[2].images, 1);
        assert!(super::super::svg::valid_svg_data_url(
            &page.messages[2].image_urls[0]
        ));
        let other = images::messages_with_assistant_roots(
            std::iter::once(Turn::text("assistant", png, "")),
            &[],
            None,
            &[],
        );
        assert_eq!(other[0].images, 0);
        assert_eq!(other[0].text, png);
    }

    #[test]
    fn visual_results_doubao_outputs_are_scoped_to_chat_folders() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let file = home.join("DoubaoWork/chats/2026-12-24/task/bird.svg");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "<svg><circle/></svg>").unwrap();
        let mut budget = 4096;
        assert!(chat_svg(&home, &file, &mut budget).is_some());
        // Joining onto a verbatim Windows path would normalize away the parent component.
        let mut traversal = file.parent().unwrap().to_path_buf();
        for part in ["..", "task", "bird.svg"] {
            traversal
                .as_mut_os_string()
                .push(std::path::MAIN_SEPARATOR_STR);
            traversal.as_mut_os_string().push(part);
        }
        assert!(traversal
            .components()
            .any(|part| part == std::path::Component::ParentDir));
        assert!(chat_svg(&home, &traversal, &mut budget).is_none());
        assert!(chat_svg(&home.join("other"), &file, &mut budget).is_none());
    }

    #[test]
    fn history_media_account_page_sanitizes_assistant_svg_only() {
        let encoded="data:image/svg+xml,%3Csvg%3E%3Cscript%3Ebad%3C/script%3E%3Ccircle%20r%3D%223%22/%3E%3C/svg%3E";
        let page = project(
            json!({"outcome":"ok","next":null,"complete":true,"preserved":true,"messages":[
                {"role":"assistant","text":format!("![figure]({encoded})"),"images":0},
                {"role":"user","text":"","images":1,"imageUrls":[encoded]}
            ]}),
            None,
        )
        .unwrap();
        assert_eq!(page.messages[0].images, 1);
        assert!(svg::valid_svg_data_url(&page.messages[0].image_urls[0]));
        assert!(page.messages[1].image_urls.is_empty());
    }

    #[test]
    fn short_selection_requires_complete_desktop_history_or_two_confirmed_prompts() {
        let page = |users: usize, complete: bool, preserved: bool| DesktopPage {
            messages: (0..users)
                .map(|_| Message {
                    steps: vec![],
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

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let png = root.join("local.png");
        let outside_dir = tempfile::tempdir().unwrap();
        let outside = outside_dir
            .path()
            .canonicalize()
            .unwrap()
            .join("secret.png");
        let png_bytes = b"\x89PNG\r\n\x1a\ndoubao-local";
        std::fs::write(&png, png_bytes).unwrap();
        std::fs::write(&outside, png_bytes).unwrap();
        let local_page = project_with_roots(
            json!({
                "outcome": "ok",
                "messages": [{
                    "role": "user",
                    "text": "",
                    "images": 2,
                    "localImagePaths": [png.to_string_lossy(), outside.to_string_lossy()]
                }],
                "next": null,
                "complete": true,
                "preserved": true
            }),
            None,
            &[root],
        )
        .unwrap();
        assert_eq!(local_page.messages[0].images, 2);
        assert_eq!(local_page.messages[0].image_urls.len(), 1);
        assert!(local_page.messages[0].image_urls[0].starts_with("data:image/png;base64,"));
        let serialized = serde_json::to_string(&local_page).unwrap();
        assert!(!serialized.contains("localImagePaths"));
        assert!(!serialized.contains(&png.to_string_lossy().to_string()));
        assert!(!serialized.contains(&outside.to_string_lossy().to_string()));
    }
}
