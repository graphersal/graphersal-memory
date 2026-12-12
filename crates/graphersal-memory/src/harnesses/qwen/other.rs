//! Qwen Code's part of other memory beside graphersal-memory (M15, `crate::install::coexist`):
//! its `settings.json` files, its own memory, the instruction files it loads, and how an entry
//! is switched off.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Qwen;
use crate::install::coexist::{BuiltIn, OtherMemory, Server, ServerSource};
use crate::install::{Setup, read_json};

impl OtherMemory for Qwen {
    /// `~/.qwen/settings.json` and the project's `.qwen/settings.json`
    /// (`.qwen/settings.local.json` too) `mcpServers`.
    fn server_sources(&self, _setup: &Setup, project: Option<&Path>) -> Vec<ServerSource> {
        let file = &self.paths.settings_file;
        let value = read_json(file, &mut Vec::new());
        let mut out = vec![ServerSource::of(file, &["mcpServers"], &value, None)];
        if let Some(root) = project {
            for name in ["settings.json", "settings.local.json"] {
                let file = root.join(".qwen").join(name);
                let value = read_json(&file, &mut Vec::new());
                out.push(ServerSource::of(
                    &file,
                    &["mcpServers"],
                    &value,
                    Some(root.display().to_string()),
                ));
            }
        }
        out
    }

    /// Its own memory, when it is on or has written something (the managed auto-memory).
    fn built_in(&self, _setup: &Setup) -> Option<BuiltIn> {
        let settings = read_json(&self.paths.settings_file, &mut Vec::new());
        let on = settings["memory"]["enableManagedAutoMemory"] != Value::Bool(false);
        let user_index = self.paths.qwen_home.join("memories").join("MEMORY.md");
        let written = user_index.is_file()
            && std::fs::read_to_string(&user_index).is_ok_and(|text| !text.trim().is_empty());
        (on || written).then(|| BuiltIn {
            harness: crate::harnesses::agent::Kind::Qwen,
            text: format!(
                "Qwen Code's auto-memory: {} (Markdown files under {}; not imported)",
                if on { "on" } else { "off" },
                self.paths.projects.display()
            ),
            entries: 0,
            notable: on,
        })
    }

    /// The global files it loads (`QWEN.md` and `AGENTS.md` of its home) other than ours are
    /// both listed; a project's `QWEN.md`, `AGENTS.md` and `.qwen/QWEN.local.md`.
    fn instruction_files(&self, _setup: &Setup, project: Option<&Path>) -> Vec<PathBuf> {
        let mut out = vec![
            self.paths.instruction_file.clone(),
            self.paths.qwen_home.join("AGENTS.md"),
        ];
        if let Some(root) = project {
            out.push(root.join("QWEN.md"));
            out.push(root.join("AGENTS.md"));
            out.push(root.join(".qwen").join("QWEN.local.md"));
        }
        out
    }

    /// An entry has no switched-off state: removed, and kept in the record.
    fn disable_edit(&self, server: &Server, text: &str) -> Result<Option<(String, Value)>, String> {
        crate::install::coexist::remove_entry(server, text)
    }

    fn off_by_hand(&self, server: &Server) -> String {
        format!("`qwen mcp remove {}`", server.name)
    }
}
