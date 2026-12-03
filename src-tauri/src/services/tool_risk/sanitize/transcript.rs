//! Apply the audit detectors to whole entries without the command-summary display cap.
use super::{
    custom_summary_sensitive, quoted_end, redact_with_spans, MAX_SOURCE_BYTES, PATTERNS, REDACTED,
};
use crate::proxy::security::SecurityRuntimeConfig;
use regex::Regex;
use std::sync::LazyLock;

// Conversation text can contain JSON/YAML fields and camelCase assignments.
static FIELD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"(?i)(?:api[_-]?key|access[_-]?key|token|secret|password|passwd|pwd|"#,
        r#"passphrase|passcode|authorization|cookie)["']?[ \t]*(?:=>|[:=])[ \t]*"#,
    ))
    .ok()
});

pub(crate) fn redact_transcript_text(
    text: &str,
    policy: &SecurityRuntimeConfig,
) -> Option<(String, usize)> {
    if text.len() > MAX_SOURCE_BYTES {
        return None;
    }
    if custom_summary_sensitive(text, policy) {
        return Some((
            REDACTED.into(),
            usize::from(text != REDACTED && !text.is_empty()),
        ));
    }
    let mut spans = Vec::new();
    let safe = redact_with_spans(text, PATTERNS.as_ref()?, |range| spans.push(range));
    let mut count = spans.len();
    let mut output = String::new();
    let mut cursor = 0;
    for field in FIELD.as_ref()?.find_iter(&safe) {
        if field.start() < cursor {
            continue;
        }
        let start = field.end();
        let value = &safe[start..];
        let end = match value.bytes().next() {
            // An inline container or multiline scalar can extend to the end of the entry.
            Some(b'{' | b'[' | b'|' | b'>' | b'\r' | b'\n') => safe.len(),
            Some(quote @ (b'\'' | b'"')) => {
                let mut end = quoted_end(&safe, start + 1, quote).map_or(safe.len(), |i| i + 1);
                // YAML escapes single quotes by doubling them.
                while safe.as_bytes().get(end) == Some(&quote) {
                    end = quoted_end(&safe, end + 1, quote).map_or(safe.len(), |i| i + 1);
                }
                end
            }
            _ if value.starts_with(REDACTED) && field.as_str().trim_end().ends_with('=') => {
                continue
            }
            // Unquoted configuration values and headers can include spaces.
            _ => value.find(['\r', '\n']).map_or(safe.len(), |n| start + n),
        };
        // A field may contain values already masked by the first pass (e.g.
        // a quoted API key). Count the single replacement visible in the file.
        let first = spans.partition_point(|span| span.end <= start);
        let last = spans.partition_point(|span| span.start < end);
        let original = safe[start..end].trim().trim_matches(['\'', '"']);
        if last > first || (!original.is_empty() && original != REDACTED) {
            count = count - (last - first) + 1;
        }
        output.push_str(&safe[cursor..start]);
        output.push_str(REDACTED);
        cursor = end;
    }
    output.push_str(&safe[cursor..]);
    Some((output, count))
}
