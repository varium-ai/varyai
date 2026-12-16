//! Convert only uniquely paired, completed native shell calls. All other records
//! retain the historical text produced by the reader.
use super::{native::field, Agent, Turn};
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;
use varyai_backend::session_manager::terminal::shell_escape;

#[derive(Clone, Debug, serde::Serialize)]
pub(super) struct Record {
    pub id: String,
    pub part: Option<Part>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub(super) enum Part {
    Call { command: String, workdir: String },
    Output { text: String, failed: bool },
}

pub(super) fn bounded(text: &str) -> String {
    const LIMIT: usize = 64 << 10;
    if text.len() <= LIMIT {
        return text.to_owned();
    }
    let mut end = LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} [truncated]", &text[..end])
}

fn call(command: &str, workdir: &str) -> Option<Part> {
    if command.trim().is_empty() || command.len() > 65536 {
        return None;
    }
    Some(Part::Call {
        command: command.into(),
        workdir: workdir.into(),
    })
}

pub(super) fn claude_call(block: &Value) -> Option<Part> {
    let args = &block["input"];
    if block["name"] != "Bash" || args["run_in_background"] == true {
        return None;
    }
    call(args["command"].as_str()?, "")
}

fn shell_line(argv: &Value) -> Option<String> {
    let args: Vec<_> = argv
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    if let [exe, "-lc" | "-c", script] = args.as_slice() {
        if matches!(
            exe.rsplit(['/', '\\']).next(),
            Some("bash" | "sh" | "zsh" | "bash.exe")
        ) {
            return Some((*script).into());
        }
    }
    Some(
        args.into_iter()
            .map(shell_escape)
            .collect::<Vec<_>>()
            .join(" "),
    )
}

pub(super) fn codex_call(p: &Value) -> Option<Part> {
    if matches!(
        field(p, "status"),
        "in_progress" | "incomplete" | "cancelled"
    ) || (!p["namespace"].is_null() && p["namespace"] != "functions")
    {
        return None;
    }
    if p["type"] == "local_shell_call" {
        let a = &p["action"];
        if !a["type"].is_null() && a["type"] != "exec" {
            return None;
        }
        return call(&shell_line(&a["command"])?, field(a, "working_directory"));
    }
    if p["type"] != "function_call" {
        return None;
    }
    let args: Value = serde_json::from_str(p["arguments"].as_str()?).ok()?;
    let dir = field(&args, "workdir");
    match field(p, "name") {
        "exec_command" => call(args["cmd"].as_str()?, dir),
        "shell_command" => call(args["command"].as_str()?, dir),
        "shell" | "container.exec" => call(&shell_line(&args["command"])?, dir),
        _ => None,
    }
}

