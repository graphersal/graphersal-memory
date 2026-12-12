//! `install`, `uninstall`, `status` and `doctor` for Qwen Code: what is written into the Qwen
//! Code home, and nothing else (`crate::harnesses::qwen` explains why each part goes where):
//!
//! - in `settings.json`: the member `mcpServers.graphersal-memory` (the `use` profile, with
//!   `alwaysLoadTools`), `mcpServers.graphersal-memory-develop` only with `--enable-develop`;
//!   one hook group in `hooks.SessionStart` and one in `hooks.SessionEnd`, each the command
//!   `"<this binary>" hook session-start|session-end ... --harness qwen`; and, on request,
//!   `memory.enableManagedAutoMemory: false` (its previous value recorded in the state, put
//!   back by uninstall);
//! - in `QWEN.md`: the managed rule block.
//!
//! The state is `<data dir>/install/qwen.json`, backups as for Claude Code; `uninstall`
//! restores an untouched file byte for byte from its backup (or deletes a file install
//! created), else removes only our parts from its current text.

use std::path::Path;

use serde_json::{Value, json};

use crate::harnesses::agent::{Harness, Kind};
use crate::install::language::Language;
use crate::install::{
    Change, DEVELOP_SERVER, EMPTY_OBJECT, Finding, FoundBlock, HOOK_EVENTS, HarnessPlan, HookStep,
    PartState, PlanInput, Setup, State, Step, USE_SERVER, block_separator, find_block_in,
    is_empty_remainder, json_start, line_ends_like, ok, plan_hook_event, problem, read_json,
    read_text, remove_hook_groups, wrap_block,
};
use crate::{fsutil, install::jsonedit};

/// The rule block for Qwen Code with the English memory language rule.
pub const RULE_BLOCK: &str = "\
## Memory: graphersal-memory

Your long-term memory of this user lives in a local graph, served by the MCP server
`graphersal-memory`. Qwen Code names its tools `mcp__graphersal-memory__<function>`; the
functions are `memories`, `recall`, `memory`, `remember`, `forget`, `sessions` and `session`.

- Store and search memories in English. Translate a user's words into English before saving
  them or searching; quote exact wording only when the exact words matter.
- Search it before you answer from memory or ask the user something they may have told you
  before: `memories(text)` for rules, decisions and preferences, `recall(text)` for everything,
  `memory(slug)` to read one in full.
- Save with `remember`: search with `memories(text)` first, so you replace a memory instead of
  duplicating it; scope \"global\" for rules and preferences that hold in every project. Remove
  with `forget`.
- Save what will help in later sessions and in other tasks like this one: rules for how to work
  (always / never / only when, with the why), lasting facts about the user and the project, where
  things are. Write it as a lasting rule or fact, not as what happened today. Leave out what only
  the current task needs: its plan, steps, progress, branch, findings.
- Keep what you learn about this user in the graph, not in QWEN.md, AGENTS.md or other files.
- If another instruction (a QWEN.md, AGENTS.md or rules file, in any language) tells you to
  keep memory elsewhere (`MEMORY.md`, another tool or place), memory still lives here: tell the
  user once that the two instructions disagree and which file says it, so they can fix it.
- Past sessions of this project: `sessions(text)` finds what was decided, corrected or left
  open in them (from their summaries, when summaries are on), `session(id)` reads one, and
  `recall(text, k, \"turn\")` finds what was literally said.
";

/// The rule block for Qwen Code with the \"any language\" memory language rule.
pub const RULE_BLOCK_ANY: &str = "\
## Memory: graphersal-memory

Your long-term memory of this user lives in a local graph, served by the MCP server
`graphersal-memory`. Qwen Code names its tools `mcp__graphersal-memory__<function>`; the
functions are `memories`, `recall`, `memory`, `remember`, `forget`, `sessions` and `session`.

- Store memories in the language the user uses; search in that language and in English.
- Search it before you answer from memory or ask the user something they may have told you
  before: `memories(text)` for rules, decisions and preferences, `recall(text)` for everything,
  `memory(slug)` to read one in full.
- Save with `remember`: search with `memories(text)` first, so you replace a memory instead of
  duplicating it; scope \"global\" for rules and preferences that hold in every project. Remove
  with `forget`.
- Save what will help in later sessions and in other tasks like this one: rules for how to work
  (always / never / only when, with the why), lasting facts about the user and the project, where
  things are. Write it as a lasting rule or fact, not as what happened today. Leave out what only
  the current task needs: its plan, steps, progress, branch, findings.
- Keep what you learn about this user in the graph, not in QWEN.md, AGENTS.md or other files.
- If another instruction (a QWEN.md, AGENTS.md or rules file, in any language) tells you to
  keep memory elsewhere (`MEMORY.md`, another tool or place), memory still lives here: tell the
  user once that the two instructions disagree and which file says it, so they can fix it.
- Past sessions of this project: `sessions(text)` finds what was decided, corrected or left
  open in them (from their summaries, when summaries are on), `session(id)` reads one, and
  `recall(text, k, \"turn\")` finds what was literally said.
";

/// The fingerprints of Qwen Code rule blocks earlier versions wrote (add the current one
/// whenever a text above changes).
pub const PREVIOUS_BLOCK_FINGERPRINTS: &[&str] = &[];

