//! Only the current manifest, its live tables and its recovery logs belong to a catalog.
use super::*;
use leveldb_core::Record;
use std::collections::{BTreeMap, BTreeSet};

fn varint(input: &mut &[u8]) -> Result<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = input.split_first().ok_or(UNSUPPORTED)?;
        *input = rest;
        if shift == 63 && byte > 1 {
            return Err(UNSUPPORTED);
        }
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Ok(value);
        }
    }
    Err(UNSUPPORTED)
}

fn slice<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let len = usize::try_from(varint(input)?).map_err(|_| UNSUPPORTED)?;
    let (value, rest) = input.split_at_checked(len).ok_or(UNSUPPORTED)?;
    *input = rest;
    Ok(value)
}

fn log_records(bytes: &[u8], mut consume: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let mut fragmented = None::<Vec<u8>>;
    for block in bytes.chunks(32768) {
        let mut p = block;
        while p.len() >= 7 {
            let size = u16::from_le_bytes([p[4], p[5]]) as usize;
            let kind = p[6];
            if kind == 0 && p.iter().all(|b| *b == 0) {
                break;
            }
            let (data, rest) = p[7..].split_at_checked(size).ok_or(STALE)?;
            let checksum = crc32c::crc32c(&p[6..7 + size])
                .rotate_right(15)
                .wrapping_add(0xa282ead8);
            if p[..4] != checksum.to_le_bytes() {
                return Err(STALE);
            }
            p = rest;
            match (kind, fragmented.as_mut()) {
                (1, None) => consume(data)?,
                (2, None) => fragmented = Some(data.to_vec()),
                (3 | 4, Some(record)) => {
                    record.extend_from_slice(data);
                    if kind == 4 {
                        consume(record)?;
                        fragmented = None;
                    }
                }
                _ => return Err(STALE),
            }
        }
        if p.len() < 7 && p.iter().any(|b| *b != 0) {
            return Err(STALE);
        }
    }
    if fragmented.is_some() {
        Err(STALE)
    } else {
        Ok(())
    }
}

#[derive(Default)]
struct Manifest {
    tables: BTreeSet<u64>,
    log: Option<u64>,
    previous_log: u64,
}

impl Manifest {
    fn edit(&mut self, mut p: &[u8]) -> Result<()> {
        while !p.is_empty() {
            match varint(&mut p)? {
                1 => {
                    if slice(&mut p)? != b"idb_cmp1" {
                        return Err(UNSUPPORTED);
                    }
                }
                2 => self.log = Some(varint(&mut p)?),
                3 | 4 => {
                    varint(&mut p)?;
                }
                5 => {
                    varint(&mut p)?;
                    slice(&mut p)?;
                }
                6 => {
                    varint(&mut p)?;
                    self.tables.remove(&varint(&mut p)?);
                }
                7 => {
                    varint(&mut p)?;
                    self.tables.insert(varint(&mut p)?);
                    varint(&mut p)?;
                    slice(&mut p)?;
                    slice(&mut p)?;
                }
                9 => self.previous_log = varint(&mut p)?,
                _ => return Err(UNSUPPORTED),
            }
        }
        Ok(())
    }
}

type IndexedDbKeyPrefix = (u64, u64, u64);

fn prefix(key: &[u8]) -> Option<(IndexedDbKeyPrefix, &[u8])> {
    let (&byte, mut rest) = key.split_first()?;
    let mut number = |n: u8| {
        let (b, tail) = rest.split_at_checked(n as usize + 1)?;
        rest = tail;
        Some(b.iter().rev().fold(0u64, |i, b| (i << 8) | u64::from(*b)))
    };
    let ids = (
        number(byte >> 5)?,
        number((byte >> 2) & 7)?,
        number(byte & 3)?,
    );
    Some((ids, rest))
}