fn output_text(body: &Value) -> Option<String> {
    let blocks;
    let text = if let Some(items) = body.as_array() {
        blocks = items
            .iter()
            .map(|b| match field(b, "type") {
                "text" | "input_text" | "output_text" => b["text"].as_str(),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?
            .join("\n");
        blocks.as_str()
    } else {
        body.as_str()
            .or_else(|| body["output"].as_str())
            .or_else(|| body["content"].as_str())?
    };
    Some(bounded(text))
}

pub(super) fn output(body: &Value, failed: bool) -> Option<Part> {
    Some(Part::Output {
        text: output_text(body)?,
        failed,
    })
}

pub(super) fn codex_output(body: &Value) -> Option<Part> {
    // Some rollout versions serialize the shell's output envelope into a string.
    let decoded = body
        .as_str()
        .filter(|s| s.starts_with('{'))
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .filter(|v| {
            v["output"].is_string()
                && (v.get("session_id").is_some()
                    || v["exit_code"].is_number()
                    || v["metadata"]["exit_code"].is_number())
        });
    let body = decoded.as_ref().unwrap_or(body);
    if !body["session_id"].is_null() {
        return None;
    }
    let exit = body["exit_code"]
        .as_i64()
        .or_else(|| body["metadata"]["exit_code"].as_i64());
    let text = output_text(body)?;
    let mut failed = body["success"] == false || exit.is_some_and(|n| n != 0);
    let header = text
        .lines()
        .take(8)
        .take_while(|l| *l != "Output:" && *l != "Final output:");
    for line in header {
        if line.starts_with("Process running with session ID ") {
            return None;
        }
        if let Some(code) = line
            .strip_prefix("Process exited with code ")
            .or_else(|| line.strip_prefix("Exit code: "))
        {
            failed |= code.parse::<i64>().is_ok_and(|n| n != 0);
        }
    }
    if let Some(text) = text.strip_prefix("[Shell command failed]\n") {
        return Some(Part::Output {
            text: bounded(text),
            failed: true,
        });
    }
    Some(Part::Output { text, failed })
}

pub(super) enum Item<'a> {
    Message(&'a Turn),
    Shell(Completed<'a>),
}

pub(super) struct Completed<'a> {
    pub(super) command: &'a str,
    pub(super) workdir: &'a str,
    pub(super) text: &'a str,
    pub(super) failed: bool,
    pub(super) at: &'a str,
    pub(super) finished: &'a str,
}

pub(super) fn ordered(turns: &[Turn]) -> impl Iterator<Item = Item<'_>> {
    let mut occurrences: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut items = Vec::with_capacity(turns.len());
    for (i, turn) in turns.iter().enumerate() {
        items.push(
            (!matches!(turn.role.as_str(), "error" | "system")).then_some(Item::Message(turn)),
        );
        if let Some(record) = &turn.tool {
            occurrences.entry(&record.id).or_default().push(i);
        }
    }
    for indices in occurrences.values() {
        let &[i, j] = indices.as_slice() else {
            continue;
        };
        let part = |idx: usize| turns[idx].tool.as_ref()?.part.as_ref();
        if let (Some(Part::Call { command, workdir }), Some(Part::Output { text, failed })) =
            (part(i), part(j))
        {
            items[i] = Some(Item::Shell(Completed {
                command,
                workdir,
                text,
                failed: *failed,
                at: &turns[i].at,
                finished: &turns[j].at,
            }));
            items[j] = None;
        }
    }
    items.into_iter().flatten()
}

impl Completed<'_> {
    pub(super) fn records(
        &self,
        agent: Agent,
        id: &str,
        cwd: &str,
        parent: &mut Option<String>,
        now: &str,
    ) -> super::Result<[Value; 2]> {
        let at = super::native::stamp(self.at, now);
        let finished = super::native::stamp(self.finished, at);
        let uid = Uuid::new_v4().simple();
        Ok(match agent {
            Agent::Codex => {
                let call = format!("call_{uid}");
                let workdir = if self.workdir.is_empty() {
                    cwd
                } else {
                    self.workdir
                };
                let args = json!({"cmd": self.command, "workdir": workdir}).to_string();
                let output = if self.failed {
                    format!("[Shell command failed]\n{}", self.text)
                } else {
                    self.text.into()
                };
                [
                    json!({"timestamp":at,"type":"response_item","payload":{"type":"function_call","name":"exec_command","call_id":call,"arguments":args}}),
                    json!({"timestamp":finished,"type":"response_item","payload":{"type":"function_call_output","call_id":call,"output":output}}),
                ]
            }
            Agent::Claude => {
                let call = format!("toolu_{uid}");
                let command = if !self.workdir.is_empty() && self.workdir != cwd {
                    format!("cd {} && {}", shell_escape(self.workdir), self.command)
                } else {
                    self.command.into()
                };
                let use_block =
                    json!({"type":"tool_use","name":"Bash","id":call,"input":{"command":command}});
                let result_block = json!({"type":"tool_result","tool_use_id":call,"content":self.text,"is_error":self.failed});
                let request = super::native::claude_row(
                    id,
                    cwd,
                    parent,
                    at,
                    "assistant",
                    vec![use_block],
                    "tool_use",
                );
                let mut response = super::native::claude_row(
                    id,
                    cwd,
                    parent,
                    finished,
                    "user",
                    vec![result_block],
                    "",
                );
                response["sourceToolAssistantUUID"] = request["uuid"].clone();
                response["toolUseResult"] =
                    json!({"stdout":self.text,"stderr":"","interrupted":false,"isImage":false});
                [request, response]
            }
            _ => return Err(super::UNSUPPORTED),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_shell_aliases_keep_commands_and_workdirs() {
        for name in ["shell", "container.exec"] {
            let args = json!({"command":["/bin/bash","-lc","echo fixture"],"workdir":"/fixture"});
            assert!(
                matches!(codex_call(&json!({"type":"function_call","name":name,"arguments":args.to_string()})), Some(Part::Call {command, workdir}) if command=="echo fixture" && workdir=="/fixture")
            );
        }
        let p = json!({"type":"local_shell_call","action":{"type":"exec","command":["printf","%s","two words"],"working_directory":"C:\\fixture"}});
        assert!(
            matches!(codex_call(&p), Some(Part::Call { command, workdir }) if command=="'printf' '%s' 'two words'" && workdir=="C:\\fixture")
        );
        assert!(claude_call(
            &json!({"name":"Bash","input":{"command":"echo test","run_in_background":true}})
        )
        .is_none());
        assert!(codex_call(
            &json!({"type":"custom_tool_call","name":"exec_command","input":"echo wrong"})
        )
        .is_none());
    }

    #[test]
    fn incomplete_results_stay_text_and_complete_outputs_remain_bounded() {
        assert!(codex_output(&json!(
            "Chunk ID: x\nProcess running with session ID 482\nOutput:\n"
        ))
        .is_none());
        assert!(codex_output(&json!({"output":"working","session_id":482})).is_none());
        assert!(matches!(
            codex_output(&json!(
                "Process exited with code 2\nOutput:\nfixture failed"
            )),
            Some(Part::Output { failed: true, .. })
        ));
        assert!(matches!(
            codex_output(&json!(
                "Process exited with code 0\nOutput:\nProcess running with session ID 7"
            )),
            Some(Part::Output { failed: false, .. })
        ));
        assert!(
            matches!(output(&json!([{"type":"text","text":""}]),false), Some(Part::Output {text,..}) if text.is_empty())
        );
        assert!(output(&json!([{"type":"image","data":"fixture"}]), false).is_none());
        let text = "字".repeat(22000);
        assert!(
            matches!(output(&json!(text),false),Some(Part::Output {text,..}) if text.strip_suffix(" [truncated]").unwrap().len()==65535)
        );
    }
}
