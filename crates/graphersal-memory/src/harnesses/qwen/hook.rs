//! Qwen Code's hook (`graphersal-memory hook ... --harness qwen`, `crate::memory::hook`): its
//! input read, its session queued for the indexing, the start context printed.
//!
//! The input of a Qwen Code hook (seen live, 0.29.10): `{"session_id", "transcript_path", "cwd",
//! "hook_event_name", "timestamp", "permission_mode", "source", "model"}`. The start answer is
//! plain stdout, which Qwen Code adds to the model's context (the `hookSpecificOutput` form was
//! read too; plain text has no schema to drift from).

#![allow(clippy::wildcard_imports)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::memory::hook::*;

/// The session start line for Qwen Code (its `SessionStart` hook adds it to the model's
/// context).
pub const QWEN_START_LINE: &str = "graphersal-memory: your memory is served by the MCP server \
    graphersal-memory (tools mcp__graphersal-memory__memories, recall, memory, remember, \
    forget; past sessions: sessions, session).";

/// The indexing request of Qwen Code's hook: every transcript under `projects`, with the
/// hook's own transcript (`transcript_path`) active (start) or finished (end).
pub fn qwen_request(
    event: HookEvent,
    projects: &Path,
    transcript: Option<&str>,
) -> crate::memory::sessions::Request {
    let mut request = crate::memory::sessions::Request::for_harness(
        crate::harnesses::agent::Kind::Qwen,
        projects,
    );
    if let Some(path) = transcript
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && crate::harnesses::qwen::sessions::is_transcript(p))
    {
        match event {
            HookEvent::SessionStart => request.active.insert(path),
            HookEvent::SessionEnd => request.ended.insert(path),
        };
    }
    request
}

/// Qwen Code's start answer: the start line and the start context (when not empty).
pub fn qwen_start_output(context: &str) -> String {
    if context.is_empty() {
        QWEN_START_LINE.to_string()
    } else {
        format!("{QWEN_START_LINE}\n\n{context}")
    }
}

/// `hook session-start|session-end --harness qwen`: queues the indexing within the time limit,
/// prints the start line; never fails (exit code 0). Nothing is imported: Qwen Code's memory
/// files are not read.
#[cfg(test)]
pub fn run_qwen(
    event: HookEvent,
    projects: PathBuf,
    enqueue: Option<Enqueue>,
    stdin: impl Read + Send + 'static,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    run_qwen_with_context(event, projects, enqueue, None, stdin, stdout, stderr)
}

