//! Read compressed copies of known native files inside the existing source roots.
use super::{Dir, Path, PathBuf, Result, FAILED, STALE, UNSUPPORTED};
use cap_std::fs::File;
use std::io::Read;

const SUFFIXES: [&str; 3] = [".zst", ".zstd", ".gz"];

pub(crate) fn logical(path: &Path) -> &Path {
    let Some(name) = path.to_str() else {
        return path;
    };
    SUFFIXES
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .map_or(path, Path::new)
}

pub(super) fn packed(path: &Path) -> bool {
    logical(path) != path
}

// Prefer the native plain file if an identical path also has an archive copy.
// Other paths owning the same session ID still go through the identity checks.
pub(super) fn prefer_plain<T>(entries: &mut Vec<T>, path: impl Fn(&T) -> &Path) {
    entries.sort_by(|a, b| path(a).cmp(path(b)));
    let mut seen = std::collections::HashSet::new();
    entries.retain(|entry| seen.insert(logical(path(entry)).to_owned()));
}

pub(super) fn variants(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    std::iter::once(path.to_owned()).chain(SUFFIXES.iter().map(move |suffix| {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        PathBuf::from(name)
    }))
}

/// Resolve only an already-known native pathname and its compressed equivalents.
pub(crate) fn find(home: &Dir, path: &Path) -> Result<Option<PathBuf>> {
    for candidate in variants(path) {
        match home.symlink_metadata(&candidate) {
            Ok(meta) if meta.is_file() => return Ok(Some(candidate)),
            Ok(_) => return Err(STALE),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => return Err(STALE),
        }
    }
    Ok(None)
}

pub(crate) fn reader(file: File, path: &Path, len: u64) -> Result<Box<dyn Read>> {
    if !packed(path) {
        return Ok(Box::new(file.take(len)));
    }
    let input = file.take(len);
    if path.extension().is_some_and(|suffix| suffix == "gz") {
        Ok(Box::new(flate2::read::MultiGzDecoder::new(input)))
    } else {
        let mut decoder = zstd::stream::read::Decoder::new(input).map_err(|_| UNSUPPORTED)?;
        decoder.window_log_max(25).map_err(|_| UNSUPPORTED)?;
        Ok(Box::new(decoder))
    }
}

pub(crate) fn prefix(file: File, path: &Path, limit: usize) -> Result<(Vec<u8>, bool)> {
    let meta = file.metadata().map_err(|_| STALE)?;
    if !meta.is_file() {
        return Err(STALE);
    }
    let mut bytes = Vec::new();
    reader(file, path, meta.len())?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| if packed(path) { UNSUPPORTED } else { FAILED })?;
    let complete = bytes.len() <= limit;
    bytes.truncate(limit);
    Ok((bytes, complete))
}

#[cfg(any(test, feature = "test-support"))]
pub(super) fn pack_fixture(path: &Path) -> PathBuf {
    let output = variants(path).nth(1).unwrap();
    zstd::stream::copy_encode(
        std::fs::File::open(path).unwrap(),
        std::fs::File::create(&output).unwrap(),
        1,
    )
    .unwrap();
    std::fs::remove_file(path).unwrap();
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_reads_reject_invalid_frames_and_never_extract_files() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("archive.jsonl");
        std::fs::write(&file, vec![b'x'; 8192]).unwrap();
        let path = pack_fixture(&file);
        let home = Dir::open_ambient_dir(root.path(), cap_std::ambient_authority()).unwrap();
        let relative = path.strip_prefix(root.path()).unwrap();
        let (bytes, whole) = prefix(home.open(relative).unwrap(), relative, 32).unwrap();
        assert_eq!(bytes, vec![b'x'; 32]);
        assert!(!whole);
        assert!(!file.exists());
        let mut archived = std::fs::read(&path).unwrap();
        archived.truncate(archived.len() - 1);
        std::fs::write(&path, archived).unwrap();
        assert!(prefix(home.open(relative).unwrap(), relative, 8192).is_err());
    }

    #[test]
    fn compressed_reader_has_no_total_input_size_cap() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("archive.jsonl");
        std::fs::write(&file, b"Synthetic conversation\n").unwrap();
        let path = pack_fixture(&file);
        let home = Dir::open_ambient_dir(root.path(), cap_std::ambient_authority()).unwrap();
        let relative = path.strip_prefix(root.path()).unwrap();
        let mut decoded = Vec::new();
        reader(home.open(relative).unwrap(), relative, 300 * 1024 * 1024)
            .unwrap()
            .read_to_end(&mut decoded)
            .unwrap();
        assert_eq!(decoded, b"Synthetic conversation\n");
    }
}
