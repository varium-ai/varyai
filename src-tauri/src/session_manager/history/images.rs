//! Resolve transcript-owned raster attachments without exposing arbitrary local files.
use super::{native, store, Message, Turn};
use base64::{engine::general_purpose::STANDARD, Engine};
use cap_std::fs::Dir;
use std::{
    io::Read,
    path::{Path, PathBuf},
};

const MAX_IMAGE: usize = 4 * 1024 * 1024;
const MAX_PAGE: usize = 24 * 1024 * 1024;

fn attachment_roots(home: &Path) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = home.join("Library/Application Support");
    #[cfg(target_os = "windows")]
    let base = home.join("AppData/Roaming");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let base = home.join(".config");
    ["Tideport Preview", "Tideport"]
        .into_iter()
        .map(|app| base.join(app).join("agent-session-attachments"))
        .collect()
}

fn local_image(path: &Path, roots: &[PathBuf], remaining: &mut usize) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    for root in roots {
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        if relative
            .components()
            .any(|p| !matches!(p, std::path::Component::Normal(_)))
        {
            return None;
        }
        let dir: Dir = store(root).ok()?;
        let mut file = dir.open(relative).ok()?;
        let meta = file.metadata().ok()?;
        let size = usize::try_from(meta.len()).ok()?;
        if !meta.is_file() || size > MAX_IMAGE || size > *remaining {
            return None;
        }
        let mut bytes = Vec::new();
        file.by_ref()
            .take((MAX_IMAGE + 1) as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() != size {
            return None;
        }
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            "image/jpeg"
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            "image/gif"
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            "image/webp"
        } else {
            return None;
        };
        *remaining -= size;
        return Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)));
    }
    None
}

pub(super) fn messages(turns: impl Iterator<Item = Turn>, roots: &[PathBuf]) -> Vec<Message> {
    let mut remaining = MAX_PAGE;
    turns
        .map(|turn| {
            let mut urls = Vec::new();
            for image in &turn.images {
                if native::valid_image(image) && image.len() <= remaining {
                    remaining -= image.len();
                    urls.push(image.clone());
                }
            }
            let mut text = turn.text;
            let mut missing = turn.images.len().saturating_sub(urls.len());
            if turn.role == "user" {
                let mut output = String::new();
                let mut rest = text.as_str();
                while let Some(start) = rest.find("<image ") {
                    output.push_str(&rest[..start]);
                    let Some(end) = rest[start..].find('>') else {
                        output.push_str(&rest[start..]);
                        rest = "";
                        break;
                    };
                    let marker = &rest[start..start + end + 1];
                    let path = marker
                        .split_once("path=\"")
                        .and_then(|(_, tail)| tail.split_once('"'))
                        .map(|(path, _)| path);
                    if let Some(path) = path {
                        if let Some(image) = local_image(Path::new(path), roots, &mut remaining) {
                            if !urls.contains(&image) {
                                urls.push(image);
                            }
                        } else {
                            missing += 1;
                        }
                    } else {
                        output.push_str(marker);
                    }
                    rest = &rest[start + end + 1..];
                }
                output.push_str(rest);
                text = output;
            }
            Message {
                role: turn.role,
                text: text.chars().take(65536).collect(),
                images: urls.len() + missing,
                image_urls: urls,
            }
        })
        .collect()
}

pub(super) fn roots(native: &[PathBuf]) -> Vec<PathBuf> {
    native
        .iter()
        .cloned()
        .chain(attachment_roots(&crate::config::get_home_dir()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raster_marker_resolves_only_within_authorized_roots() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let image = root.join("fixture.png");
        std::fs::write(&image, b"\x89PNG\r\n\x1a\nfixture").unwrap();
        let text = format!(
            "Synthetic question <image name=[Image #1] path=\"{}\">",
            image.display()
        );
        let turn = || Turn::text("user", &text, "");
        let loaded = messages(std::iter::once(turn()), std::slice::from_ref(&root));
        assert_eq!(loaded[0].image_urls.len(), 1);
        assert!(!loaded[0].text.contains("<image"));
        let denied = messages(std::iter::once(turn()), &[]);
        assert_eq!(denied[0].images, 1);
        assert!(denied[0].image_urls.is_empty());
        assert!(
            local_image(&root.join("../fixture.png"), &[root.clone()], &mut {
                MAX_PAGE
            })
            .is_none()
        );
        std::fs::write(&image, b"not an image").unwrap();
        assert!(local_image(&image, &[root], &mut { MAX_PAGE }).is_none());
    }
}

#[cfg(all(test, unix))]
#[test]
fn attachment_symlinks_cannot_escape_the_granted_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("granted");
    std::fs::create_dir(&root).unwrap();
    let outside = temp.path().join("outside.png");
    std::fs::write(&outside, b"\x89PNG\r\n\x1a\nfixture").unwrap();
    let link = root.join("link.png");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    assert!(local_image(&link, &[root], &mut { MAX_PAGE }).is_none());
}
