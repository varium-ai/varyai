//! Request accounting metadata on the upstream Chat stream while preserving the client stream.
use bytes::{Bytes, BytesMut};
use serde_json::{value::RawValue, Value};
use std::collections::BTreeMap;

type Fields<'a> = BTreeMap<String, &'a RawValue>;

pub(super) struct RequestOption {
    added_object: bool,
}

impl RequestOption {
    pub(super) fn insert(payload: &[u8]) -> Option<(Vec<u8>, Self)> {
        let mut body: Fields<'_> = serde_json::from_slice(payload).ok()?;
        if body.get("stream")?.get() != "true" {
            return None;
        }
        let mut options = match body.get("stream_options") {
            Some(raw) => serde_json::from_str::<Fields<'_>>(raw.get()).ok()?,
            None => BTreeMap::new(),
        };
        if options.contains_key("include_usage") {
            return None;
        }
        let added_object = !body.contains_key("stream_options");
        options.insert("include_usage".into(), serde_json::from_str("true").ok()?);
        let encoded = serde_json::to_string(&options).ok()?;
        body.insert(
            "stream_options".into(),
            serde_json::from_str(&encoded).ok()?,
        );
        Some((serde_json::to_vec(&body).ok()?, Self { added_object }))
    }

    pub(super) fn retry(&self, payload: &[u8], status: u16, error: &[u8]) -> Option<Vec<u8>> {
        if !matches!(status, 400 | 422) {
            return None;
        }
        let error: Value = serde_json::from_slice(error).ok()?;
        let error = error.get("error")?;
        if !matches!(
            error["param"].as_str(),
            Some("stream_options" | "stream_options.include_usage" | "include_usage")
        ) || !matches!(
            error["code"].as_str(),
            Some("unsupported_parameter" | "unknown_parameter" | "unrecognized_parameter")
        ) {
            return None;
        }
        let mut body: Fields<'_> = serde_json::from_slice(payload).ok()?;
        if self.added_object {
            body.remove("stream_options")?;
            return serde_json::to_vec(&body).ok();
        }
        let mut options: Fields<'_> =
            serde_json::from_str(body.get("stream_options")?.get()).ok()?;
        options.remove("include_usage")?;
        let encoded = serde_json::to_string(&options).ok()?;
        body.insert(
            "stream_options".into(),
            serde_json::from_str(&encoded).ok()?,
        );
        serde_json::to_vec(&body).ok()
    }
}

// Buffer at most one small frame to distinguish synthetic usage-only frames
// from reply frames. Preserve raw bytes and bypass filtering on oversized input.
const MAX_FRAME_BYTES: usize = 1024 * 1024;

#[derive(Default)]
pub(super) struct ClientStream {
    pending: BytesMut,
    line_start: usize,
    passthrough: bool,
}

impl ClientStream {
    pub(super) fn push(&mut self, mut bytes: Bytes) -> Vec<Bytes> {
        if self.passthrough {
            return vec![bytes];
        }
        let mut ready = Vec::new();
        while !bytes.is_empty() {
            let allowance = MAX_FRAME_BYTES - self.pending.len();
            let take = bytes[..allowance.min(bytes.len())]
                .iter()
                .position(|&byte| byte == b'\n')
                .map_or(allowance.min(bytes.len()), |pos| pos + 1);
            if take == 0 {
                self.passthrough = true;
                ready.extend(self.finish());
                ready.push(bytes);
                break;
            }
            let part = bytes.split_to(take);
            self.pending.extend_from_slice(&part);
            if part.last() != Some(&b'\n') {
                continue;
            }
            let len = self.pending.len();
            if matches!(&self.pending[self.line_start..], b"\n" | b"\r\n") {
                let frame = self.pending.split().freeze();
                if !usage_only(&frame) {
                    ready.push(frame);
                }
                self.line_start = 0;
            } else {
                self.line_start = len;
            }
        }
        ready
    }

    pub(super) fn finish(&mut self) -> Option<Bytes> {
        (!self.pending.is_empty()).then(|| self.pending.split().freeze())
    }
}

fn usage_only(frame: &[u8]) -> bool {
    let Ok(frame) = std::str::from_utf8(frame) else {
        return false;
    };
    let mut data = String::new();
    for line in frame.lines() {
        if let Some(value) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(value.strip_prefix(' ').unwrap_or(value));
        } else if !line.is_empty() {
            // Leave comments and events with explicit IDs or types intact.
            return false;
        }
    }
    serde_json::from_str::<Value>(&data).is_ok_and(|value| {
        value["choices"].as_array().is_some_and(Vec::is_empty)
            && value["usage"].is_object()
            && value.get("error").is_none()
    })
}