/// [`run_qwen`] with the start context of the session's directory (`cwd` of the input) from
/// `fetch` in the start answer.
pub fn run_qwen_with_context(
    event: HookEvent,
    projects: PathBuf,
    enqueue: Option<Enqueue>,
    fetch: Option<StartFetch>,
    stdin: impl Read + Send + 'static,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    run_queued_inner(
        event,
        move |value: &Value| {
            (
                qwen_request(event, &projects, value["transcript_path"].as_str()),
                Vec::new(),
            )
        },
        move |value: &Value, notes: &mut Vec<String>| {
            let mut context = String::new();
            if let Some(fetch) = fetch {
                let cwd = value["cwd"]
                    .as_str()
                    .filter(|cwd| !cwd.is_empty())
                    .map(PathBuf::from);
                // No cap of a hook's stdout is documented: the budget of config.json alone.
                match fetch(cwd.as_deref(), usize::MAX) {
                    Ok(found) => context = found.text,
                    Err(err) => notes.push(format!("cannot read the start context: {err}")),
                }
            }
            qwen_start_output(&context)
        },
        qwen_start_output(""),
        enqueue,
        stdin,
        stdout,
        stderr,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn context_of(text: &str) -> crate::memory::start_context::StartContext {
        crate::memory::start_context::StartContext {
            text: text.to_string(),
            shown: 1,
            total: 1,
            budget: 8000,
            ..Default::default()
        }
    }

    #[test]
    fn the_hook_queues_its_transcript_and_adds_the_start_line_at_the_start() {
        let projects = PathBuf::from(crate::runtime::mcp_tests::abs("/q/.qwen/projects"));
        let transcript =
            crate::runtime::mcp_tests::abs("/q/.qwen/projects/-w-app/chats/abc-123.jsonl");
        for (event, lines) in [(HookEvent::SessionStart, 1), (HookEvent::SessionEnd, 0)] {
            let seen: Arc<Mutex<Option<crate::memory::sessions::Request>>> = Arc::default();
            let keep = seen.clone();
            let enqueue: Enqueue = Box::new(move |request| {
                *keep.lock().unwrap() = Some(request);
                Ok(())
            });
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let input = serde_json::json!({"session_id": "abc-123", "transcript_path": transcript,
                "cwd": "/w/app", "hook_event_name": "SessionStart", "source": "startup",
                "model": "qwen3-coder"})
            .to_string();
            let code = run_qwen(
                event,
                projects.clone(),
                Some(enqueue),
                std::io::Cursor::new(input.into_bytes()),
                &mut out,
                &mut err,
            );
            assert_eq!(code, 0);
            let out = String::from_utf8(out).unwrap();
            assert_eq!(out.lines().count(), lines, "{out}");
            if lines == 1 {
                assert!(out.contains("mcp__graphersal-memory__memories"), "{out}");
            }
            assert!(err.is_empty());
            let request = seen.lock().unwrap().clone().unwrap();
            assert_eq!(request.harness, crate::harnesses::agent::Kind::Qwen);
            assert_eq!(request.projects_dir, projects);
            let unit = PathBuf::from(&transcript);
            match event {
                HookEvent::SessionStart => assert!(request.active.contains(&unit)),
                HookEvent::SessionEnd => assert!(request.ended.contains(&unit)),
            }
        }
        // Not a transcript of Qwen Code (or no path): queued without a mark.
        for path in [Some("/etc/passwd"), Some("relative/chats/x.jsonl"), None] {
            let request = qwen_request(HookEvent::SessionEnd, &projects, path);
            assert!(
                request.ended.is_empty() && request.active.is_empty(),
                "{path:?}"
            );
        }
    }

    #[test]
    fn the_start_answer_carries_the_start_context_of_the_sessions_directory() {
        type Asked = Option<(Option<PathBuf>, usize)>;
        let asked: Arc<Mutex<Asked>> = Arc::default();
        let keep = asked.clone();
        let fetch: StartFetch = Box::new(move |dir, max| {
            *keep.lock().unwrap() = Some((dir.map(Path::to_path_buf), max));
            Ok(context_of("## Always loaded\n- use tabs"))
        });
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run_qwen_with_context(
            HookEvent::SessionStart,
            PathBuf::from("/q/projects"),
            None,
            Some(fetch),
            std::io::Cursor::new(br#"{"cwd": "/w/app"}"#.to_vec()),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0);
        let out = String::from_utf8(out).unwrap();
        assert!(out.starts_with(QWEN_START_LINE), "{out}");
        assert!(out.contains("## Always loaded\n- use tabs"), "{out}");
        assert_eq!(
            asked.lock().unwrap().clone().unwrap().0,
            Some(PathBuf::from("/w/app"))
        );
        // A failing daemon is a note, never a failure; the start line stays.
        let fetch: StartFetch = Box::new(|_, _| Err("no daemon".to_string()));
        let enqueue: Enqueue = Box::new(|_| Err("no daemon".to_string()));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run_qwen_with_context(
            HookEvent::SessionStart,
            PathBuf::from("/q/projects"),
            Some(enqueue),
            Some(fetch),
            b"not json".as_slice(),
            &mut out,
            &mut err,
        );
        assert_eq!(code, 0);
        assert_eq!(String::from_utf8(out).unwrap().trim(), QWEN_START_LINE);
        assert!(String::from_utf8(err).unwrap().contains("no daemon"));
    }
}
