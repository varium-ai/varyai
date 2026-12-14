//! Shared native Codex continuation filename identity (without filesystem access).
use std::path::Path;

pub(crate) fn page_ids(path: &Path) -> Option<(&str, &str)> {
    let name = path.file_name()?.to_str()?;
    let name = [".zst", ".zstd", ".gz"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(name);
    let stem = name.strip_suffix(".jsonl")?;
    if !stem.starts_with("rollout-") {
        return None;
    }
    let split = stem.len().checked_sub(37)?;
    if !matches!(stem.as_bytes().get(split), Some(b'_' | b'.')) {
        return None;
    }
    let thread = stem.get(split.checked_sub(36)?..split)?;
    let page = stem.get(split + 1..)?;
    let canonical = |id: &str| uuid::Uuid::parse_str(id).is_ok_and(|value| value.to_string() == id);
    (canonical(thread) && canonical(page)).then_some((thread, page))
}