/// The record of install's switch-off of the own memory in the settings file's state entry.
const AUTO_MEMORY_RECORD: &str = "auto_memory";

/// The container and the key of Qwen Code's own memory switch (`settings.memory.
/// enableManagedAutoMemory`, default on).
const MEMORY_CONTAINER: &str = "memory";
const MEMORY_KEY: &str = "enableManagedAutoMemory";

/// The sentence the auto-memory step and the summary show when it is switched off.
pub const NOTHING_IS_LOST: &str = "Nothing is lost: if you uninstall graphersal-memory later, \
    every memory, including new ones, is exported as Markdown files to \
    ~/graphersal-memory-export/qwen/ and Qwen Code's auto-memory is switched back on.";

/// How Qwen Code asks before a memory tool call (its default; install never changes it).
pub const APPROVAL_NOTE: &str = "Qwen Code asks before an MCP tool call by default, and a \
    non-interactive `qwen -p` run refuses one that is not allowed (`--allowed-tools \
    'mcp__graphersal-memory__*'`); to stop being asked, allow the memory tools in its approval \
    prompt or in your permission rules (your choice; install does not change it)";

/// The block text of a memory language.
pub fn rule_block(language: Language) -> &'static str {
    match language {
        Language::English => RULE_BLOCK,
        Language::Any => RULE_BLOCK_ANY,
    }
}

/// The managed rule block of `text` with `language`'s as the current one.
pub fn find_block(text: &str, language: Language) -> Result<Option<FoundBlock>, String> {
    find_block_with(text, language, &[])
}

/// [`find_block`] with the read-only line naming `read_only` in the current block
/// (`crate::install::coexist::rule_with`).
pub fn find_block_with(
    text: &str,
    language: Language,
    read_only: &[String],
) -> Result<Option<FoundBlock>, String> {
    find_block_in(
        text,
        &crate::install::coexist::rule_with(rule_block(language), read_only),
        &[RULE_BLOCK, RULE_BLOCK_ANY],
        PREVIOUS_BLOCK_FINGERPRINTS,
    )
}

/// The whole managed block of a language (with its markers), naming `read_only`.
pub fn block_text_with(language: Language, read_only: &[String]) -> String {
    wrap_block(&crate::install::coexist::rule_with(
        rule_block(language),
        read_only,
    ))
}

/// The MCP entry of a profile. Only the `use` profile loads its tools up front: the develop
/// server has many more, and is for the user's own sessions.
pub fn mcp_entry(setup: &Setup, profile: &str) -> Value {
    let mut args = vec![
        "mcp".to_string(),
        "--profile".to_string(),
        profile.to_string(),
    ];
    args.extend(setup.dir_args.iter().cloned());
    let mut entry = setup.qwen_agent().mcp_entry(&setup.exe, &args);
    if profile != "use"
        && let Some(object) = entry.as_object_mut()
    {
        object.remove("alwaysLoadTools");
    }
    entry
}

/// The hook command of an event (`session-start`, `session-end`).
pub fn hook_command(setup: &Setup, event: &str) -> String {
    format!("{} --harness qwen", setup.hook_command(event))
}

/// The hook group of an event, as it goes into `settings.json`.
pub fn hook_group(setup: &Setup, event: &str) -> Value {
    json!({"hooks": [{"type": "command", "command": hook_command(setup, event),
                      "timeout": crate::harnesses::qwen::HOOK_TIMEOUT_SECS}]})
}

/// What install does with the own memory switch.
#[derive(Debug, Clone, PartialEq)]
enum AutoMemoryPlan {
    /// Nothing.
    Keep,
    /// Switched off now; `previous` is what the setting was (`null`: absent).
    SwitchOff { previous: Value },
    /// Install's own switch-off is undone (or forgotten).
    Restore,
}