fn bounded(home: &Dir, path: &Path, budget: &mut usize) -> Result<Vec<u8>> {
    let limit = (*budget).min(MAX_BYTES);
    let (buf, whole) = bytes(home, path, limit).inspect_err(|&err| {
        log::warn!(
            "[DoubaoHistory] store read failed file={:?} limit={limit}: {err}",
            path.file_name()
        );
    })?;
    if !whole {
        log::warn!(
            "[DoubaoHistory] store file exceeded limit file={:?} size={} limit={limit}",
            path.file_name(),
            buf.len()
        );
        return Err("sessionHistory.limit");
    }
    *budget = budget
        .checked_sub(buf.len().max(1))
        .ok_or_else(|| {
            log::warn!(
                "[DoubaoHistory] store budget exhausted file={:?} size={}",
                path.file_name(),
                buf.len()
            );
            "sessionHistory.limit"
        })?;
    Ok(buf)
}

pub(super) fn current(
    home: &Dir,
    folder: &Path,
    budget: &mut usize,
) -> Result<Vec<(u64, Vec<u8>)>> {
    let current = folder.join("CURRENT");
    let binding = bounded(home, &current, &mut 128)?;
    let manifest = std::str::from_utf8(&binding).map_err(|_| STALE)?.trim_end();
    if !manifest.strip_prefix("MANIFEST-").is_some_and(decimal) {
        return Err(STALE);
    }
    let manifest_path = folder.join(manifest);
    let raw = bounded(home, &manifest_path, budget)?;
    let mut version = Manifest::default();
    log_records(&raw, |record| version.edit(record))?;
    // Chromium can recover its first journal from a manifest with log number zero.
    let log_number = version.log.ok_or(STALE)?;
    let mut live = BTreeMap::<Vec<u8>, (u64, Option<Vec<u8>>)>::new();
    let mut put = |key: &[u8], seq: u64, value: Option<&[u8]>| -> Result<()> {
        if live.len() >= MAX_RECORDS {
            return Err("sessionHistory.limit");
        }
        if live.get(key).is_none_or(|(old, _)| seq > *old) {
            live.insert(key.to_vec(), (seq, value.map(<[u8]>::to_vec)));
        }
        Ok(())
    };
    for id in version.tables {
        let data = bounded(home, &folder.join(format!("{id:06}.ldb")), budget)?;
        for Record {
            key,
            seq,
            value,
            deleted,
            ..
        } in leveldb_core::parse_table_bytes(&data, folder).map_err(|_| STALE)?
        {
            put(&key, seq, (!deleted).then_some(value.as_slice()))?;
        }
    }
    let mut logs = Vec::new();
    for (i, item) in home.read_dir(folder).map_err(|_| STALE)?.enumerate() {
        if i >= MAX_VISITS {
            return Err("sessionHistory.limit");
        }
        let item = item.map_err(|_| STALE)?;
        if let Some(id) = item
            .file_name()
            .to_str()
            .and_then(|s| s.strip_suffix(".log"))
            .filter(|s| decimal(s))
            .and_then(|s| s.parse::<u64>().ok())
        {
            if id >= log_number || id == version.previous_log {
                logs.push(PathBuf::from(item.file_name()));
            }
        }
    }
    for log in logs {
        let raw = bounded(home, &folder.join(log), budget)?;
        log_records(&raw, |batch| {
            let (header, mut input) = batch.split_at_checked(12).ok_or(STALE)?;
            let first = u64::from_le_bytes(header[..8].try_into().map_err(|_| STALE)?);
            let count = u32::from_le_bytes(header[8..].try_into().map_err(|_| STALE)?);
            for i in 0..count {
                let (&kind, rest) = input.split_first().ok_or(STALE)?;
                input = rest;
                let key = slice(&mut input)?;
                let value = match kind {
                    0 => None,
                    1 => Some(slice(&mut input)?),
                    _ => return Err(STALE),
                };
                put(key, first.checked_add(i.into()).ok_or(STALE)?, value)?;
            }
            if input.is_empty() {
                Ok(())
            } else {
                Err(STALE)
            }
        })?;
    }
    if bounded(home, &current, &mut 128)? != binding
        || bounded(home, &manifest_path, budget)? != raw
    {
        return Err(STALE);
    }
    let expected: Vec<_> = "conversationListDataSnapshots"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    let mut stores = BTreeSet::new();
    for (key, (_, v)) in &live {
        if v.as_ref() != Some(&expected) {
            continue;
        }
        if let Some(((db, 0, 0), [50, tail @ ..])) = prefix(key) {
            let mut data = tail;
            let os = varint(&mut data)?;
            if data == [0] {
                stores.insert((db, os));
            }
        }
    }
    // Account switches can leave multiple Chromium databases in the same profile.
    // Select a single snapshot store by its latest live record, not by database ID.
    // Keep catalog validation within that store and never fall back to an older account.
    let mut snapshots = BTreeMap::<_, Vec<_>>::new();
    for (key, (seq, value)) in live {
        let Some(((db, os, 1), _)) = prefix(&key) else {
            continue;
        };
        if let Some(value) = value.filter(|_| stores.contains(&(db, os))) {
            snapshots.entry((db, os)).or_default().push((seq, value));
        }
    }
    let store_count = snapshots.len();
    let selected = snapshots
        .into_iter()
        .max_by_key(|(_, rows)| rows.iter().map(|(seq, _)| *seq).max());
    if let Some(((db, os), ref rows)) = selected {
        let max_seq = rows.iter().map(|(seq, _)| *seq).max().unwrap_or(0);
        log::info!(
            "[DoubaoHistory] store selected db={db} os={os} rows={} max_seq={max_seq} total_stores={store_count}",
            rows.len()
        );
    } else {
        log::warn!(
            "[DoubaoHistory] store found no conversationListDataSnapshots rows (matching_stores={})",
            stores.len()
        );
    }
    Ok(selected.map(|(_, rows)| rows).unwrap_or_default())
}

