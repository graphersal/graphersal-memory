//! Claude Code (2.1.x): the `Harness` and its capabilities. Its files are `ClaudePaths`
//! (`crate::install`): `~/.claude.json`, `~/.claude/settings.json`, `~/.claude/CLAUDE.md`,
//! `~/.claude/projects/<encoded root>/memory/`, `~/.claude/rules/` (or `$CLAUDE_CONFIG_DIR`).
//! Its install parts still live in `crate::install` (with the shared wizard), its file-memory
//! import in `crate::memory::import`, its transcript parser in `crate::memory::transcript` and its hook in
//! `crate::memory::hook`.

pub mod bench;
pub mod desktop;
pub mod hook;
pub mod import;
pub mod install;
pub mod other;
pub mod sessions;
pub mod transcript;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::harnesses::agent::{
    Harness, HookHandler, Kind, OwnMemory, OwnMemoryNow, OwnMemoryQuestion,
};
use crate::harnesses::claude_code::install::ClaudePaths;
use crate::install::{Change, Finding, HarnessPlan, PlanInput, Setup, State};

/// Claude Code (2.1.x): `~/.claude.json`, `~/.claude/settings.json`, `~/.claude/CLAUDE.md`,
/// `~/.claude/projects/<encoded root>/memory/`, `~/.claude/rules/` (or `$CLAUDE_CONFIG_DIR`).
#[derive(Debug, Clone)]
pub struct ClaudeCode {
    paths: ClaudePaths,
}

impl ClaudeCode {
    /// Claude Code with its files at `paths`.
    pub fn new(paths: ClaudePaths) -> Self {
        Self { paths }
    }

    /// Its files.
    pub fn paths(&self) -> &ClaudePaths {
        &self.paths
    }

    /// `autoMemoryEnabled` in the user settings (Claude Code docs, "How Claude remembers your
    /// project", section "Enable or disable auto memory": the `/memory` toggle saves
    /// `autoMemoryEnabled` to `~/.claude/settings.json`).
    pub fn auto_memory_key(&self) -> Option<&'static str> {
        Some("autoMemoryEnabled")
    }
}

/// The file name of the exported global memories in Claude Code's user rules directory.
pub const GLOBAL_RULES_FILE: &str = "graphersal-memory-global.md";

impl Harness for ClaudeCode {
    fn kind(&self) -> Kind {
        Kind::ClaudeCode
    }

    /// On the search path, else `~/.local/bin/claude` (the native installer),
    /// `~/.claude/local/claude` (the old local install) or the desktop app's own
    /// ([`desktop::app_programs`]).
    fn find_program(&self, home: &Path, search: Option<&OsStr>) -> Option<PathBuf> {
        let path = match search {
            Some(path) => Some(path.to_os_string()),
            None => std::env::var_os("PATH"),
        };
        on_path(path).or_else(|| off_path(home))
    }

    fn config_roots(&self) -> Vec<PathBuf> {
        vec![
            self.paths.config_dir.clone(),
            self.paths.user_config.clone(),
        ]
    }

    fn has_our_parts(&self, setup: &Setup) -> bool {
        !crate::harnesses::claude_code::install::inspect(setup).nothing_installed()
    }

    fn plan(&self, setup: &Setup, input: &PlanInput<'_>) -> Result<HarnessPlan, String> {
        crate::harnesses::claude_code::install::claude_plan(setup, input)
    }

    fn removal(
        &self,
        setup: &Setup,
        state: &State,
        develop_only: bool,
        conflicts: &mut Vec<String>,
    ) -> Result<Vec<(Change, &'static str)>, String> {
        crate::harnesses::claude_code::install::claude_removal(
            setup,
            develop_only,
            state,
            conflicts,
        )
    }

    fn own_memory_restored(&self, setup: &Setup, state: &State) -> Option<(PathBuf, String)> {
        crate::harnesses::claude_code::install::claude_own_memory_restored(setup, state)
    }

    fn develop_on(&self, setup: &Setup) -> bool {
        crate::harnesses::claude_code::install::claude_develop_on(setup)
    }

    fn has_sessions(&self) -> bool {
        self.paths.projects.is_dir()
    }

