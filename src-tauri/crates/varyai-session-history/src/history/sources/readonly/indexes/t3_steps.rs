use super::*;
use std::collections::VecDeque;

pub(super) const MESSAGES: &str =
    "SELECT role,substr(json_extract(payload_json,'$.text'),1,65536),CAST(created_at AS TEXT),
    CASE WHEN json_type(payload_json,'$.attachments')='array' AND length(payload_json)<=25165824
    THEN json_extract(payload_json,'$.attachments') END,run_id,message_id
    FROM orchestration_v2_projection_messages WHERE thread_id=?1 AND role IN ('user','assistant')
    AND json_valid(payload_json) ORDER BY created_at,message_id LIMIT 4096";

// Turn items carry timing and ordering. Read assistant text from the message
// projection only, including when the item table contains a duplicate copy.
enum Item {
    Message(String),
    Thinking,
    Tool(String, String, Value),
}

#[derive(Default)]
pub(super) struct Activity {
    runs: HashMap<String, VecDeque<Item>>,
    current: Option<String>,
    steps: steps::Steps,
}

impl Activity {
    pub(super) fn read(conn: &Connection, thread: &str) -> Option<Self> {
        if !conn.query_row("SELECT EXISTS(SELECT 1 FROM orchestration_v2_projection_threads WHERE thread_id=?1)",[thread],|r|r.get::<_,bool>(0)).ok()? || conn.prepare(MESSAGES).is_err() {return None;}
        let mut stmt=conn.prepare("SELECT run_id,type,status,
            CASE type WHEN 'assistant_message' THEN json_extract(payload_json,'$.messageId')
            WHEN 'dynamic_tool' THEN json_extract(payload_json,'$.toolName') END,
            json_object('description',substr(json_extract(payload_json,'$.title'),1,181),
                'path',substr(json_extract(payload_json,'$.input.path'),1,4096),
                'filePath',substr(json_extract(payload_json,'$.input.filePath'),1,4096))
            FROM orchestration_v2_projection_turn_items WHERE thread_id=?1 AND parent_item_id IS NULL
            AND length(run_id) BETWEEN 1 AND 256 AND json_valid(payload_json)
            AND type IN ('assistant_message','reasoning','command_execution','dynamic_tool','file_change','web_search','mcp_tool_call')
            ORDER BY ordinal LIMIT 60000").ok()?;
        let mut rows = stmt.query([thread]).ok()?;
        let mut activity = Self::default();
        while let Some(row) = rows.next().ok()? {
            let Ok(run) = row.get::<_, String>(0) else {
                continue;
            };
            let kind = row.get::<_, String>(1).ok()?;
            let value = row.get::<_, String>(3).unwrap_or_default();
            let item = match kind.as_str() {
                "assistant_message" if value.len() <= 256 => Item::Message(value),
                "assistant_message" => continue,
                "reasoning" => Item::Thinking,
                _ => {
                    let name = if valid_tool_name(&value) { value } else { kind };
                    Item::Tool(
                        name,
                        row.get(2).unwrap_or_default(),
                        row.get::<_, String>(4)
                            .ok()
                            .and_then(|raw| serde_json::from_str(&raw).ok())
                            .unwrap_or_default(),
                    )
                }
            };
            activity.runs.entry(run).or_default().push_back(item);
        }
        Some(activity)
    }

    fn advance(&mut self, until: Option<&str>) -> bool {
        let Some(items) = self.current.as_ref().and_then(|run| self.runs.get_mut(run)) else {
            return false;
        };
        while let Some(item) = items.front() {
            match item {
                Item::Message(id) => {
                    if Some(id.as_str()) != until {
                        return false;
                    }
                    items.pop_front();
                    return items.iter().any(|item| matches!(item, Item::Message(_)));
                }
                Item::Thinking => self.steps.thinking(),
                Item::Tool(name, status, input) => self.steps.tool_status(name, status, input),
            }
            items.pop_front();
        }
        false
    }

    fn flush(&mut self, parsed: &mut native::Parsed) {
        self.advance(None);
        self.steps.finish(parsed);
    }

    pub(super) fn project(
        &mut self,
        parsed: &mut native::Parsed,
        row: &rusqlite::Row<'_>,
        mut turn: Turn,
    ) {
        let run = row.get::<_, String>(4).ok();
        if run != self.current || turn.role == "user" {
            self.flush(parsed);
            self.current = run;
        }
        if turn.role == "assistant" {
            let id = row.get::<_, String>(5).unwrap_or_default();
            let intermediate = self.advance(Some(&id));
            if intermediate
                && turn.images.is_empty()
                && turn.attachments.is_empty()
                && self.steps.progress(&turn.text)
            {
                return;
            }
            self.steps.attach(Some(&mut turn));
        }
        parsed.turns.push(turn);
    }

    pub(super) fn finish(mut self, parsed: &mut native::Parsed, hash: &mut Sha256) -> Result<()> {
        self.flush(parsed);
        for turn in parsed.turns.iter().filter(|turn| !turn.steps.is_empty()) {
            hash.update(serde_json::to_vec(&turn.steps).map_err(|_| FAILED)?);
        }
        Ok(())
    }
}