pub(super) fn payload(
    mut raw: &[u8],
) -> Result<(v8_valueserializer::Value, v8_valueserializer::Heap)> {
    varint(&mut raw)?;
    let inflated;
    let mut raw = if let Some(block) = raw.strip_prefix(&[255, 17, 2]) {
        let inflated_len = snap::raw::decompress_len(block).map_err(|err| {
            log::warn!("[DoubaoHistory] store snappy decompress_len failed: {err}");
            UNSUPPORTED
        })?;
        if inflated_len > 2 << 20 {
            log::warn!("[DoubaoHistory] store payload exceeded 2MiB inflated_len={inflated_len}");
            return Err("sessionHistory.limit");
        }
        inflated = snap::raw::Decoder::new()
            .decompress_vec(block)
            .map_err(|err| {
                log::warn!("[DoubaoHistory] store snappy decompress failed: {err}");
                UNSUPPORTED
            })?;
        inflated.as_slice()
    } else {
        raw
    };
    if raw.len() > 2 << 20 || raw.first() != Some(&255) {
        log::warn!(
            "[DoubaoHistory] store payload invalid header len={} first={:?}",
            raw.len(),
            raw.first()
        );
        return Err(UNSUPPORTED);
    }
    raw = &raw[1..];
    let version = varint(&mut raw)?;
    if version >= 21 {
        let (trailer, rest) = raw.split_at_checked(13).ok_or(UNSUPPORTED)?;
        if trailer[0] != 254 {
            log::warn!(
                "[DoubaoHistory] store payload invalid v{version} trailer={}",
                trailer[0]
            );
            return Err(UNSUPPORTED);
        }
        raw = rest;
    }
    v8_valueserializer::ValueDeserializer::default()
        .read(raw)
        .map_err(|err| {
            log::warn!("[DoubaoHistory] store v8 deserialize failed version={version}: {err:?}");
            UNSUPPORTED
        })
}
