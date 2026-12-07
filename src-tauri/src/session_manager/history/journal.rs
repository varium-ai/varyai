//! Incremental, revision-bound reads of a native JSONL file.
use super::*;
use serde_json::Value;
use std::io::{BufRead, BufReader};

pub(super) struct Journal {
    reader: BufReader<Box<dyn Read>>,
    file: cap_std::fs::File,
    packed: bool,
    hash: Sha256,
    line: Vec<u8>,
    size: usize,
    expected: u64,
    modified: cap_std::time::SystemTime,
    terminated: bool,
    eof: bool,
}

impl Journal {
    pub fn open(file: cap_std::fs::File, path: &Path) -> Result<Self> {
        let meta = file.metadata().map_err(|_| STALE)?;
        if !meta.is_file() {
            return Err(STALE);
        }
        let expected = meta.len();
        let packed = compression::packed(path);
        let mut reader = compression::reader(file.try_clone().map_err(|_| STALE)?, path, expected)?;
        if packed {
            reader = Box::new(reader.take(compression::MAX_STREAM + 1));
        }
        Ok(Self {
            reader: BufReader::with_capacity(64 * 1024, reader),
            file,
            packed,
            hash: Sha256::new(),
            line: Vec::new(),
            size: 0,
            expected,
            modified: meta.modified().map_err(|_| STALE)?,
            terminated: true,
            eof: false,
        })
    }
    pub fn finish(self) -> Result<(String, usize, bool, u64)> {
        let after = self.file.metadata().map_err(|_| STALE)?;
        if self.packed && after.len() != self.expected {
            return Err(STALE);
        }
        if after.len() < self.expected
            || (after.len() == self.expected
                && after.modified().map_err(|_| STALE)? != self.modified)
        {
            return Err(STALE);
        }
        Ok((
            format!("{:x}", self.hash.finalize()),
            self.size,
            self.terminated
                && if self.packed {
                    self.eof && (self.size as u64) <= compression::MAX_STREAM
                } else {
                    self.size as u64 == self.expected
                },
            if self.packed {
                self.size as u64
            } else {
                after.len()
            },
        ))
    }
}

impl Iterator for Journal {
    type Item = Result<Option<Value>>;
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            self.line.clear();
            let mut oversized = false;
            loop {
                let buf = match self.reader.fill_buf() {
                    Ok(buf) => buf,
                    Err(_) => return Some(Err(FAILED)),
                };
                if buf.is_empty() {
                    self.eof = true;
                    if self.packed && self.size as u64 > compression::MAX_STREAM {
                        return Some(Err(UNSUPPORTED));
                    }
                    if self.line.is_empty() && !oversized {
                        return None;
                    }
                    break;
                }
                let newline = buf.iter().position(|&b| b == b'\n');
                let n = newline.map_or(buf.len(), |i| i + 1);
                self.hash.update(&buf[..n]);
                self.size += n;
                oversized |= self.line.len().saturating_add(n) > MAX_BYTES;
                if !oversized {
                    self.line.extend_from_slice(&buf[..n]);
                }
                self.reader.consume(n);
                self.terminated = newline.is_some();
                if self.terminated {
                    break;
                }
            }
            if oversized {
                return Some(Ok(None));
            }
            if !self.line.iter().all(u8::is_ascii_whitespace) {
                return Some(Ok(serde_json::from_slice(&self.line).ok()));
            }
        }
    }
}

pub(super) fn require_record(record: Result<Option<Value>>) -> Result<Value> {
    record?.ok_or(UNSUPPORTED)
}
