//! SVG sanitizer for isolated assistant previews, including Claude Desktop widgets.
//!
//! Only standalone `<svg>...</svg>` documents are accepted. Output is emitted as
//! `data:image/svg+xml;base64,...` and rendered strictly inside `<img>`, where browsers
//! disable scripts, DOM access, and external fetches. Declarative SMIL animations
//! (`animate`, `animateTransform`, `animateMotion`) are allowed for safe visual attributes.

use base64::{engine::general_purpose::STANDARD, Engine};

const MAX_SVG_BYTES: usize = 512 * 1024;
const MAX_SVG_DATA_LEN: usize = 6 * 1024 * 1024;
const SVG_DATA_PREFIX: &str = "data:image/svg+xml;base64,";

const DROPPED_ELEMENTS: &[&str] = &[
    "script",
    "foreignobject",
    "iframe",
    "object",
    "embed",
    "audio",
    "video",
    "link",
    "meta",
    "base",
    "set",
    "image",
    "feimage",
];

const ANIMATION_ELEMENTS: &[&str] = &["animate", "animatetransform", "animatemotion"];

const URL_ATTRIBUTES: &[&str] = &[
    "href",
    "xlink:href",
    "src",
    "action",
    "formaction",
    "poster",
];

pub(super) fn sanitize_visualize_svg(raw: &str) -> Option<String> {
    let clean = sanitize_svg_str(raw)?;
    let encoded = format!("{SVG_DATA_PREFIX}{}", STANDARD.encode(clean.as_bytes()));
    (encoded.len() <= MAX_SVG_DATA_LEN).then_some(encoded)
}

/// A visualization may put a heading before the drawing and controls after it.
/// Only the SVG goes through to the image renderer. Never search arbitrary HTML
/// for drawings inside scripts, templates or hidden containers.
pub(super) fn claude_widget_svg(raw: &str) -> Option<String> {
    if raw.len() > MAX_SVG_BYTES {
        return None;
    }
    let drawing = strip_widget_label(raw.trim(), "h2")?;
    let Some(end) = drawing.rfind("</svg>") else {
        return sanitize_visualize_svg(drawing);
    };
    let (svg, tail) = drawing.split_at(end + "</svg>".len());
    let tail = strip_widget_label(tail.trim(), "button")?;
    if !tail.is_empty() {
        let (_, rest) = tail.strip_prefix("<script>")?.split_once("</script>")?;
        if !rest.is_empty() {
            return None;
        }
    }
    sanitize_visualize_svg(svg)
}

fn strip_widget_label<'a>(raw: &'a str, tag: &str) -> Option<&'a str> {
    if !raw.starts_with(&format!("<{tag}")) {
        return Some(raw);
    }
    let end = find_tag_end(raw.as_bytes(), 1)?;
    if split_tag_name(&raw[1..end])?.0 != tag {
        return None;
    }
    let (label, rest) = raw[end + 1..].split_once(&format!("</{tag}>"))?;
    (!label.contains('<')).then_some(rest.trim_start())
}

/// Never trust a data URL's declared SVG MIME type. Decode and sanitize it
/// before it can reach an assistant preview, even for native image blocks.
pub(super) fn sanitize_data_url(url: &str) -> Option<String> {
    if url.len() > MAX_SVG_DATA_LEN {
        return None;
    }
    let (header, payload) = url.split_once(',')?;
    let decoded = match header {
        "data:image/svg+xml;base64" => String::from_utf8(STANDARD.decode(payload).ok()?).ok()?,
        "data:image/svg+xml" | "data:image/svg+xml;utf8" | "data:image/svg+xml;charset=utf-8" => {
            percent_encoding::percent_decode_str(payload)
                .decode_utf8()
                .ok()?
                .into_owned()
        }
        _ => return None,
    };
    sanitize_visualize_svg(&decoded)
}