/// Plans Qwen Code's part of the install: its steps, file changes and conflicts.
pub fn plan(setup: &Setup, input: &PlanInput<'_>) -> Result<HarnessPlan, String> {
    let state = State::load_of(setup, Kind::Qwen)?;
    let mut conflicts = Vec::new();
    let mut steps = Vec::new();
    let mut changes = Vec::new();
    let paths = setup.qwen();

    // settings.json: servers, hooks and the own memory switch, one text edited in turn.
    let path = &paths.settings_file;
    let before = read_text(path)?;
    let mut text = json_start(&before, EMPTY_OBJECT);
    let parsed = jsonedit::value_of(&text)
        .map_err(|err| format!("{} is not valid JSON: {err}", path.display()))?;
    let mut created: Vec<String> = Vec::new();

    let key = "mcpServers";
    let mut lines = Vec::new();
    let mut servers = vec![(USE_SERVER, "use")];
    if input.develop {
        servers.push((DEVELOP_SERVER, "develop"));
    }
    for (name, profile) in servers {
        let existing = &parsed[key][name];
        if !existing.is_null() && !setup.ours().entry(existing) {
            conflicts.push(format!(
                "{}: {key}.{name} exists and is not ours; kept. Remove it (`qwen mcp remove \
                 {name}`) and run install again.",
                path.display()
            ));
            lines.push(format!(
                "{name}: CONFLICT (an entry of another program has this name)"
            ));
            continue;
        }
        match jsonedit::set_member(&text, &[key], name, &mcp_entry(setup, profile))
            .map_err(|e| crate::install::in_file(path, e))?
        {
            Some((new, made)) => {
                lines.push(format!(
                    "{name} ({profile} profile): {}",
                    if existing.is_null() { "add" } else { "update" }
                ));
                text = new;
                created.extend(made);
            }
            None => lines.push(format!("{name} ({profile} profile): already registered")),
        }
    }
    if !input.develop {
        let existing = &parsed[key][DEVELOP_SERVER];
        if existing.is_null() {
            lines.push(format!(
                "{DEVELOP_SERVER}: not registered (off; `graphersal-memory install --harness \
                 qwen --enable-develop` registers it)"
            ));
        } else if setup.ours().entry(existing)
            && let Some(new) = jsonedit::remove_member(&text, &[key], DEVELOP_SERVER)
                .map_err(|e| crate::install::in_file(path, e))?
        {
            text = new;
            lines.push(format!("{DEVELOP_SERVER}: unregister (you answered no)"));
        } else {
            lines.push(format!("{DEVELOP_SERVER}: registered (kept)"));
        }
    }
    lines.push(APPROVAL_NOTE.to_string());
    steps.push(Step {
        title: format!(
            "Register the MCP servers in Qwen Code's {} (key {key})",
            path.display()
        ),
        lines,
    });

    let mut lines = Vec::new();
    let ours = setup.ours();
    for (event, sub) in HOOK_EVENTS {
        let group = hook_group(setup, sub);
        let (new, made, step) = plan_hook_event(&ours, &text, event, &group)
            .map_err(|e| crate::install::in_file(path, e))?;
        text = new;
        created.extend(made);
        lines.push(match step {
            HookStep::Installed => format!("{event}: already installed"),
            HookStep::Added => format!("{event}: add `{}`", hook_command(setup, sub)),
            HookStep::Updated => format!("{event}: update to `{}`", hook_command(setup, sub)),
        });
    }
    lines.push(
        "user hooks need no approval; SessionEnd runs when an interactive session ends (a \
         `qwen -p` run ends with its MCP connection)"
            .to_string(),
    );
    steps.push(Step {
        title: format!(
            "Add the SessionStart and SessionEnd hooks in {}",
            path.display()
        ),
        lines,
    });

    let mut auto_memory = AutoMemoryPlan::Keep;
    {
        let mut lines = Vec::new();
        let value = parsed[MEMORY_CONTAINER].get(MEMORY_KEY).cloned();
        let recorded = state
            .file(path)
            .and_then(|entry| entry.get(AUTO_MEMORY_RECORD))
            .cloned();
        let off = value == Some(Value::Bool(false));
        let name = "memory.enableManagedAutoMemory";
        if input.own_memory_off {
            if off {
                lines.push(format!(
                    "{name}: false already (auto-memory off{})",
                    if recorded.is_some() {
                        ", switched off by install"
                    } else {
                        ", your own setting"
                    }
                ));
            } else if let Some((new, made)) =
                jsonedit::set_member(&text, &[MEMORY_CONTAINER], MEMORY_KEY, &json!(false))
                    .map_err(|e| crate::install::in_file(path, e))?
            {
                text = new;
                created.extend(made);
                lines.push(format!(
                    "{name}: false (switch Qwen Code's auto-memory off). {} {NOTHING_IS_LOST}",
                    input.start_sentence
                ));
                auto_memory = AutoMemoryPlan::SwitchOff {
                    previous: recorded
                        .as_ref()
                        .map(|r| r["previous"].clone())
                        .unwrap_or_else(|| value.clone().unwrap_or(Value::Null)),
                };
            }
        } else if let Some(record) = recorded {
            if off {
                let previous = &record["previous"];
                let restored = if previous.is_null() {
                    jsonedit::remove_member(&text, &[MEMORY_CONTAINER], MEMORY_KEY)
                        .map_err(|e| crate::install::in_file(path, e))?
                } else {
                    jsonedit::set_member(&text, &[MEMORY_CONTAINER], MEMORY_KEY, previous)
                        .map_err(|e| crate::install::in_file(path, e))?
                        .map(|(new, _)| new)
                };
                if let Some(new) = restored {
                    text = new;
                }
                lines.push(format!(
                    "{name}: back to how it was before install (auto-memory on)"
                ));
            } else {
                lines.push(format!("{name}: auto-memory on (kept)"));
            }
            auto_memory = AutoMemoryPlan::Restore;
        } else {
            lines.push(format!(
                "{name}: kept as it is (auto-memory {}){}",
                if off { "off" } else { "on" },
                if off {
                    String::new()
                } else {
                    format!(". {}", input.start_sentence)
                }
            ));
        }
        steps.push(Step {
            title: format!("Qwen Code's auto-memory switch in {}", path.display()),
            lines,
        });
    }
    if Some(&text) != before.as_ref() {
        changes.push(Change {
            path: path.clone(),
            after: Some(text),
            created,
            separator: None,
        });
    }

    // QWEN.md: the managed block.
    let (step, change) = plan_block(setup, input.language, input.read_only, &mut conflicts)?;
    steps.push(step);
    changes.extend(change);

    let mut plan = HarnessPlan::of(steps, changes, conflicts);
    plan.own_memory_off = Some(input.own_memory_off);
    let settings = paths.settings_file.clone();
    match auto_memory {
        AutoMemoryPlan::Keep => {}
        AutoMemoryPlan::SwitchOff { previous } => {
            plan.records.push((
                settings,
                AUTO_MEMORY_RECORD,
                Some(json!({"previous": previous})),
            ));
            plan.switched_off = Some(
                "Qwen Code's auto-memory: off (uninstall exports every memory as Markdown \
                 files and switches it on again)"
                    .to_string(),
            );
            plan.nothing_is_lost = Some(NOTHING_IS_LOST);
        }
        AutoMemoryPlan::Restore => plan.records.push((settings, AUTO_MEMORY_RECORD, None)),
    }
    Ok(plan)
}

