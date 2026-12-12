//! Qwen Code's sessions: one JSON Lines file per session,
//! `<home>/projects/<cwd, `/` replaced by `-`>/chats/<session id>.jsonl`, read into the
//! [`Transcript`] the indexing writes (never changed). The format was read from real runs of
//! 0.29.10 and from the bundle's `ChatRecord`.
//!
//! A record is `{"uuid", "parentUuid", "sessionId", "timestamp", "type", "provenance", "cwd",
//! "version", "gitBranch"?, "subtype"?, "message"?: {"role", "parts"}, ...}`. The records form a
//! tree (`parentUuid`; a rewind or branch starts a new line of descent), so the session is the
//! chain from the last conversation record up to the root: records of a branch that was left
//! are not read. Read here:
//!
//! - `type: "user"` with `provenance: "real_user"`: a turn (the `text` parts of `message`);
//! - `type: "assistant"`: the text parts that are not `thought` are the answer; a `functionCall`
//!   part is a tool (`name`, `args`), and the slugs of the memories a call of our memory tools
//!   names (`mcp__graphersal-memory__remember`; or through Qwen Code's deferred-tool bridge
//!   `tool_call` with `args: {name, arguments}`; `crate::memory::transcript::memory_writes`);
//!   `edit`, `write_file` and `notebook_edit` calls name the files edited;
//! - `type: "system"`, `subtype: "chat_compression"`: Qwen Code's compaction summary, when it
//!   carries text;
//! - the title: the `displayName` of the sibling `<id>.title.json`, else the first prompt.
//!
//! Records of sub-agents (`isSidechain`), the telemetry and snapshots (`system`), tool results
//! and injected prompts (a `provenance` other than `real_user`) are not the user's words and are
//! not read. Unknown records, bad lines and a partial last line are skipped; the fingerprint
//! covers the complete lines.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::memory::sessions::Unit;
use crate::memory::transcript::{CAP, Transcript, Turn, clip, memory_writes};

/// The tools of Qwen Code that edit a file, and the argument that names it.
const EDIT_TOOLS: [&str; 3] = ["edit", "write_file", "notebook_edit"];

/// Whether `path` is a Qwen Code transcript (`chats/<id>.jsonl`).
pub fn is_transcript(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "jsonl")
        && path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|dir| dir == "chats")
}

/// The transcripts under `projects` (`<project>/chats/<id>.jsonl`), sorted. The directories
/// named `<project>-<hash>` (the project's memory) have no `chats`.
pub fn scan(projects: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(dirs) = std::fs::read_dir(projects) else {
        return out;
    };
    for dir in dirs.filter_map(Result::ok).map(|e| e.path()) {
        let Ok(files) = std::fs::read_dir(dir.join("chats")) else {
            continue;
        };
        out.extend(
            files
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file() && is_transcript(p)),
        );
    }
    out.sort();
    out
}

/// The transcripts of `projects` as units (size and modification time).
pub fn units(projects: &Path) -> Vec<Unit> {
    scan(projects)
        .into_iter()
        .filter_map(|path| {
            let (size, modified) = crate::memory::sessions::stamp(&path)?;
            Some(Unit {
                path,
                size,
                modified,
            })
        })
        .collect()
}