pub(super) fn valid_svg_data_url(url: &str) -> bool {
    let Some(data) = url.strip_prefix(SVG_DATA_PREFIX) else {
        return false;
    };
    if data.is_empty() || data.len() > MAX_SVG_DATA_LEN {
        return false;
    }
    let Ok(bytes) = STANDARD.decode(data) else {
        return false;
    };
    let Ok(decoded) = std::str::from_utf8(&bytes) else {
        return false;
    };
    sanitize_svg_str(decoded).is_some_and(|clean| clean == decoded)
}

fn sanitize_svg_str(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches('\u{feff}').trim_start();
    if trimmed.is_empty() || trimmed.len() > MAX_SVG_BYTES {
        return None;
    }
    // A standalone file can carry an XML declaration, unlike an inline widget.
    // Do not accept a DTD, stylesheet or any other prologue.
    let trimmed = if trimmed.starts_with("<?xml ") {
        trimmed.split_once("?>")?.1.trim_start()
    } else {
        trimmed
    };
    let lower = trimmed.to_ascii_lowercase();
    if !starts_with_svg_open(&lower) || !lower.ends_with("</svg>") {
        return None;
    }

    let bytes = trimmed.as_bytes();
    let mut i = 0;
    let mut out = String::with_capacity(trimmed.len());
    let mut stack: Vec<String> = Vec::new();
    let mut skip_stack: Vec<String> = Vec::new();
    let mut in_style = false;
    let mut seen_root = false;
    let mut root_closed = false;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if bytes[i..].starts_with(b"<!--") {
                let end = find_bytes(bytes, i + 4, b"-->")?;
                i = end + 3;
                continue;
            }
            if bytes[i..].starts_with(b"<![CDATA[") {
                let end = find_bytes(bytes, i + 9, b"]]>")?;
                let inner = std::str::from_utf8(&bytes[i + 9..end]).ok()?;
                if skip_stack.is_empty() && in_style {
                    out.push_str(&sanitize_css(inner));
                }
                i = end + 3;
                continue;
            }
            if bytes[i..].starts_with(b"<!") || bytes[i..].starts_with(b"<?") {
                let end = find_tag_end(bytes, i + 2)?;
                i = end + 1;
                continue;
            }
            if root_closed {
                return None;
            }
            let end = find_tag_end(bytes, i + 1)?;
            let raw_tag = std::str::from_utf8(&bytes[i + 1..end]).ok()?;
            i = end + 1;

            if let Some(rest) = raw_tag.strip_prefix('/') {
                let name = rest.trim().to_ascii_lowercase();
                if name.is_empty() {
                    return None;
                }
                if let Some(top) = skip_stack.last() {
                    if top == &name {
                        skip_stack.pop();
                    }
                    continue;
                }
                if name == "style" {
                    in_style = false;
                }
                let popped = stack.pop()?;
                if popped != name {
                    return None;
                }
                out.push_str("</");
                out.push_str(rest.trim());
                out.push('>');
                if stack.is_empty() {
                    root_closed = true;
                }
                continue;
            }

            let self_closing = raw_tag.trim_end().ends_with('/');
            let body = if self_closing {
                raw_tag
                    .trim_end()
                    .strip_suffix('/')
                    .unwrap_or(raw_tag)
                    .trim_end()
            } else {
                raw_tag
            };
            let (name, attr_str) = split_tag_name(body)?;
            let lname = name.to_ascii_lowercase();
            let local = lname.rsplit(':').next().unwrap_or(&lname);

            if !seen_root {
                if lname != "svg" || self_closing {
                    return None;
                }
                seen_root = true;
            }

            if !skip_stack.is_empty() {
                if !self_closing && local == skip_stack.last().map(String::as_str).unwrap_or("") {
                    skip_stack.push(local.to_owned());
                }
                continue;
            }
            if DROPPED_ELEMENTS.contains(&local) {
                if !self_closing {
                    skip_stack.push(local.to_owned());
                }
                continue;
            }

            let is_root = stack.is_empty() && lname == "svg";
            let mut attrs = sanitize_attributes(attr_str, is_root)?;
            if is_root
                && (trimmed.contains("xlink:") || attrs.iter().any(|(k, _)| k == "xmlns:xlink"))
            {
                attrs.retain(|(k, _)| k != "xmlns:xlink");
                attrs.push(("xmlns:xlink".into(), "http://www.w3.org/1999/xlink".into()));
            }
            if ANIMATION_ELEMENTS.contains(&local) && has_unsafe_animation_target(&attrs) {
                if !self_closing {
                    skip_stack.push(local.to_owned());
                }
                continue;
            }
            out.push('<');
            out.push_str(name);
            for (k, v) in attrs {
                out.push(' ');
                out.push_str(&k);
                out.push_str("=\"");
                out.push_str(&escape_attr(&v));
                out.push('"');
            }
            if self_closing {
                out.push_str("/>");
            } else {
                out.push('>');
                if local == "style" {
                    in_style = true;
                }
                stack.push(lname);
            }
        } else {
            let next_lt = bytes[i..]
                .iter()
                .position(|&b| b == b'<')
                .map_or(bytes.len(), |offset| i + offset);
            let text = std::str::from_utf8(&bytes[i..next_lt]).ok()?;
            i = next_lt;
            if !skip_stack.is_empty() {
                continue;
            }
            if stack.is_empty() {
                if !text.trim().is_empty() {
                    return None;
                }
                continue;
            }
            if in_style {
                out.push_str(&sanitize_css(text));
            } else {
                out.push_str(text);
            }
        }
    }

    if !seen_root || !root_closed || !stack.is_empty() || !skip_stack.is_empty() {
        return None;
    }
    if out.len() > MAX_SVG_BYTES {
        return None;
    }
    let out_lower = out.to_ascii_lowercase();
    if !starts_with_svg_open(&out_lower)
        || !out_lower.ends_with("</svg>")
        || out_lower.contains("<script")
        || out_lower.contains("<foreignobject")
        || out_lower.contains("javascript:")
        || out_lower.contains("vbscript:")
    {
        return None;
    }
    Some(out)
}