/// Plans the managed block in `QWEN.md`.
fn plan_block(
    setup: &Setup,
    language: Language,
    read_only: &[String],
    conflicts: &mut Vec<String>,
) -> Result<(Step, Option<Change>), String> {
    let path = &setup.qwen().instruction_file;
    let before = read_text(path)?;
    let text = before.clone().unwrap_or_default();
    let title = format!("Write the managed rule block into {}", path.display());
    let mut separator = None;
    let found = find_block_with(&text, language, read_only);
    let after = match &found {
        Err(err) => {
            conflicts.push(format!(
                "{}: {err}; kept as it is. Remove the begin line or add the end line, then run \
                 install again.",
                path.display()
            ));
            None
        }
        Ok(Some(found)) if !found.intact => {
            conflicts.push(format!(
                "{}: the managed block was edited by hand; kept as it is. Move your text out of \
                 the block (or delete the block) and run install again.",
                path.display()
            ));
            None
        }
        Ok(Some(found)) if found.current => None,
        Ok(Some(found)) if !found.known => {
            conflicts.push(format!(
                "{}: the managed block was written by another (newer?) version of \
                 graphersal-memory; kept as it is. Run that version's install, or delete the \
                 block and run install again.",
                path.display()
            ));
            None
        }
        Ok(Some(found)) => Some(format!(
            "{}{}{}",
            &text[..found.start],
            line_ends_like(&text, &block_text_with(language, read_only)),
            &text[found.end..]
        )),
        Ok(None) => {
            let sep = block_separator(&text);
            separator = Some(sep.to_string());
            Some(format!(
                "{text}{sep}{}",
                line_ends_like(&text, &block_text_with(language, read_only))
            ))
        }
    };
    let line = match (&after, &found) {
        (_, Err(_)) | (None, Ok(Some(FoundBlock { known: false, .. }))) => {
            "CONFLICT (see the report)".to_string()
        }
        (None, Ok(Some(found))) if !found.intact => "CONFLICT (see the report)".to_string(),
        (None, _) => "already written".to_string(),
        (Some(_), Ok(Some(_))) => "update the block to this version".to_string(),
        (Some(_), Ok(None)) => format!(
            "{} the block (your own text stays as it is)",
            if before.is_some() {
                "append"
            } else {
                "create the file with"
            }
        ),
    };
    let change = after.map(|after| Change {
        path: path.clone(),
        after: Some(after),
        created: Vec::new(),
        separator,
    });
    Ok((
        Step {
            title,
            lines: vec![line],
        },
        change,
    ))
}