/// Reads a transcript file (and the title beside it).
pub fn read(path: &Path) -> Result<Transcript, String> {
    let bytes =
        std::fs::read(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let id = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut transcript = parse(&bytes, &id);
    if let Some(title) = sibling_title(path) {
        transcript.title = clip(&title, 120);
    }
    Ok(transcript)
}

/// The `displayName` of `<id>.title.json` beside a transcript.
fn sibling_title(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let text = std::fs::read_to_string(path.with_file_name(format!("{stem}.title.json"))).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    value["displayName"]
        .as_str()
        .map(|name| name.lines().next().unwrap_or_default().trim().to_string())
        .filter(|name| !name.is_empty())
}

/// The transcripts of the project rooted at `directory` (by their recorded working directory),
/// with their modification times.
#[cfg(test)]
pub fn of_project(projects: &Path, directory: &Path) -> Vec<(PathBuf, u64)> {
    units(projects)
        .into_iter()
        .filter(|unit| {
            read(&unit.path).is_ok_and(|t| {
                t.cwd
                    .as_deref()
                    .is_some_and(|cwd| Path::new(cwd).starts_with(directory))
            })
        })
        .map(|unit| (unit.path, unit.modified))
        .collect()
}

/// The text parts of a record's message that are not the model's thoughts.
fn text_of(record: &Value) -> String {
    record["message"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["thought"] != Value::Bool(true))
        .filter_map(|part| part["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn new_turn(out: &mut Transcript, user: &str, at: &str) {
    let user = user.trim();
    if user.is_empty() {
        return;
    }
    if out.title.is_empty() {
        out.title = clip(user.lines().next().unwrap_or_default(), 120);
    }
    let n = out.turns.len();
    out.turns.push(Turn {
        n,
        at: at.to_string(),
        user: clip(user, CAP),
        assistant: String::new(),
        tools: Vec::new(),
    });
}

fn add_answer(out: &mut Transcript, text: &str) {
    let text = text.trim();
    if let Some(turn) = out.turns.last_mut()
        && !text.is_empty()
    {
        if !turn.assistant.is_empty() {
            turn.assistant.push_str("\n\n");
        }
        turn.assistant.push_str(text);
        turn.assistant = clip(&turn.assistant, CAP);
    }
}

/// A tool call of an assistant record: its name and arguments, and, for Qwen Code's bridge
/// `tool_call` (`{name, arguments}`), the tool it calls.
fn call_of(call: &Value) -> Option<(String, Value)> {
    let name = call["name"].as_str().filter(|n| !n.is_empty())?;
    if name == "tool_call"
        && let Some(inner) = call["args"]["name"].as_str().filter(|n| !n.is_empty())
    {
        return Some((inner.to_string(), call["args"]["arguments"].clone()));
    }
    Some((name.to_string(), call["args"].clone()))
}

/// The records of the active branch: the chain from the last conversation record to the root,
/// oldest first. Records without `uuid`s (an older format) are taken in file order.
fn active_branch(records: &[Value]) -> Vec<&Value> {
    let conversation = |r: &Value| {
        matches!(
            r["type"].as_str(),
            Some("user" | "assistant" | "tool_result")
        )
    };
    let by_uuid: HashMap<&str, &Value> = records
        .iter()
        .filter_map(|r| r["uuid"].as_str().map(|id| (id, r)))
        .collect();
    let Some(leaf) = records.iter().rfind(|r| conversation(r)) else {
        return Vec::new();
    };
    if leaf["uuid"].as_str().is_none() {
        return records.iter().collect();
    }
    let mut chain = vec![leaf];
    let mut seen: HashSet<&str> = HashSet::new();
    let mut current = leaf;
    while let Some(parent) = current["parentUuid"].as_str() {
        if !seen.insert(parent) {
            break;
        }
        let Some(next) = by_uuid.get(parent) else {
            break;
        };
        chain.push(next);
        current = next;
    }
    chain.reverse();
    chain
}

/// Parses a transcript's bytes; `fallback_id` is the session id when no record names one.
pub fn parse(bytes: &[u8], fallback_id: &str) -> Transcript {
    let complete = match bytes.iter().rposition(|byte| *byte == b'\n') {
        Some(end) => &bytes[..=end],
        None => &bytes[..0],
    };
    let mut out = Transcript {
        bytes: complete.len(),
        fingerprint: crate::fsutil::fingerprint(complete),
        partial_tail: complete.len() < bytes.len(),
        ..Transcript::default()
    };
    if out.partial_tail {
        out.skipped_lines += 1;
    }
    let mut records: Vec<Value> = Vec::new();
    for line in complete.split(|byte| *byte == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match serde_json::from_slice::<Value>(line) {
            Ok(record @ Value::Object(_)) => {
                out.records += 1;
                // A sub-agent's records are not this session's conversation.
                if record["isSidechain"] != Value::Bool(true) {
                    records.push(record);
                }
            }
            _ => out.skipped_lines += 1,
        }
    }
    for record in active_branch(&records) {
        let at = record["timestamp"].as_str().unwrap_or_default();
        if !at.is_empty() {
            if out.started_at.is_empty() {
                out.started_at = at.to_string();
            }
            out.ended_at = at.to_string();
        }
        if out.session_id.is_empty()
            && let Some(id) = record["sessionId"].as_str().filter(|id| !id.is_empty())
        {
            out.session_id = id.to_string();
        }
        if out.cwd.is_none()
            && let Some(cwd) = record["cwd"].as_str().filter(|cwd| !cwd.is_empty())
        {
            out.cwd = Some(cwd.to_string());
        }
        if let Some(branch) = record["gitBranch"].as_str()
            && !branch.is_empty()
            && branch != "HEAD"
            && !out.branches.iter().any(|b| b == branch)
        {
            out.branches.push(branch.to_string());
        }
        match record["type"].as_str().unwrap_or_default() {
            "user"
                if record["provenance"]
                    .as_str()
                    .is_none_or(|p| p == "real_user") =>
            {
                new_turn(&mut out, &text_of(record), at)
            }
            "assistant" => {
                add_answer(&mut out, &text_of(record));
                for part in record["message"]["parts"].as_array().into_iter().flatten() {
                    let Some((name, args)) = call_of(&part["functionCall"]) else {
                        continue;
                    };
                    out.memory_writes.extend(memory_writes(&name, &args, at));
                    if EDIT_TOOLS.contains(&name.as_str())
                        && let Some(file) = args["file_path"]
                            .as_str()
                            .or_else(|| args["notebook_path"].as_str())
                            .or_else(|| args["path"].as_str())
                            .filter(|f| Path::new(f).is_absolute())
                        && !out.files.iter().any(|known| known == file)
                    {
                        out.files.push(file.to_string());
                    }
                    if let Some(turn) = out.turns.last_mut()
                        && !turn.tools.contains(&name)
                    {
                        turn.tools.push(name);
                    }
                }
            }
            "system" if record["subtype"] == "chat_compression" => {
                let text = text_of(record);
                if !text.trim().is_empty() {
                    out.compact.push(clip(text.trim(), CAP));
                }
            }
            _ => {}
        }
    }
    if out.session_id.is_empty() {
        out.session_id = fallback_id.to_string();
    }
    out
}

/// Qwen Code's sessions (`crate::memory::sessions::SessionSource`): its transcript files.
pub struct Sessions;

impl crate::memory::sessions::SessionSource for Sessions {
    fn units(&self, dir: &Path) -> Result<Vec<Unit>, String> {
        Ok(units(dir))
    }

    fn read(&self, file: &Path, _data_dir: &Path) -> Result<(Transcript, String), String> {
        Ok((
            read(file)?,
            crate::memory::sessions::source_label("transcript", file),
        ))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::memory::sessions::SessionSource;
    use serde_json::json;

    const SID: &str = "40ef2dad-8031-42fa-89dd-906fb6e4a2d0";

    /// A transcript in Qwen Code's format (records as 0.29.10 wrote them, shortened) of a
    /// session in `cwd`: two turns, a memory write through the deferred-tool bridge, a file
    /// edit, telemetry records, a branch left by a rewind, and a sub-agent's record.
    pub(crate) fn fixture(cwd: &str) -> String {
        let rec = |uuid: &str, parent: Option<&str>, at: &str, rest: Value| {
            let mut r = json!({"uuid": uuid, "parentUuid": parent, "sessionId": SID,
                "timestamp": at, "cwd": cwd, "version": "0.29.10", "gitBranch": "main"});
            for (k, v) in rest.as_object().unwrap() {
                r[k] = v.clone();
            }
            r
        };
        let user = |text: &str| {
            json!({"type": "user", "provenance": "real_user",
            "message": {"role": "user", "parts": [{"text": text}]}})
        };
        let model = |parts: Value| {
            json!({"type": "assistant", "provenance": "assistant_output",
            "message": {"role": "model", "parts": parts}})
        };
        let telemetry = json!({"type": "system", "provenance": "system", "subtype": "ui_telemetry",
            "systemPayload": {"uiEvent": {"v": 1}}});
        let result = |id: &str| {
            json!({"type": "tool_result", "provenance": "tool_result",
            "message": {"role": "user", "parts": [{"functionResponse": {"id": id, "name": "tool_call",
            "response": {"output": "ok"}}}]}})
        };
        [
            rec("u1", None, "2026-12-12T07:23:20.450Z", user("Use tabs in this repository, never spaces.")),
            rec("s1", Some("u1"), "2026-12-12T07:23:20.706Z", telemetry.clone()),
            rec("a1", Some("s1"), "2026-12-12T07:23:21.000Z", model(json!([
                {"text": "The user wants tabs: save it.", "thought": true},
                {"functionCall": {"id": "c1", "name": "tool_call", "args": {
                    "name": "mcp__graphersal-memory__remember",
                    "arguments": {"slug": "tabs-not-spaces", "kind": "feedback"}}}}]))),
            rec("r1", Some("a1"), "2026-12-12T07:23:22.000Z", result("c1")),
            rec("a2", Some("r1"), "2026-12-12T07:23:23.000Z", model(json!([{"text": "Noted: tabs, never spaces."}]))),
            // A branch the user left (rewound): not read.
            rec("u-old", Some("a2"), "2026-12-12T07:24:00.000Z", user("Rename everything to snake_case.")),
            rec("u2", Some("a2"), "2026-12-12T07:25:00.000Z", user("Fix the parser.")),
            rec("a3", Some("u2"), "2026-12-12T07:25:02.000Z", model(json!([
                {"functionCall": {"id": "c2", "name": "edit", "args": {
                    "file_path": format!("{cwd}/src/parser.rs"), "old_string": "a", "new_string": "b"}}}]))),
            rec("a4", Some("a3"), "2026-12-12T07:25:09.000Z", model(json!([{"text": "Fixed the off-by-one in the parser."}]))),
            // A sub-agent's record and a generated prompt: not the user's words.
            rec("sub", Some("a4"), "2026-12-12T07:25:10.000Z", json!({"type": "user", "provenance": "real_user",
                "isSidechain": true, "agentId": "x", "message": {"role": "user", "parts": [{"text": "sub task"}]}})),
            rec("gen", Some("a4"), "2026-12-12T07:25:11.000Z", json!({"type": "user", "provenance": "mod_prompt",
                "message": {"role": "user", "parts": [{"text": "injected"}]}})),
            // The title record appended at the end has no parent in the conversation.
            rec("t1", None, "2026-12-12T07:26:00.000Z", json!({"type": "system", "subtype": "custom_title"})),
        ]
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
            + "\n"
    }

    #[test]
    fn the_active_branch_is_read_as_turns() {
        let t = parse(fixture("/w/app").as_bytes(), "fallback");
        assert_eq!(t.session_id, SID);
        assert_eq!(t.cwd.as_deref(), Some("/w/app"));
        assert_eq!(t.branches, vec!["main".to_string()]);
        assert_eq!(t.turns.len(), 2, "{:?}", t.turns);
        assert_eq!(
            t.turns[0].user,
            "Use tabs in this repository, never spaces."
        );
        assert_eq!(t.turns[0].assistant, "Noted: tabs, never spaces.");
        assert_eq!(t.turns[0].tools, vec!["mcp__graphersal-memory__remember"]);
        assert_eq!(t.turns[1].user, "Fix the parser.");
        assert_eq!(t.turns[1].assistant, "Fixed the off-by-one in the parser.");
        assert_eq!(t.turns[1].tools, vec!["edit"]);
        assert_eq!(t.files, vec!["/w/app/src/parser.rs".to_string()]);
        assert_eq!(t.title, "Use tabs in this repository, never spaces.");
        assert!(t.started_at.starts_with("2026-12-12T07:23:20"));
        assert!(t.ended_at.starts_with("2026-12-12T07:25:11"));
        assert!(!t.partial_tail);
        // The thought is not the answer; the rewound prompt and the sub-agent are not turns.
        assert!(
            t.turns
                .iter()
                .all(|turn| !turn.assistant.contains("save it"))
        );
        assert!(t.turns.iter().all(|turn| !turn.user.contains("snake_case")));
    }

    #[test]
    fn a_memory_write_through_the_bridge_is_linked() {
        let t = parse(fixture("/w/app").as_bytes(), "x");
        assert_eq!(t.memory_writes.len(), 1);
        assert_eq!(t.memory_writes[0].action, "remember");
        assert_eq!(t.memory_writes[0].slug, "tabs-not-spaces");
        // The direct spelling too.
        let line = json!({"uuid": "a", "parentUuid": null, "type": "assistant", "timestamp": "t",
            "message": {"role": "model", "parts": [{"functionCall": {"id": "1",
            "name": "mcp__graphersal-memory__forget", "args": {"slug": "old"}}}]}});
        let t = parse(format!("{line}\n").as_bytes(), "x");
        assert_eq!(t.memory_writes[0].action, "forget");
        assert_eq!(t.memory_writes[0].slug, "old");
    }

    #[test]
    fn a_partial_last_line_and_bad_lines_are_skipped() {
        let text = format!("{}{{\"uuid\": \"half", fixture("/w/app"));
        let t = parse(text.as_bytes(), "x");
        assert!(t.partial_tail);
        assert_eq!(t.turns.len(), 2);
        let with_junk = format!("not json\n[1,2]\n{}", fixture("/w/app"));
        let t = parse(with_junk.as_bytes(), "x");
        assert_eq!(t.skipped_lines, 2);
        assert_eq!(t.turns.len(), 2);
        let complete = parse(fixture("/w/app").as_bytes(), "x");
        let torn = parse(
            format!("{}{{\"uuid\": \"half", fixture("/w/app")).as_bytes(),
            "x",
        );
        assert_eq!(
            complete.fingerprint, torn.fingerprint,
            "the fingerprint covers complete lines"
        );
    }

    #[test]
    fn a_compaction_summary_and_records_without_uuids_are_read() {
        let lines = [
            json!({"type": "user", "provenance": "real_user", "timestamp": "t1", "cwd": "/w",
                "message": {"role": "user", "parts": [{"text": "start"}]}}),
            json!({"type": "system", "subtype": "chat_compression", "timestamp": "t2",
                "message": {"role": "user", "parts": [{"text": "SUMMARY of the chat"}]}}),
            json!({"type": "assistant", "timestamp": "t3",
                "message": {"role": "model", "parts": [{"text": "ok"}]}}),
        ];
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let t = parse(text.as_bytes(), "from-name");
        assert_eq!(t.session_id, "from-name");
        assert_eq!(t.compact, vec!["SUMMARY of the chat".to_string()]);
        assert_eq!(t.turns.len(), 1);
        assert_eq!(t.turns[0].assistant, "ok");
    }

    #[test]
    fn a_cycle_in_the_parents_ends_the_chain() {
        let a = json!({"uuid": "a", "parentUuid": "b", "type": "user", "provenance": "real_user",
            "message": {"role": "user", "parts": [{"text": "x"}]}});
        let b = json!({"uuid": "b", "parentUuid": "a", "type": "assistant",
            "message": {"role": "model", "parts": [{"text": "y"}]}});
        let t = parse(format!("{a}\n{b}\n").as_bytes(), "x");
        assert!(t.turns.len() <= 1);
    }

    #[test]
    fn transcripts_are_found_under_chats_and_the_title_comes_from_its_file() {
        let tmp = crate::runtime::mcp_tests::TempDir::new("qwen-sessions");
        let projects = tmp.path().join("projects");
        let chats = projects.join("-w-app").join("chats");
        std::fs::create_dir_all(&chats).unwrap();
        // The project's memory directory (with a hash) has no chats.
        std::fs::create_dir_all(projects.join("-w-app-96d813b97f773654").join("memory")).unwrap();
        std::fs::write(chats.join(format!("{SID}.jsonl")), fixture("/w/app")).unwrap();
        std::fs::write(chats.join(format!("{SID}.recency.json")), "{}").unwrap();
        std::fs::write(
            chats.join(format!("{SID}.title.json")),
            r#"{"version":1,"displayName":"Tabs and the parser","source":"custom"}"#,
        )
        .unwrap();
        let found = scan(&projects);
        assert_eq!(found, vec![chats.join(format!("{SID}.jsonl"))]);
        assert!(is_transcript(&found[0]));
        assert!(!is_transcript(&chats.join(format!("{SID}.title.json"))));
        assert!(!is_transcript(&projects.join("a.jsonl")));
        let (t, label) = Sessions.read(&found[0], tmp.path()).unwrap();
        assert_eq!(t.title, "Tabs and the parser");
        assert_eq!(label, format!("transcript:{SID}.jsonl"));
        assert_eq!(Sessions.unit_id(&found[0]), SID);
        assert_eq!(Sessions.units(&projects).unwrap().len(), 1);
        assert_eq!(of_project(&projects, Path::new("/w/app")).len(), 1);
        assert!(of_project(&projects, Path::new("/elsewhere")).is_empty());
        assert!(scan(&tmp.path().join("missing")).is_empty());
    }
}
