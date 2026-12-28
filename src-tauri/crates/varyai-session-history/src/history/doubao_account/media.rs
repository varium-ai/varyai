use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{path::Component, time::Duration};
use url::Url;

pub(in crate::history) const DOWNLOAD_LIMIT: usize = 8;
const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Receipts(HashMap<String, Option<Url>>);

impl Receipts {
    pub(super) fn url(&self, path: &Path) -> Option<Url> {
        self.0.get(&path_key(path)?)?.clone()
    }
}

fn path_key(path: &Path) -> Option<String> {
    if !crate::access::is_local_absolute(path)
        || !images::is_raster_extension(path)
        || path.components().any(|part| part == Component::ParentDir)
    {
        return None;
    }
    let text = path.to_str()?;
    if text.chars().any(char::is_control) {
        return None;
    }
    #[cfg(windows)]
    return Some(text.trim_start_matches(r"\\?\").replace('/', "\\"));
    #[cfg(not(windows))]
    Some(text.to_owned())
}

fn media_url(raw: &str, suffix: &str) -> Option<Url> {
    if raw.len() > 4096 || raw.chars().any(char::is_control) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let server = url.host_str()?.strip_prefix('p')?.strip_suffix(suffix)?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
        || !(1..=3).contains(&server.len())
        || !server.bytes().all(|b| b.is_ascii_digit())
        || !url
            .query_pairs()
            .any(|(key, value)| key == "x-signature" && !value.is_empty())
        || !url
            .query_pairs()
            .any(|(key, value)| key == "x-expires" && value.parse::<u64>().is_ok())
    {
        return None;
    }
    Some(url)
}

pub(in crate::history) fn generated_image_url(raw: &str) -> Option<Url> {
    media_url(raw, "-flow-imagex-sign.byteimg.com")
}

// A media receipt is useful only when it belongs to a preceding native Read of
// the same path. Never resolve the path here or trust a filename-only match.
pub(super) fn receipts(prefix: &[u8]) -> Receipts {
    let mut links = Receipts::default();
    let mut pending = HashMap::new();
    for line in prefix.split(|&byte| byte == b'\n').take(1024) {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(row) = serde_json::from_slice::<Value>(line) else {
            pending.clear();
            continue;
        };
        if !native::visible_visual_block(&row) {
            pending.clear();
            continue;
        }
        match native::field(&row, "role") {
            "assistant" => {
                pending.clear();
                for call in row["tool_calls"].as_array().into_iter().flatten().take(32) {
                    let id = native::field(call, "id");
                    let function = &call["function"];
                    let raw = native::field(&function["arguments"], "file_path");
                    if id.is_empty() || id.len() > 128 {
                        continue;
                    }
                    let path = (call["type"] == "function" && function["name"] == "Read")
                        .then(|| path_key(Path::new(raw)))
                        .flatten()
                        .map(|key| (key, raw.to_owned()));
                    pending
                        .entry(id.to_owned())
                        .and_modify(|value| *value = None)
                        .or_insert(path);
                }
            }
            "tool" => {
                let Some(Some((key, raw))) = pending.remove(native::field(&row, "tool_call_id"))
                else {
                    continue;
                };
                let Some([link]) = row["image_link_list"].as_array().map(Vec::as_slice) else {
                    continue;
                };
                if !matches!(row["is_error"], Value::Null | Value::Bool(false))
                    || !native::field(&row, "content")
                        .starts_with(&format!("Read media file {raw} (image)."))
                {
                    continue;
                }
                if let Some(url) = link
                    .as_str()
                    .and_then(|raw| media_url(raw, "-flow-sign.byteimg.com"))
                {
                    links
                        .0
                        .entry(key)
                        .and_modify(|current| {
                            if current.as_ref() != Some(&url) {
                                *current = None;
                            }
                        })
                        .or_insert(Some(url));
                }
            }
            _ => pending.clear(),
        }
    }
    links
}

pub(in crate::history) fn client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()
        .ok()
}

pub(in crate::history) async fn download(
    client: reqwest::Client,
    url: Url,
    remaining: usize,
) -> Option<String> {
    let mut response = client.get(url).send().await.ok()?;
    let max_bytes = remaining.saturating_sub(32).saturating_mul(3) / 4;
    let limit = MAX_IMAGE_BYTES.min(max_bytes);
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|len| len > limit as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > limit - bytes.len() {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let mime = native::sniff_raster_mime(&bytes)?;
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    const LINK: &str =
        "https://p26-flow-sign.byteimg.com/fixture?x-expires=4102444800&x-signature=fixture";

    #[test]
    fn only_successful_unambiguous_read_receipts_supply_doubao_media() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let path = root.join("image.png");
        let call = json!({"role":"assistant","tool_calls":[
            {"id":"read","type":"function","function":{"name":"Read","arguments":{"file_path":path}}}
        ]});
        let result = json!({"role":"tool","tool_call_id":"read","content":format!("Read media file {} (image).",path.display()),"image_link_list":[LINK]});
        let parse = |rows: &[Value]| {
            receipts(
                &rows
                    .iter()
                    .map(|row| format!("{row}\n"))
                    .collect::<String>()
                    .into_bytes(),
            )
        };
        assert!(parse(&[call.clone(), result.clone()]).url(&path).is_some());
        assert!(parse(&[call.clone(), result.clone()])
            .url(&root.join("other").join("image.png"))
            .is_none());
        for (key, value) in [
            ("is_error", json!(true)),
            ("ignored", json!(true)),
            ("tool_call_id", json!("unmatched")),
            ("content", json!("Synthetic unrelated result")),
            ("image_link_list", json!([LINK, LINK])),
            ("image_link_list", json!(["https://p26-flow-sign.byteimg.com.invalid/fixture?x-expires=4102444800&x-signature=fixture"])),
        ] {
            let mut invalid = result.clone();
            invalid[key] = value;
            assert!(parse(&[call.clone(), invalid]).url(&path).is_none());
        }
        let mut other = result.clone();
        other["image_link_list"] = json!([LINK.replace("/fixture?", "/different?")]);
        assert!(parse(&[call.clone(), result.clone(), call, other])
            .url(&path)
            .is_none());
        assert!(parse(&[result]).url(&path).is_none());
        for invalid in [
            LINK.replace("https:", "http:"),
            LINK.replace(".com/", ".com:8443/"),
            LINK.replace("https://", "https://user@"),
            LINK.replace("x-signature", "unexpected"),
        ] {
            assert!(media_url(&invalid, "-flow-sign.byteimg.com").is_none());
        }
    }

    #[cfg(windows)]
    #[test]
    fn account_path_and_windows_journal_path_share_identity() {
        assert_eq!(
            path_key(Path::new(r"\\?\C:\Users\fixture\Downloads\image.png")),
            path_key(Path::new("C:/Users/fixture/Downloads/image.png"))
        );
        assert!(path_key(Path::new(r"\\server\share\image.png")).is_none());
        assert!(path_key(Path::new(r"C:\Users\fixture\Downloads\..\image.png")).is_none());
    }

    #[tokio::test]
    async fn downloader_bounds_transfer_and_rejects_redirects_and_non_images() {
        async fn serve(response: &'static [u8], limit: usize) -> Option<String> {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let task = tokio::spawn(async move {
                let (socket, _) = listener.accept().await.unwrap();
                let mut socket = BufReader::new(socket);
                let mut line = String::new();
                socket.read_line(&mut line).await.unwrap();
                assert_eq!(line, "GET /image HTTP/1.1\r\n");
                loop {
                    line.clear();
                    let bytes = socket.read_line(&mut line).await.unwrap();
                    if bytes == 0 || line == "\r\n" {
                        break;
                    }
                }
                socket.get_mut().write_all(response).await.unwrap();
            });
            let url = Url::parse(&format!("http://{addr}/image")).unwrap();
            let result = download(client().unwrap(), url, limit).await;
            task.await.unwrap();
            result
        }
        let png = b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\n\x89PNG\r\n\x1a\n";
        assert_eq!(
            serve(png, 4096).await.as_deref(),
            Some("data:image/png;base64,iVBORw0KGgo=")
        );
        assert!(serve(png, 40).await.is_none());
        assert!(serve(
            b"HTTP/1.1 302 Found\r\nLocation: /image\r\nContent-Length: 0\r\n\r\n",
            4096
        )
        .await
        .is_none());
        assert!(
            serve(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\n<svg/>", 4096)
                .await
                .is_none()
        );
        assert!(
            serve(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n", 4096)
                .await
                .is_none()
        );
        assert!(serve(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n8\r\n\x89PNG\r\n\x1a\n\r\n0\r\n\r\n", 40).await.is_none());
    }
}