fn starts_with_svg_open(lower: &str) -> bool {
    lower.strip_prefix("<svg").is_some_and(|rest| {
        rest.chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_whitespace() || ch == '>' || ch == '/')
    })
}

fn find_bytes(haystack: &[u8], start: usize, needle: &[u8]) -> Option<usize> {
    haystack
        .get(start..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|offset| start + offset)
}

fn find_tag_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn split_tag_name(body: &str) -> Option<(&str, &str)> {
    let body = body.trim_start();
    let end = body
        .find(|ch: char| ch.is_ascii_whitespace())
        .unwrap_or(body.len());
    let name = &body[..end];
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
    {
        return None;
    }
    Some((name, &body[end..]))
}

fn parse_viewbox_size(value: &str) -> Option<(String, String)> {
    let nums: Vec<&str> = value
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
    if nums.len() != 4 {
        return None;
    }
    let w = nums[2].parse::<f64>().ok()?;
    let h = nums[3].parse::<f64>().ok()?;
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return None;
    }
    Some((nums[2].to_owned(), nums[3].to_owned()))
}

fn sanitize_attributes(input: &str, is_root: bool) -> Option<Vec<(String, String)>> {
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut viewbox_size: Option<(String, String)> = None;
    let mut has_width_pct = false;
    let mut has_height = false;

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let name = std::str::from_utf8(&bytes[name_start..i]).ok()?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.'))
        {
            return None;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let value = if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
            let quote = bytes[i];
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            if i >= bytes.len() {
                return None;
            }
            let val = std::str::from_utf8(&bytes[start..i]).ok()?;
            i += 1;
            val
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            std::str::from_utf8(&bytes[start..i]).ok()?
        };

        let lname = name.to_ascii_lowercase();
        if lname.starts_with("on") || lname == "srcdoc" {
            continue;
        }
        let v_trimmed = value.trim();
        let v_lower = v_trimmed.to_ascii_lowercase();
        if URL_ATTRIBUTES.contains(&lname.as_str()) && !v_trimmed.starts_with('#') {
            continue;
        }
        if v_lower.contains("javascript:") || v_lower.contains("vbscript:") {
            continue;
        }
        let clean_value = if lname == "style" {
            let css = sanitize_css(value);
            if css.trim().is_empty() {
                continue;
            }
            css
        } else if has_unsafe_css_url(&v_lower) {
            continue;
        } else {
            value.to_owned()
        };

        if is_root {
            if lname == "viewbox" {
                viewbox_size = parse_viewbox_size(v_trimmed);
            } else if lname == "width" && v_trimmed.ends_with('%') {
                has_width_pct = true;
            } else if lname == "height" {
                has_height = true;
            }
        }
        attrs.push((name.to_owned(), clean_value));
    }

    // Give `width="100%"` SVGs explicit intrinsic dimensions from viewBox so <img> never collapses.
    if is_root && has_width_pct {
        if let Some((w, h)) = viewbox_size {
            for (k, v) in &mut attrs {
                if k.eq_ignore_ascii_case("width") {
                    *v = w.clone();
                }
            }
            if !has_height {
                attrs.push(("height".into(), h));
            }
        }
    }
    // Fragments often omit the namespace expected by standalone SVG images.
    if is_root {
        attrs.retain(|(key, _)| key != "xmlns");
        attrs.push(("xmlns".into(), "http://www.w3.org/2000/svg".into()));
    }
    Some(attrs)
}

