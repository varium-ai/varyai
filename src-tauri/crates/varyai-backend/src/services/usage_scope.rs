//! Usage scope evidence is independent of billing source and conversation text.
use crate::error::AppError;
use http::HeaderMap;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct UsageScope {
    pub kind: &'static str,
    pub subagent: Option<String>,
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && !value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

impl UsageScope {
    pub fn request(agent: &str, headers: &HeaderMap, body: &Value) -> Option<Self> {
        for name in ["x-claude-code-agent-id", "x-openai-subagent"] {
            if let Some(value) = headers.get(name) {
                let value = value.to_str().ok()?.trim();
                if !valid_id(value) {
                    return None;
                }
                if name == "x-claude-code-agent-id" && matches!(agent, "claude" | "claude-desktop")
                {
                    return Some(Self {
                        kind: "subagent",
                        subagent: Some(value.into()),
                    });
                }
                if name == "x-openai-subagent" {
                    return Some(Self {
                        kind: if value == "subagent" {
                            "subagent"
                        } else {
                            "auxiliary"
                        },
                        subagent: None,
                    });
                }
            }
        }
        if headers
            .get("x-deepseek-harness-compact")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| {
                !matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "" | "0" | "false" | "off" | "no"
                )
            })
            || body["type"] == "compaction"
        {
            return Some(Self {
                kind: "auxiliary",
                subagent: None,
            });
        }
        Some(Self {
            kind: "main",
            subagent: None,
        })
    }

    pub fn native_claude(value: &Value, nested_agent: Option<&str>) -> Option<Self> {
        if matches!((value["agentId"].as_str(),nested_agent),(Some(a),Some(b)) if a!=b) {
            return None;
        }
        let id = value["agentId"].as_str().or(nested_agent);
        if let Some(id) = id {
            if !valid_id(id) {
                return None;
            }
            return Some(Self {
                kind: "subagent",
                subagent: Some(id.into()),
            });
        }
        Some(Self {
            kind: if value["isSidechain"] == true {
                "subagent"
            } else {
                "main"
            },
            subagent: None,
        })
    }
}

pub fn record(
    conn: &Connection,
    request: &str,
    app: &str,
    scope: &UsageScope,
) -> Result<(), AppError> {
    if !matches!(scope.kind, "main" | "subagent" | "auxiliary")
        || scope.subagent.as_deref().is_some_and(|id| !valid_id(id))
    {
        return Ok(());
    }
    let existing: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT kind,subagent_id FROM usage_request_scopes WHERE request_id=?1 AND app_type=?2",
            params![request, app],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((kind, id)) = existing {
        if kind == "unclassified" {
            return Ok(());
        }
        // Explicit child/auxiliary evidence refines a plain request in either order.
        if scope.kind == "main" && kind != "main" {
            return Ok(());
        }
        let conflict = (kind != "main" && kind != scope.kind)
            || matches!((&id,&scope.subagent),(Some(a),Some(b)) if a!=b);
        conn.execute("UPDATE usage_request_scopes SET kind=?3,subagent_id=?4 WHERE request_id=?1 AND app_type=?2",
            params![request,app,if conflict {"unclassified"} else {scope.kind},if conflict {None} else {id.or_else(||scope.subagent.clone())}])?;
    } else {
        conn.execute("INSERT INTO usage_request_scopes(request_id,app_type,kind,subagent_id) VALUES(?1,?2,?3,?4)",params![request,app,scope.kind,scope.subagent])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scopes_preserve_agent_identity_and_never_guess_conflicting_evidence() {
        let db = crate::database::Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        for agent in crate::session_manager::access::Agent::ALL {
            let app = agent.gateway_id();
            let mut headers = HeaderMap::new();
            let scope = UsageScope::request(app, &headers, &Value::Null).unwrap();
            assert_eq!(scope.kind, "main");
            headers.insert("x-openai-subagent", "thread_title".parse().unwrap());
            assert_eq!(
                UsageScope::request(app, &headers, &Value::Null)
                    .unwrap()
                    .kind,
                "auxiliary"
            );
            headers.insert("x-openai-subagent", "subagent".parse().unwrap());
            let child = UsageScope::request(app, &headers, &Value::Null).unwrap();
            assert_eq!(child.kind, "subagent");
            record(&conn, "fixture", app, &child).unwrap();
            record(&conn, "fixture", app, &child).unwrap();
            record(
                &conn,
                "fixture",
                app,
                &UsageScope {
                    kind: "auxiliary",
                    subagent: None,
                },
            )
            .unwrap();
            record(&conn, "fixture", app, &child).unwrap();
            let kind:String=conn.query_row("SELECT kind FROM usage_request_scopes WHERE request_id='fixture' AND app_type=?1",[app],|r|r.get(0)).unwrap();
            assert_eq!(kind, "unclassified");
        }
        let mut headers = HeaderMap::new();
        headers.insert("x-claude-code-agent-id", "fixture-agent".parse().unwrap());
        for app in ["claude", "claude-desktop"] {
            assert_eq!(
                UsageScope::request(app, &headers, &Value::Null)
                    .unwrap()
                    .subagent
                    .as_deref(),
                Some("fixture-agent")
            );
        }
        headers.insert("x-claude-code-agent-id", "bad agent".parse().unwrap());
        assert!(UsageScope::request("claude", &headers, &Value::Null).is_none());
    }

    #[test]
    fn scope_refinement_is_order_independent_and_pruning_removes_child_identity() {
        let db = crate::database::Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        for request in ["first", "second"] {
            conn.execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,latency_ms,status_code,created_at) VALUES(?1,'fixture','claude','fixture',0,200,1)",[request]).unwrap();
        }
        let main = UsageScope {
            kind: "main",
            subagent: None,
        };
        let child = UsageScope {
            kind: "subagent",
            subagent: Some("fixture-agent".into()),
        };
        for (request, scopes) in [("first", [&main, &child]), ("second", [&child, &main])] {
            for scope in scopes {
                record(&conn, request, "claude", scope).unwrap();
            }
            let kind: String = conn
                .query_row(
                    "SELECT kind FROM usage_request_scopes WHERE request_id=?1",
                    [request],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(kind, "subagent");
        }
        conn.execute("DELETE FROM proxy_request_logs", []).unwrap();
        let count: u32 = conn
            .query_row("SELECT COUNT(*) FROM usage_request_scopes", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }
}