    #[cfg(test)]
    fn user_files(&self, home: &Path) {
        fixture::user_files(home);
    }

    fn hook(&self) -> Option<&dyn HookHandler> {
        Some(self)
    }

    fn bench(&self) -> Option<std::sync::Arc<dyn crate::bench::BenchSupport>> {
        Some(std::sync::Arc::new(self.clone()))
    }

    fn memory_dirs(&self) -> Result<Vec<crate::memory::import::MemoryDir>, String> {
        import::scan(&self.paths.projects)
    }

    fn start_hook_installed(&self, _setup: &Setup) -> bool {
        install::claude_start_hook_installed(&self.paths)
    }

    fn own_memory(&self) -> Option<&dyn OwnMemory> {
        Some(self)
    }

    fn other_memory(&self) -> Option<&dyn crate::install::coexist::OtherMemory> {
        Some(self)
    }

    fn status_lines(&self, setup: &Setup) -> Vec<String> {
        crate::harnesses::claude_code::install::status_lines(setup)
    }

    fn doctor(&self, setup: &Setup, _project: Option<&Path>) -> Vec<Finding> {
        crate::harnesses::claude_code::install::claude_doctor(setup)
    }

    fn mcp_config_file(&self) -> &Path {
        &self.paths.user_config
    }

    fn mcp_servers_key(&self) -> &'static str {
        "mcpServers"
    }

    /// `{"type": "stdio", "command", "args", "env": {}}` (Claude Code docs, "Connect Claude
    /// Code to tools via MCP": the user-scope `mcpServers` of `~/.claude.json`).
    fn mcp_entry(&self, exe: &Path, args: &[String]) -> Value {
        json!({"type": "stdio", "command": exe.display().to_string(), "args": args, "env": {}})
    }

    fn remove_server_hint(&self, name: &str) -> String {
        format!("`claude mcp remove -s user {name}`")
    }

    fn settings_file(&self) -> &Path {
        &self.paths.settings
    }

    fn instruction_file(&self) -> &Path {
        &self.paths.instructions
    }

    fn projects_dir(&self) -> &Path {
        &self.paths.projects
    }

    fn has_file_memory(&self) -> bool {
        true
    }

    fn memory_dir(&self, root: &Path) -> PathBuf {
        self.paths
            .projects
            .join(crate::harnesses::claude_code::import::claude_slug(
                &root.display().to_string(),
            ))
            .join("memory")
    }

    /// `~/.claude/rules/graphersal-memory-global.md`: Claude Code loads every file of the user
    /// rules directory in every project, and nobody else writes this file (the managed block
    /// of `CLAUDE.md` is not used: uninstall removes it).
    fn global_memory_file(&self) -> PathBuf {
        self.paths.config_dir.join("rules").join(GLOBAL_RULES_FILE)
    }
}

/// `claude` in a directory of `path` (a `PATH` value).
fn on_path(path: Option<std::ffi::OsString>) -> Option<PathBuf> {
    path.iter()
        .flat_map(std::env::split_paths)
        .flat_map(|dir| ["claude", "claude.exe", "claude.cmd"].map(|name| dir.join(name)))
        .find(|p| p.is_file())
}

/// `claude` in a known place off `PATH`: the native installer's, the old local install's, then
/// the desktop app's newest.
fn off_path(home: &Path) -> Option<PathBuf> {
    [
        home.join(".local").join("bin").join("claude"),
        home.join(".claude").join("local").join("claude"),
    ]
    .into_iter()
    .chain(desktop::app_programs(home))
    .find(|p| p.is_file())
}

/// The program a command's bare `claude` runs: `None` (as it is) when `path` has one, else the
/// first known place off `PATH` ([`off_path`]). A daemon started by the desktop app has the
/// app's short `PATH`, without `~/.local/bin`, and a user of the app may have no `claude` but
/// the app's.
pub fn bare_program(home: Option<&Path>, path: Option<std::ffi::OsString>) -> Option<PathBuf> {
    if on_path(path).is_some() {
        return None;
    }
    off_path(home?)
}