fn has_unsafe_animation_target(attrs: &[(String, String)]) -> bool {
    attrs.iter().any(|(name, value)| {
        if !name.eq_ignore_ascii_case("attributeName") {
            return false;
        }
        let target = value.trim().to_ascii_lowercase();
        let local = target.rsplit(':').next().unwrap_or(&target);
        local.starts_with("on")
            || matches!(
                local,
                "href" | "src" | "srcdoc" | "style" | "action" | "formaction" | "poster"
            )
    })
}

fn sanitize_css(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    if !lower.contains("url(")
        && !lower.contains("@import")
        && !lower.contains("expression(")
        && !lower.contains("javascript:")
        && !lower.contains("vbscript:")
    {
        return input.to_owned();
    }
    input
        .split(';')
        .filter(|decl| {
            let d = decl.trim().to_ascii_lowercase();
            !d.is_empty()
                && !d.contains("@import")
                && !d.contains("expression(")
                && !d.contains("javascript:")
                && !d.contains("vbscript:")
                && !has_unsafe_css_url(&d)
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn has_unsafe_css_url(lower: &str) -> bool {
    let mut rest = lower;
    while let Some(pos) = rest.find("url(") {
        let after = &rest[pos + 4..];
        let Some(end) = after.find(')') else {
            return true;
        };
        let target = after[..end]
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .trim();
        if !target.starts_with('#') {
            return true;
        }
        rest = &after[end + 1..];
    }
    false
}

fn escape_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(data_url: &str) -> String {
        let data = data_url
            .strip_prefix(SVG_DATA_PREFIX)
            .expect("svg data url prefix");
        String::from_utf8(STANDARD.decode(data).expect("valid base64")).expect("valid utf8")
    }

    #[test]
    fn keeps_safe_svg_and_normalizes_percentage_width_from_viewbox() {
        let input = r##"<svg width="100%" viewBox="0 0 680 520" xmlns="http://www.w3.org/2000/svg"><defs><linearGradient id="sky"><stop offset="0%" stop-color="#87ceeb"/></linearGradient></defs><rect width="680" height="520" fill="url(#sky)"/></svg>"##;
        let url = sanitize_visualize_svg(input).expect("safe svg");
        assert!(valid_svg_data_url(&url));
        let clean = decode(&url);
        assert!(clean.contains(r##"width="680""##));
        assert!(clean.contains(r##"height="520""##));
        assert!(clean.contains(r##"fill="url(#sky)""##));
    }

    #[test]
    fn visual_results_local_xlink_has_a_stable_namespace() {
        let raw = r##"<svg><g id="wheel"/><use xlink:href="#wheel"/></svg>"##;
        let url = sanitize_visualize_svg(raw).unwrap();
        assert!(valid_svg_data_url(&url));
        assert!(decode(&url).contains(r#"xmlns:xlink="http://www.w3.org/1999/xlink""#));
    }

    #[test]
    fn strips_scripts_foreign_object_handlers_and_external_links() {
        let input = r##"<svg viewBox="0 0 100 100" onload="alert(1)"><script>alert(1)</script><foreignObject><div>html</div></foreignObject><image href="https://evil.invalid/x.png"/><a xlink:href="https://evil.invalid" href="#local"><circle cx="50" cy="50" r="10" onclick="evil()" fill="url(https://evil.invalid/g#a)" style="fill:red;background:url(https://evil.invalid/bg.png)"/></a><style>@import url(https://evil.invalid/a.css); .a { fill: url(#grad); }</style></svg>"##;
        let url = sanitize_visualize_svg(input).expect("sanitized svg");
        assert!(valid_svg_data_url(&url));
        let clean = decode(&url);
        for banned in [
            "<script",
            "alert(1)",
            "foreignObject",
            "onload",
            "onclick",
            "evil.invalid",
            "@import",
            "<image",
        ] {
            assert!(!clean.contains(banned), "unexpected `{banned}` in {clean}");
        }
        assert!(clean.contains(r##"href="#local""##));
        assert!(clean.contains(r##"style="fill:red""##));
        assert!(clean.contains("fill: url(#grad)"));
    }

    #[test]
    fn visual_results_widget_rejects_ambiguous_or_hidden_drawings() {
        for raw in [
            "<script>const x = '<svg></svg>';</script>",
            "<template><svg></svg></template>",
            "<h2>Title</h2><svg></svg><svg></svg>",
            "<h2>Title</h2><svg><g></svg><button>Pause</button>",
            "<div hidden><svg></svg></div>",
            "<svg></svg><script></script><svg></svg><script></script>",
        ] {
            assert!(claude_widget_svg(raw).is_none());
        }
        let oversized = format!("{}<svg></svg>", " ".repeat(MAX_SVG_BYTES));
        assert!(claude_widget_svg(&oversized).is_none());
        assert!(sanitize_visualize_svg("<h2>Title</h2><svg></svg>").is_none());
    }

    #[test]
    fn rejects_non_svg_widgets_and_malformed_markup() {
        assert!(sanitize_visualize_svg("<div>not an svg</div>").is_none());
        assert!(sanitize_visualize_svg("<svg><script>alert(1)</script>").is_none());
        assert!(sanitize_visualize_svg("<svg></g></svg>").is_none());
        assert!(!valid_svg_data_url("data:image/svg+xml;utf8,<svg></svg>"));
        let unsafe_encoded = format!(
            "{SVG_DATA_PREFIX}{}",
            STANDARD.encode("<svg><script>alert(1)</script></svg>")
        );
        assert!(!valid_svg_data_url(&unsafe_encoded));
    }

    #[test]
    fn preserves_safe_smil_animations_and_drops_unsafe_animation_targets() {
        let input = r##"<svg viewBox="0 0 100 100"><g><animateTransform attributeName="transform" type="rotate" from="0 50 50" to="360 50 50" dur="2s" repeatCount="indefinite"/><circle cx="50" cy="50" r="10"><animate attributeName="opacity" values="1;0.5;1" dur="1s" repeatCount="indefinite"/><animate attributeName="href" values="https://evil.invalid"/><animate attributeName="onclick" values="alert(1)"/></circle></g></svg>"##;
        let url = sanitize_visualize_svg(input).expect("animated svg");
        assert!(valid_svg_data_url(&url));
        let clean = decode(&url);
        assert!(clean.contains("<animateTransform"));
        assert!(clean.contains(r##"attributeName="opacity""##));
        assert!(!clean.contains("evil.invalid"));
        assert!(!clean.contains("onclick"));
        assert!(!clean.contains("alert(1)"));
    }
}
