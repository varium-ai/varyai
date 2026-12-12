//! Self-contained browser results for locally owned subscription callbacks.

pub(crate) fn response(success: bool, detail: &str, invalid_callback: bool) -> String {
    let title = if success {
        "You're signed in"
    } else {
        "Sign-in didn't finish"
    };
    let icon = if success { "&#10003;" } else { "&#215;" };
    let detail = detail
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;");
    let body = include_str!("subscription_login_page.html")
        .replace("{{title}}", title)
        .replace("{{icon}}", icon)
        .replace("{{detail}}", &detail);
    let status = if invalid_callback {
        "400 Bad Request"
    } else {
        "200 OK"
    };
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_are_html_without_external_resources_or_cached_credentials() {
        for success in [false, true] {
            let response = response(success, "ChatGPT sign-in: invalid_grant", false);
            assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
            assert!(response.contains("Content-Type: text/html; charset=utf-8\r\n"));
            assert!(response.contains("Cache-Control: no-store\r\n"));
            assert!(response.contains("Referrer-Policy: no-referrer\r\n"));
            assert!(response.contains("default-src 'none'"));
            assert!(response.contains("width=device-width"));
            assert!(response.contains("Vary AI</footer>"));
            assert!(response.contains(if success {
                "You're signed in"
            } else {
                "Sign-in didn't finish"
            }));
            assert!(!response.contains("<script"));
            assert!(!response.contains("https://"));
            let (headers, body) = response.split_once("\r\n\r\n").expect("HTTP response");
            assert!(headers.contains(&format!("Content-Length: {}", body.len())));
        }
    }

    #[test]
    fn invalid_callbacks_have_a_failure_page_and_details_are_escaped() {
        let response = response(false, "<img src=x>&\"'", true);
        assert!(response.starts_with("HTTP/1.1 400 Bad Request\r\n"));
        assert!(response.contains("&lt;img src=x&gt;&amp;&quot;&#39;"));
        assert!(!response.contains("<img"));
    }
}