/// Claude Code's start context: none in the MCP instructions when our SessionStart hook
/// delivers it, else the short one (Claude Code cuts a server's instructions).
pub fn start_context(hook: bool) -> crate::runtime::protocol::StartContextMode {
    if hook {
        crate::runtime::protocol::StartContextMode::None
    } else {
        crate::runtime::protocol::StartContextMode::Short
    }
}

impl HookHandler for ClaudeCode {
    /// The memory files of the session's project imported, the indexing queued, the start
    /// context at the start. Claude Code's hooks run by Cursor (its third-party hooks) do
    /// nothing: the Cursor hooks do Cursor's part.
    fn run(
        &self,
        setup: &Setup,
        event: crate::memory::hook::HookEvent,
        input: Vec<u8>,
        stdout: &mut dyn std::io::Write,
        stderr: &mut dyn std::io::Write,
    ) -> u8 {
        if crate::harnesses::cursor::hook::is_cursor_input(&String::from_utf8_lossy(&input)) {
            let _ = writeln!(
                stderr,
                "graphersal-memory hook: run by Cursor for Claude Code's settings; nothing to do \
                 (graphersal-memory's own Cursor hooks handle Cursor: `graphersal-memory install \
                 --harness cursor`)"
            );
            return 0;
        }
        hook::run_with_context(
            event,
            Ok(self.paths.clone()),
            setup.data_dir.clone(),
            Box::new(crate::commands::daemon_connector(setup)),
            Some(crate::commands::hook_enqueue(setup)),
            Some(crate::commands::start_fetch(setup, Kind::ClaudeCode)),
            std::io::Cursor::new(input),
            stdout,
            stderr,
        )
    }
}

impl OwnMemory for ClaudeCode {
    /// The auto-memory: off when `autoMemoryEnabled` is false; asked about unless the user
    /// switched it off themselves.
    fn now(&self, setup: &Setup) -> Result<OwnMemoryNow, String> {
        crate::harnesses::claude_code::install::claude_own_memory_now(setup)
    }

    fn question(&self, setup: &Setup, start_sentence: &str) -> OwnMemoryQuestion {
        let name = self.display_name();
        OwnMemoryQuestion {
            title: format!("{name}'s auto-memory"),
            lines: vec![
                format!(
                    "{name} also writes its own memory files and loads them into every session;"
                ),
                "with graphersal-memory both would keep the same facts twice.".to_string(),
                start_sentence.to_string(),
                crate::harnesses::claude_code::install::NOTHING_IS_LOST.to_string(),
            ],
            yes: format!(
                "switch it off ({} false in {})",
                self.auto_memory_key().unwrap_or_default(),
                setup.show(&self.settings_file().display().to_string())
            ),
            no: "keep it on (the files it writes are imported at each session start)".to_string(),
        }
    }

    fn also(&self, setup: &Setup) -> Vec<String> {
        vec![format!(
            "The same answer switches {}'s auto-memory off ({} in {}).",
            self.display_name(),
            self.auto_memory_key().unwrap_or_default(),
            setup.show(&self.settings_file().display().to_string())
        )]
    }

    fn recap_title(&self) -> Option<&'static str> {
        Some("Auto-memory")
    }
}

/// Claude Code's `claude -p` (its flags added by `crate::memory::summaries::harness_args`).
pub struct ClaudeHeadless;

impl crate::harnesses::headless::Headless for ClaudeHeadless {
    fn matches(&self, command: &[String]) -> bool {
        command.first().is_some_and(|program| {
            Path::new(program)
                .file_stem()
                .is_some_and(|stem| stem == "claude")
        })
    }

    fn default_command(&self) -> Option<&'static str> {
        Some(crate::config::DEFAULT_HARNESS_COMMAND)
    }

    /// A bare `claude` not on `PATH` runs from a known place ([`bare_program`]).
    fn summaries_run(
        &self,
        mut args: Vec<String>,
        _work_dir: &Path,
        user_env: crate::harnesses::headless::UserEnv<'_>,
    ) -> Result<crate::harnesses::headless::Prepared, String> {
        if args.first().is_some_and(|program| program == "claude") {
            let env = |name: &str| match user_env {
                Some(env) => env(name),
                None => std::env::var(name).ok(),
            };
            let home = crate::runtime::store::home_dir(&env).ok();
            let path = env("PATH").map(std::ffi::OsString::from);
            if let Some(program) = bare_program(home.as_deref(), path) {
                args[0] = program.display().to_string();
            }
        }
        Ok((args, Vec::new()))
    }

    fn bench_command(&self) -> Option<&'static str> {
        Some("claude -p")
    }
}