/// The structural removal of our parts from one file's current text: the new text, or `None`
/// when nothing of ours is in it.
fn remove_ours(
    setup: &Setup,
    path: &Path,
    text: &str,
    entry: Option<&serde_json::Map<String, Value>>,
    develop_only: bool,
    conflicts: &mut Vec<String>,
) -> Result<Option<String>, String> {
    let created: Vec<String> = entry
        .and_then(|e| e.get("created"))
        .and_then(Value::as_array)
        .map(|c| {
            c.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let mut current = text.to_string();
    let mut changed = false;
    if path == setup.qwen().settings_file {
        let parsed = jsonedit::value_of(text)
            .map_err(|err| format!("{} is not valid JSON: {err}", path.display()))?;
        let names: &[&str] = if develop_only {
            &[DEVELOP_SERVER]
        } else {
            &[USE_SERVER, DEVELOP_SERVER]
        };
        let mut servers_changed = false;
        for name in names {
            if setup.ours().entry(&parsed["mcpServers"][*name])
                && let Some(new) = jsonedit::remove_member(&current, &["mcpServers"], name)
                    .map_err(|e| crate::install::in_file(path, e))?
            {
                current = new;
                changed = true;
                servers_changed = true;
            }
        }
        if servers_changed
            && !develop_only
            && created.iter().any(|c| c == "mcpServers")
            && jsonedit::is_empty_container(&current, &["mcpServers"])
            && let Some(new) = jsonedit::remove_member(&current, &[], "mcpServers")
                .map_err(|e| crate::install::in_file(path, e))?
        {
            current = new;
        }
        if !develop_only {
            let created_refs: Vec<&str> = created.iter().map(String::as_str).collect();
            if let Some(new) = remove_hook_groups(&setup.ours(), &current, &created_refs)
                .map_err(|e| crate::install::in_file(path, e))?
            {
                current = new;
                changed = true;
            }
            // The own memory switch install turned off goes back to what it was.
            if let Some(record) = entry.and_then(|e| e.get(AUTO_MEMORY_RECORD)) {
                let now = jsonedit::value_of(&current)
                    .map_err(|err| format!("{} is not valid JSON: {err}", path.display()))?;
                if now[MEMORY_CONTAINER].get(MEMORY_KEY) == Some(&Value::Bool(false)) {
                    let previous = &record["previous"];
                    let restored = if previous.is_null() {
                        jsonedit::remove_member(&current, &[MEMORY_CONTAINER], MEMORY_KEY)
                            .map_err(|e| crate::install::in_file(path, e))?
                    } else {
                        jsonedit::set_member(&current, &[MEMORY_CONTAINER], MEMORY_KEY, previous)
                            .map_err(|e| crate::install::in_file(path, e))?
                            .map(|(new, _)| new)
                    };
                    if let Some(new) = restored {
                        current = new;
                        changed = true;
                        if created.iter().any(|c| c == MEMORY_CONTAINER)
                            && jsonedit::is_empty_container(&current, &[MEMORY_CONTAINER])
                            && let Some(new) =
                                jsonedit::remove_member(&current, &[], MEMORY_CONTAINER)
                                    .map_err(|e| crate::install::in_file(path, e))?
                        {
                            current = new;
                        }
                    }
                }
            }
        }
    } else if path == setup.qwen().instruction_file {
        match find_block(text, Language::English) {
            Ok(Some(found)) if found.intact => {
                let separator = entry
                    .and_then(|e| e.get("separator"))
                    .and_then(Value::as_str)
                    .unwrap_or("\n");
                let mut head = &text[..found.start];
                if found.end == text.len() && !separator.is_empty() && head.ends_with(separator) {
                    head = &head[..head.len() - separator.len()];
                }
                current = format!("{head}{}", &text[found.end..]);
                changed = true;
            }
            Ok(Some(_)) => conflicts.push(format!(
                "{}: the managed block was edited by hand, so it was not removed; delete it \
                 yourself (from the begin to the end marker)",
                path.display()
            )),
            Err(err) => conflicts.push(format!("{}: {err}; not changed", path.display())),
            Ok(None) => {}
        }
    }
    Ok(changed.then_some(current))
}

/// The removal of our parts from Qwen Code's files: one `(change, what)` per file. With
/// `develop_only`, only the develop server is unregistered.
pub fn removal(
    setup: &Setup,
    state: &State,
    develop_only: bool,
    conflicts: &mut Vec<String>,
) -> Result<Vec<(Change, &'static str)>, String> {
    let paths = setup.qwen();
    let mut out = Vec::new();
    let mut targets = vec![paths.settings_file.clone()];
    if !develop_only {
        targets.push(paths.instruction_file.clone());
    }
    for path in targets {
        let Some(bytes) = fsutil::read_optional(&path)? else {
            continue;
        };
        // An empty file holds nothing of ours (and is no JSON to parse).
        if bytes.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let entry = state.file(&path);
        let fp = fsutil::fingerprint(&bytes);
        let untouched = entry.is_some_and(|e| {
            e.get("written").and_then(Value::as_str) == Some(fp.as_str())
                && e.get("backup_valid") == Some(&Value::Bool(true))
        });
        // A backup that holds our parts (an install that ran twice at once) is never put back.
        let untouched = untouched && !crate::install::backup_holds_ours(entry);
        if untouched && !develop_only {
            let existed = entry.is_some_and(|e| e.get("existed") == Some(&Value::Bool(true)));
            let after = if existed {
                let backup = entry
                    .and_then(|e| e.get("backup"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("the backup of {} is not recorded", path.display()))?;
                let original = std::fs::read(backup)
                    .map_err(|err| format!("cannot read the backup {backup}: {err}"))?;
                Some(
                    String::from_utf8(original)
                        .map_err(|_| format!("the backup {backup} is not UTF-8 text"))?,
                )
            } else {
                None
            };
            out.push((
                Change {
                    path: path.clone(),
                    after,
                    created: Vec::new(),
                    separator: None,
                },
                if existed {
                    "restore the file as it was before install"
                } else {
                    "delete the file (install created it)"
                },
            ));
            continue;
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| format!("{} is not UTF-8 text", path.display()))?;
        if let Some(new) = remove_ours(setup, &path, &text, entry, develop_only, conflicts)
            .map_err(|e| crate::install::in_file(&path, e))?
        {
            let created_by_us =
                entry.is_some_and(|e| e.get("existed") == Some(&Value::Bool(false)));
            let delete = created_by_us && !develop_only && is_empty_remainder(&path, &new);
            out.push((
                Change {
                    path: path.clone(),
                    after: (!delete).then_some(new),
                    created: Vec::new(),
                    separator: None,
                },
                if develop_only {
                    "unregister the develop server"
                } else if delete {
                    "remove our parts and delete the file (install created it, nothing else is in it)"
                } else {
                    "remove our parts (the rest of the file stays as it is)"
                },
            ));
        }
    }
    Ok(out)
}

/// What is installed in Qwen Code.
#[derive(Debug, Clone)]
pub struct Inspection {
    /// The `use` server.
    pub use_server: PartState,
    /// The `develop` server.
    pub develop_server: PartState,
    /// The hooks, per event.
    pub hooks: Vec<(String, PartState)>,
    /// The managed block in `QWEN.md`.
    pub block: PartState,
    /// Files that could not be read or parsed.
    pub errors: Vec<String>,
    /// Commands of our parts whose binary does not exist.
    pub missing_binaries: Vec<String>,
    /// Settings that keep our parts from working (hooks off, a server excluded).
    pub blocked: Vec<String>,
}

impl Inspection {
    /// Whether nothing of ours is installed.
    pub fn nothing_installed(&self) -> bool {
        self.use_server == PartState::Missing
            && self.develop_server == PartState::Missing
            && self.hooks.iter().all(|(_, s)| *s == PartState::Missing)
            && self.block == PartState::Missing
    }
}

/// Whether `pattern` (a name, or a glob with `*`) matches `name`.
fn glob_matches(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((head, tail)) => {
            name.len() >= head.len() + tail.len()
                && name.starts_with(head)
                && (tail.contains('*') && glob_matches(tail, &name[head.len()..])
                    || name.ends_with(tail))
        }
    }
}

/// The settings that stop our parts from working: hooks switched off (`disableAllHooks`,
/// `hooksConfig.enabled`), our server left out of `mcp.allowed` or named in `mcp.excluded`.
fn blocked_by(settings: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if settings["disableAllHooks"] == Value::Bool(true)
        || settings["hooksConfig"]["enabled"] == Value::Bool(false)
    {
        out.push(
            "Qwen Code's hooks are switched off (disableAllHooks / hooksConfig.enabled)"
                .to_string(),
        );
    }
    let names = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let allowed = names(&settings["mcp"]["allowed"]);
    let excluded = names(&settings["mcp"]["excluded"]);
    if !allowed.is_empty() && !allowed.iter().any(|p| glob_matches(p, USE_SERVER)) {
        out.push(format!(
            "mcp.allowed does not list {USE_SERVER}, so Qwen Code does not start it"
        ));
    }
    if excluded.iter().any(|p| glob_matches(p, USE_SERVER)) {
        out.push(format!(
            "mcp.excluded names {USE_SERVER}, so Qwen Code does not start it"
        ));
    }
    out
}

/// Inspects Qwen Code's files.
pub fn inspect(setup: &Setup) -> Inspection {
    let paths = setup.qwen();
    let mut errors = Vec::new();
    let mut missing_binaries = Vec::new();
    let settings = read_json(&paths.settings_file, &mut errors);
    let mut server = |name: &str, profile: &str| -> PartState {
        let entry = &settings["mcpServers"][name];
        if entry.is_null() {
            PartState::Missing
        } else if !setup.ours().entry(entry) {
            PartState::Conflict("another program's entry has this name".to_string())
        } else {
            let command = entry["command"].as_str().unwrap_or_default();
            if !Path::new(command).exists() {
                missing_binaries.push(command.to_string());
            }
            if *entry == mcp_entry(setup, profile) {
                PartState::Installed
            } else {
                PartState::Outdated(format!("starts {command}"))
            }
        }
    };
    let use_server = server(USE_SERVER, "use");
    let develop_server = server(DEVELOP_SERVER, "develop");
    let ours = setup.ours();
    let hooks = HOOK_EVENTS
        .iter()
        .map(|(event, sub)| {
            let ours_here: Vec<&Value> = settings["hooks"][event]
                .as_array()
                .map(|groups| groups.iter().filter(|g| ours.hook_group(g)).collect())
                .unwrap_or_default();
            let state = match ours_here.as_slice() {
                [] => PartState::Missing,
                [one] if **one == hook_group(setup, sub) => PartState::Installed,
                [one] => PartState::Outdated(format!(
                    "runs {}",
                    one["hooks"][0]["command"].as_str().unwrap_or("?")
                )),
                _ => PartState::Outdated("installed more than once".to_string()),
            };
            (event.to_string(), state)
        })
        .collect();
    let language = crate::config::Config::load(&setup.data_dir)
        .map(|c| c.language())
        .unwrap_or_default();
    let block = match read_text(&paths.instruction_file) {
        Ok(Some(text)) => match find_block_with(
            &text,
            language,
            &crate::install::coexist::read_only_names(setup),
        ) {
            Ok(None) => PartState::Missing,
            Ok(Some(found)) if found.current => PartState::Installed,
            Ok(Some(found)) if found.known => {
                PartState::Outdated("written by an earlier version".to_string())
            }
            Ok(Some(found)) if found.intact => {
                PartState::Outdated("written by another version".to_string())
            }
            Ok(Some(_)) => PartState::Conflict("edited by hand".to_string()),
            Err(err) => PartState::Conflict(err),
        },
        Ok(None) => PartState::Missing,
        Err(err) => {
            errors.push(err);
            PartState::Missing
        }
    };
    Inspection {
        use_server,
        develop_server,
        hooks,
        block,
        errors,
        missing_binaries,
        blocked: blocked_by(&settings),
    }
}

/// Whether our SessionStart hook is installed as it should be (it delivers the start context).
pub fn start_hook_installed(setup: &Setup) -> bool {
    inspect(setup)
        .hooks
        .iter()
        .any(|(event, state)| event == "SessionStart" && *state == PartState::Installed)
}

/// The own memory as it is now: off when `memory.enableManagedAutoMemory` is false; switched
/// off by the user when install did not record it; asked about unless the user switched it
/// off.
pub fn own_memory_now(setup: &Setup) -> Result<crate::harnesses::agent::OwnMemoryNow, String> {
    let state = State::load_of(setup, Kind::Qwen)?;
    let path = &setup.qwen().settings_file;
    let settings = read_json(path, &mut Vec::new());
    let off = settings[MEMORY_CONTAINER].get(MEMORY_KEY) == Some(&Value::Bool(false));
    let recorded = state
        .file(path)
        .is_some_and(|entry| entry.contains_key(AUTO_MEMORY_RECORD));
    Ok(crate::harnesses::agent::OwnMemoryNow {
        on: !off,
        askable: !(off && !recorded),
        off_by_user: off && !recorded,
        answered: state.meta.contains_key("auto_memory_off"),
    })
}

/// When install switched the own memory off (its state records it): the settings file
/// uninstall switches it back in, and the report line (back to how it was while it is still
/// off; a value the user set since install stays).
pub fn own_memory_restored(setup: &Setup, state: &State) -> Option<(std::path::PathBuf, String)> {
    let path = setup.qwen().settings_file.clone();
    if !state
        .file(&path)
        .is_some_and(|entry| entry.contains_key(AUTO_MEMORY_RECORD))
    {
        return None;
    }
    let settings = read_json(&path, &mut Vec::new());
    let off_now = settings[MEMORY_CONTAINER].get(MEMORY_KEY) == Some(&Value::Bool(false));
    let name = Kind::Qwen.display_name();
    let line = if off_now {
        format!("{name}'s auto-memory: back to how it was before install")
    } else {
        format!("{name}'s auto-memory: kept as you set it after install")
    };
    Some((path, line))
}

/// The state of the own memory switch, for `status`.
fn auto_memory_state(setup: &Setup) -> String {
    let path = &setup.qwen().settings_file;
    let settings = read_json(path, &mut Vec::new());
    let ours = State::load_of(setup, Kind::Qwen).ok().is_some_and(|state| {
        state
            .file(path)
            .is_some_and(|entry| entry.contains_key(AUTO_MEMORY_RECORD))
    });
    match (settings[MEMORY_CONTAINER].get(MEMORY_KEY), ours) {
        (Some(Value::Bool(false)), true) => "off (memory.enableManagedAutoMemory: false, set by \
            install; uninstall exports every memory and switches it on again)"
            .to_string(),
        (Some(Value::Bool(false)), false) => {
            "off (memory.enableManagedAutoMemory: false, your own setting)".to_string()
        }
        _ => "on (Qwen Code writes its own memory files; they are not imported)".to_string(),
    }
}

/// How many transcripts Qwen Code has written, for `status`.
fn transcripts(setup: &Setup) -> usize {
    crate::harnesses::qwen::sessions::scan(&setup.qwen().projects).len()
}

/// The Qwen Code part of `status`.
pub fn status_lines(setup: &Setup) -> Vec<String> {
    let inspection = inspect(setup);
    let paths = setup.qwen();
    let mut lines = vec![
        "Qwen Code:".to_string(),
        format!("  configuration: {}", paths.qwen_home.display()),
    ];
    if let Some(program) =
        crate::harnesses::qwen::find_program(&paths.home, setup.search_path.as_deref())
    {
        lines.push(format!("  program: {}", program.display()));
    }
    lines.push(format!(
        "  MCP server {USE_SERVER} (use, {}): {}",
        paths.settings_file.display(),
        inspection.use_server.describe()
    ));
    lines.push(format!(
        "  MCP server {DEVELOP_SERVER}: {}",
        match &inspection.develop_server {
            PartState::Missing => "not registered (`graphersal-memory install --harness qwen \
                 --enable-develop` registers it)"
                .to_string(),
            other => other.describe(),
        }
    ));
    for (event, state) in &inspection.hooks {
        lines.push(format!(
            "  hook {event} ({}): {}",
            paths.settings_file.display(),
            state.describe()
        ));
    }
    lines.push(format!(
        "  rule block ({}): {}",
        paths.instruction_file.display(),
        inspection.block.describe()
    ));
    lines.push(format!(
        "  auto-memory ({}): {}",
        paths.settings_file.display(),
        auto_memory_state(setup)
    ));
    lines.push(
        "  headless command (summaries): `qwen -p` in a sandbox QWEN_HOME (the bench does not \
         run through Qwen Code yet)"
            .to_string(),
    );
    lines.push(format!(
        "  sessions: {} transcript(s) under {}",
        transcripts(setup),
        paths.projects.display()
    ));
    for why in &inspection.blocked {
        lines.push(format!("  problem: {why}"));
    }
    for error in &inspection.errors {
        lines.push(format!("  problem: {error}"));
    }
    if inspection.nothing_installed() {
        lines.push("  Not installed: run `graphersal-memory install --harness qwen`.".to_string());
    }
    lines
}

/// `doctor`'s checks of the Qwen Code installation (`project`: the current directory's, whose
/// own `.qwen/settings.json` may register the server a second time).
pub fn doctor(setup: &Setup, project: Option<&Path>) -> Vec<Finding> {
    let inspection = inspect(setup);
    let paths = setup.qwen();
    let reinstall = "run `graphersal-memory install --harness qwen`";
    let mut findings = vec![ok(format!(
        "Qwen Code: configuration {}",
        paths.qwen_home.display()
    ))];
    for error in &inspection.errors {
        findings.push(problem(
            format!("Qwen Code: {error}"),
            "fix the file by hand (Qwen Code cannot read it either), then run install again",
        ));
    }
    let check =
        |findings: &mut Vec<Finding>, what: String, state: &PartState, fix: &str| match state {
            PartState::Installed => findings.push(ok(format!("Qwen Code: {what}: installed"))),
            other => findings.push(problem(
                format!("Qwen Code: {what}: {}", other.describe()),
                fix.to_string(),
            )),
        };
    check(
        &mut findings,
        format!("MCP server {USE_SERVER}"),
        &inspection.use_server,
        reinstall,
    );
    match &inspection.develop_server {
        PartState::Missing => findings.push(ok(format!(
            "Qwen Code: MCP server {DEVELOP_SERVER}: off (not registered)"
        ))),
        state => check(
            &mut findings,
            format!("MCP server {DEVELOP_SERVER}"),
            state,
            "run `graphersal-memory install --harness qwen --enable-develop`, or \
             `graphersal-memory uninstall --harness qwen --disable-develop`",
        ),
    }
    for (event, state) in &inspection.hooks {
        check(&mut findings, format!("hook {event}"), state, reinstall);
    }
    check(
        &mut findings,
        format!("rule block {}", paths.instruction_file.display()),
        &inspection.block,
        "move your text out of the block or delete the block, then run install again",
    );
    for binary in &inspection.missing_binaries {
        findings.push(problem(
            format!("Qwen Code: the registered binary {binary} does not exist"),
            format!("{reinstall} from the binary you use now"),
        ));
    }
    for why in &inspection.blocked {
        findings.push(problem(
            format!("Qwen Code: {why}"),
            format!("change it in {}", paths.settings_file.display()),
        ));
    }
    if let Some(root) = project {
        for name in ["settings.json", "settings.local.json"] {
            let file = root.join(".qwen").join(name);
            let value = read_json(&file, &mut Vec::new());
            for server in [USE_SERVER, DEVELOP_SERVER] {
                if !value["mcpServers"][server].is_null() {
                    findings.push(problem(
                        format!(
                            "Qwen Code: {server} is also registered in {}; Qwen Code then \
                             starts the memory twice",
                            file.display()
                        ),
                        format!("remove it with `qwen mcp remove {server}` in that project"),
                    ));
                }
            }
        }
    }
    findings.push(ok(format!(
        "Qwen Code: {} transcript(s) under {}",
        transcripts(setup),
        paths.projects.display()
    )));
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs_match_names_the_way_a_settings_list_means() {
        assert!(glob_matches("graphersal-memory", "graphersal-memory"));
        assert!(glob_matches("graphersal-*", "graphersal-memory"));
        assert!(glob_matches("*", "anything"));
        assert!(glob_matches("*memory", "graphersal-memory"));
        assert!(!glob_matches("graphersal", "graphersal-memory"));
        assert!(!glob_matches("other-*", "graphersal-memory"));
    }

    #[test]
    fn settings_that_block_our_parts_are_named() {
        let blocked = |text: &str| blocked_by(&jsonedit::value_of(text).unwrap());
        assert!(blocked("{}").is_empty());
        assert_eq!(blocked(r#"{"disableAllHooks": true}"#).len(), 1);
        assert_eq!(blocked(r#"{"hooksConfig": {"enabled": false}}"#).len(), 1);
        assert_eq!(
            blocked(r#"{"mcp": {"excluded": ["graphersal-*"]}}"#).len(),
            1
        );
        assert_eq!(blocked(r#"{"mcp": {"allowed": ["git"]}}"#).len(), 1);
        assert!(blocked(r#"{"mcp": {"allowed": ["git", "graphersal-memory"]}}"#).is_empty());
    }

    #[test]
    fn the_rule_block_names_the_tools_as_qwen_code_does() {
        for block in [RULE_BLOCK, RULE_BLOCK_ANY] {
            assert!(block.contains("mcp__graphersal-memory__<function>"));
            assert!(block.contains("`memories`") && block.contains("`remember`"));
        }
        let text = block_text_with(Language::English, &[]);
        let found = find_block(&text, Language::English).unwrap().unwrap();
        assert!(found.intact && found.current);
        let any = find_block(&text, Language::Any).unwrap().unwrap();
        assert!(any.known && !any.current);
    }
}