/// What the conformance tests (`crate::harnesses::conformance_tests`) and the install tests start from: a
/// home with Claude Code's configuration as a user has it (their own entries, comments, rules).
#[cfg(test)]
pub(crate) mod fixture {
    use std::path::Path;

    /// A home with Claude Code files in an unusual but valid formatting.
    pub(crate) fn user_files(home: &Path) {
        std::fs::write(
            home.join(".claude.json"),
            "{\"numStartups\": 3, \"theme\":\"dark\",\n \"mcpServers\": {\"other\": {\"command\":\"x\",\"args\":[]}}}\n",
        )
        .unwrap();
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(
            home.join(".claude").join("settings.json"),
            "{\n    \"model\": \"opus\",\n    \"hooks\": {\n        \"SessionStart\": [\n            {\"hooks\": [{\"type\": \"command\", \"command\": \"echo mine\"}]}\n        ]\n    }\n}",
        )
        .unwrap();
        std::fs::write(
            home.join(".claude").join("CLAUDE.md"),
            "# My rules\n\nBe brief.",
        )
        .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    #[test]
    fn claude_code_names_its_files() {
        let paths =
            ClaudePaths::resolve(&|name| (name == "HOME").then(|| "/h".to_string())).unwrap();
        let agent = ClaudeCode::new(paths);
        assert_eq!(agent.id(), "claude-code");
        assert_eq!(agent.settings_file(), Path::new("/h/.claude/settings.json"));
        assert_eq!(
            agent.memory_dir(Path::new("/w/my app")),
            PathBuf::from("/h/.claude/projects/-w-my-app/memory")
        );
        assert_eq!(
            agent.global_memory_file(),
            PathBuf::from("/h/.claude/rules/graphersal-memory-global.md")
        );
        assert_eq!(agent.auto_memory_key(), Some("autoMemoryEnabled"));
    }

    #[test]
    fn a_bare_claude_runs_from_a_known_place_when_path_has_none() {
        use crate::harnesses::headless::Headless;
        let home = crate::runtime::mcp_tests::TempDir::new("claude-bare-home");
        let bin = crate::runtime::mcp_tests::TempDir::new("claude-bare-bin");
        let app = home
            .path()
            .join("Library")
            .join("Application Support")
            .join("Claude")
            .join("claude-code")
            .join("2.1.326")
            .join("b")
            .join("claude.app")
            .join("Contents")
            .join("MacOS");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("claude"), "").unwrap();
        let home_text = home.path().display().to_string();
        let bin_text = bin.path().display().to_string();
        let run = |command: &[&str]| {
            let env = |name: &str| match name {
                "HOME" | "USERPROFILE" => Some(home_text.clone()),
                "PATH" => Some(bin_text.clone()),
                _ => None,
            };
            let args = command.iter().map(|s| s.to_string()).collect();
            ClaudeHeadless
                .summaries_run(args, home.path(), Some(&env))
                .unwrap()
                .0
        };
        // Only the desktop app's: it runs.
        assert_eq!(
            run(&["claude", "-p"])[0],
            app.join("claude").display().to_string()
        );
        // The native installer's comes before the app's.
        let local = home.path().join(".local").join("bin");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join("claude"), "").unwrap();
        assert_eq!(
            run(&["claude", "-p"])[0],
            local.join("claude").display().to_string()
        );
        // On PATH, or a path the user wrote: as it is.
        std::fs::write(bin.path().join("claude"), "").unwrap();
        assert_eq!(run(&["claude", "-p"]), vec!["claude", "-p"]);
        assert_eq!(run(&["/opt/claude", "-p"])[0], "/opt/claude");
        assert_eq!(
            ClaudeCode::new(
                ClaudePaths::resolve(&|name| (name == "HOME").then(|| home_text.clone())).unwrap()
            )
            .find_program(home.path(), Some(bin.path().as_os_str())),
            Some(bin.path().join("claude"))
        );
    }
}
