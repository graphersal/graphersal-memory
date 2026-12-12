//! Qwen Code (`qwen`, `@qwen-code/qwen-code`), verified by a live run of 0.29.10 against an
//! OpenAI-compatible server (LM Studio) in an isolated `QWEN_HOME`, and against the bundle's
//! source of that version (`ai/qwen-code.md` has the notes; `docs/qwen-live-check.md` is the
//! checklist of what is still open). Each fact below names how it was seen.
//!
//! - **Home**: `$QWEN_HOME` (bundle `Storage.getGlobalQwenDir`; blank = unset, `~` expanded,
//!   a relative one ignored) else `~/.qwen`. `QWEN_RUNTIME_DIR` moves only the debug and
//!   runtime files. Everything of ours lives in `<home>/settings.json`, which is JSONC (a
//!   comment in it was read), and in `<home>/QWEN.md`.
//! - **MCP servers**: `mcpServers` in `settings.json` (`qwen mcp list` shows them, the run's
//!   `system/init` reports `mcp_servers`). A stdio entry has `command`, `args`, `env`; there is
//!   no per-server switched-off state, so the develop server is not registered until
//!   `install --enable-develop`. The model sees the tools as `mcp__<server>__<function>`
//!   (`mcp__graphersal-memory__remember`). By default MCP tools are *deferred*: not in the
//!   model's tool list, only reachable through the built-in `tool_search` and `tool_call`, which
//!   a small model often fails at; the entry key `alwaysLoadTools: true` puts them in the list
//!   (seen in the logged request), so the `use` entry has it. A headless `-p` run refuses an MCP
//!   tool that is not allowed (`--allowed-tools 'mcp__graphersal-memory__*'`); install never
//!   writes `trust` or a permission rule (the approval stays the user's).
//! - **Instructions**: `~/.qwen/QWEN.md` and `~/.qwen/AGENTS.md` both reach the model (a probe
//!   word in each was answered). The managed rule block goes into `QWEN.md`.
//! - **Hooks**: `hooks.<Event>` groups in `settings.json`, the shape of Claude Code's. A user
//!   SessionStart hook ran in `-p` with no approval step; its input has `session_id`,
//!   `transcript_path`, `cwd`, `source`, `model`; its plain stdout reaches the model (so does
//!   `hookSpecificOutput.additionalContext`). SessionEnd fires when an interactive session
//!   exits, on `/clear` and when the ACP server ends, not in `-p` (bundle); the end of a session
//!   is then the end of the MCP connection (the shim) or the idle time.
//! - **Sessions**: `<home>/projects/<cwd, `/` replaced by `-`>/chats/<session id>.jsonl`, one
//!   JSON record per line (`crate::harnesses::qwen::sessions`).
//! - **Own memory**: `memory.enableManagedAutoMemory` (default on). While it is on, a run starts
//!   a second model call after the answer (`managed-auto-memory-extractor`); `--bare` and
//!   `--safe-mode` force it off.
//! - **Headless runs** (`qwen -p ... -o json`, the prompt on stdin): the answer is a JSON array
//!   whose last element is the `result` (`result`, `usage`, `is_error`). The summaries run in a
//!   `QWEN_HOME` of their own with the user's model settings and login, no MCP servers, hooks
//!   or memory, `--chat-recording=false --approval-mode plan` (nothing is recorded; a probe run
//!   left no transcript). The bench does not run through Qwen Code yet.

pub mod hook;
pub mod install;
pub mod other;
#[cfg(test)]
mod qwen_tests;
pub mod sessions;

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::harnesses::agent::{
    Harness, HookHandler, Kind, OwnMemory, OwnMemoryNow, OwnMemoryQuestion,
};

/// The environment variable that moves the Qwen Code home.
pub const HOME_ENV: &str = "QWEN_HOME";

/// The settings file in the Qwen Code home.
pub const SETTINGS_FILE: &str = "settings.json";

/// The instruction file in the Qwen Code home (the managed rule block goes into it).
pub const INSTRUCTION_FILE: &str = "QWEN.md";

/// How long Qwen Code lets a hook run (seconds, per its hooks documentation; the hook itself
/// stops earlier).
pub const HOOK_TIMEOUT_SECS: u64 = 30;

/// The headless command the summaries use when Qwen Code is the harness installed.
pub const DEFAULT_HEADLESS_COMMAND: &str = "qwen";

/// What a summaries run is asked on the command line (the request itself is on stdin, which
/// Qwen Code appends the `-p` text to).
pub const PROMPT_STUB: &str = "Answer the request above exactly as it asks.";

/// Why the bench does not run through Qwen Code (yet).
pub const NO_BENCH: &str = "The bench through Qwen Code is planned: its arms need sandboxes \
    with their own MCP configuration and a model login copied into them.";

/// Where Qwen Code keeps its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QwenPaths {
    /// The home directory of the user.
    pub home: PathBuf,
    /// The Qwen Code home: `$QWEN_HOME` or `~/.qwen`.
    pub qwen_home: PathBuf,
    /// Whether `$QWEN_HOME` moved it.
    pub explicit_home: bool,
    /// `<qwen home>/settings.json`.
    pub settings_file: PathBuf,
    /// `<qwen home>/.env`: the model's base URL and key.
    pub env_file: PathBuf,
    /// `<qwen home>/QWEN.md`.
    pub instruction_file: PathBuf,
    /// `<qwen home>/projects`: the sessions and the memory of each project.
    pub projects: PathBuf,
    /// Where `uninstall` exports the memories as Markdown.
    pub export_dir: PathBuf,
}

/// `value` as a path: `~` and `~/...` expanded, anything else as it is.
fn expand(value: &str, home: &Path) -> PathBuf {
    match value.strip_prefix("~/").or(value.strip_prefix("~\\")) {
        Some(rest) => rest
            .split(['/', '\\'])
            .filter(|part| !part.is_empty())
            .fold(home.to_path_buf(), |path, part| path.join(part)),
        None if value == "~" => home.to_path_buf(),
        None => PathBuf::from(value),
    }
}

impl QwenPaths {
    /// Resolves the paths from the environment (`env` reads one variable): the home directory
    /// ([`crate::runtime::store::home_dir`]) and `QWEN_HOME`.
    pub fn resolve(env: &dyn Fn(&str) -> Option<String>) -> Result<Self, String> {
        let home = crate::runtime::store::home_dir(env)?;
        let explicit = env(HOME_ENV)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(|value| expand(&value, &home))
            .filter(|dir| dir.is_absolute());
        Ok(Self::with(home, explicit))
    }

    /// The paths of a home directory without environment overrides (tests).
    #[cfg(test)]
    pub fn of_home(home: &Path) -> Self {
        Self::with(home.to_path_buf(), None)
    }

    fn with(home: PathBuf, explicit: Option<PathBuf>) -> Self {
        let explicit_home = explicit.is_some();
        let qwen_home = explicit.unwrap_or_else(|| home.join(".qwen"));
        Self {
            settings_file: qwen_home.join(SETTINGS_FILE),
            env_file: qwen_home.join(".env"),
            instruction_file: qwen_home.join(INSTRUCTION_FILE),
            projects: qwen_home.join("projects"),
            export_dir: home.join("graphersal-memory-export").join("qwen"),
            explicit_home,
            qwen_home,
            home,
        }
    }
}

/// Qwen Code's program on `search_path` (`None`: this process's `PATH`), and where npm and the
/// common version managers put global programs when it is not on it.
pub fn find_program(home: &Path, search_path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let path = match search_path {
        Some(path) => Some(path.to_os_string()),
        None => std::env::var_os("PATH"),
    };
    let mut dirs: Vec<PathBuf> = path.iter().flat_map(std::env::split_paths).collect();
    if search_path.is_none() {
        for parts in [
            &[".npm-global", "bin"][..],
            &[".local", "bin"],
            &[".volta", "bin"],
            &[".bun", "bin"],
            &["AppData", "Roaming", "npm"],
        ] {
            dirs.push(
                parts
                    .iter()
                    .fold(home.to_path_buf(), |d, part| d.join(part)),
            );
        }
    }
    let names = ["qwen", "qwen.exe", "qwen.cmd"];
    dirs.iter()
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|candidate| candidate.is_file())
}

/// Whether `command` runs Qwen Code's CLI.
pub fn is_qwen(command: &[String]) -> bool {
    command.first().is_some_and(|program| {
        Path::new(program)
            .file_stem()
            .is_some_and(|stem| stem == "qwen")
    })
}

/// Qwen Code's start context: none in the MCP instructions when our SessionStart hook delivers
/// it, else the short one (whether Qwen Code shows a server's instructions at all is not
/// verified).
pub fn start_context(hook: bool) -> crate::runtime::protocol::StartContextMode {
    if hook {
        crate::runtime::protocol::StartContextMode::None
    } else {
        crate::runtime::protocol::StartContextMode::Short
    }
}

/// The base URL a Qwen Code command names (`--openai-base-url X` or `--openai-base-url=X`).
fn base_url_of(command: &[String]) -> Option<String> {
    command
        .windows(2)
        .find(|pair| pair[0] == "--openai-base-url")
        .map(|pair| pair[1].clone())
        .or_else(|| {
            command
                .iter()
                .find_map(|arg| arg.strip_prefix("--openai-base-url=").map(str::to_string))
        })
}

/// Whether `url` names a server on this machine or its local network (a model that costs
/// nothing): `localhost`, `127.*`, `::1`, `10.*`, `192.168.*`, `172.16-31.*`, `*.local`.
pub fn is_local_url(url: &str) -> bool {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or_default();
    let host = if let Some(inner) = authority.strip_prefix('[') {
        inner.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    }
    .to_ascii_lowercase();
    let octets: Vec<u8> = host
        .split('.')
        .map_while(|part| part.parse::<u8>().ok())
        .collect();
    host == "localhost"
        || host == "::1"
        || host.ends_with(".local")
        || (octets.len() == 4
            && (octets[0] == 127
                || octets[0] == 10
                || (octets[0] == 192 && octets[1] == 168)
                || (octets[0] == 172 && (16..=31).contains(&octets[1]))))
}

/// Whether a Qwen Code command runs a model on this machine or its network (costs nothing):
/// it names a local `--openai-base-url`. A local server named only in `settings.json` or
/// `.env` is not seen, so its runs count the estimate against the budget (name it in the
/// command to count $0).
pub fn local_model(command: &[String]) -> bool {
    is_qwen(command) && base_url_of(command).is_some_and(|url| is_local_url(&url))
}

/// The arguments of a headless Qwen Code run: `command`, plus `-p` (the request is on stdin),
/// `-o json` (the events as one JSON array), `--chat-recording=false` (nothing is saved) and
/// `--approval-mode plan` (no file or shell action), each unless the command has it.
pub fn exec_args(command: &[String]) -> Vec<String> {
    let has = |names: &[&str]| {
        command.iter().any(|arg| {
            names
                .iter()
                .any(|name| arg == name || arg.starts_with(&format!("{name}=")))
        })
    };
    let mut args = command.to_vec();
    if !has(&["-p", "--prompt", "-i", "--prompt-interactive"]) {
        args.extend(["-p".to_string(), PROMPT_STUB.to_string()]);
    }
    if !has(&["-o", "--output-format"]) {
        args.extend(["-o".to_string(), "json".to_string()]);
    }
    if !has(&["--chat-recording"]) {
        args.push("--chat-recording=false".to_string());
    }
    if !has(&["--approval-mode", "-y", "--yolo"]) {
        args.extend(["--approval-mode".to_string(), "plan".to_string()]);
    }
    args
}

/// The settings of a headless sandbox: the user's model settings (`security.auth`, `model`,
/// `modelProviders`, `env`, `proxy`) and nothing else: no MCP servers, no hooks, no memory.
/// `user_settings` is the user's file (JSONC).
pub fn sandbox_settings(user_settings: Option<&str>) -> String {
    let parsed = user_settings
        .and_then(|text| crate::install::jsonedit::value_of(text).ok())
        .unwrap_or(Value::Null);
    let mut out = serde_json::Map::new();
    for key in ["security", "model", "modelProviders", "env", "proxy"] {
        if !parsed[key].is_null() {
            out.insert(key.to_string(), parsed[key].clone());
        }
    }
    out.insert(
        "memory".to_string(),
        json!({"enableManagedAutoMemory": false}),
    );
    format!(
        "{}\n",
        serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_else(|_| "{}".to_string())
    )
}

/// Builds a headless sandbox in `dir` (its `QWEN_HOME`): `settings` as `settings.json`, copies
/// of the user's `.env` and login (`oauth_creds.json`) when they exist (read, never changed).
/// Returns the environment of the runs.
pub fn build_sandbox(
    dir: &Path,
    settings: &str,
    user_env_file: Option<&Path>,
    user_login: Option<&Path>,
) -> Result<Vec<(String, String)>, String> {
    std::fs::create_dir_all(dir)
        .map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
    crate::fsutil::write_atomic(&dir.join(SETTINGS_FILE), settings.as_bytes())?;
    for (source, name) in [(user_env_file, ".env"), (user_login, "oauth_creds.json")] {
        if let Some(source) = source.filter(|source| source.is_file()) {
            let target = dir.join(name);
            std::fs::copy(source, &target)
                .map_err(|err| format!("cannot copy {}: {err}", source.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600));
            }
        }
    }
    Ok(vec![
        (HOME_ENV.into(), dir.display().to_string()),
        (crate::memory::summaries::HOOK_ENV.into(), "off".into()),
    ])
}

/// The JSON array of `qwen -o json` found in `stdout` (a warning may come before it).
fn events_in(stdout: &str) -> Option<Vec<Value>> {
    if let Ok(Value::Array(events)) = serde_json::from_str::<Value>(stdout.trim()) {
        return Some(events);
    }
    let start = stdout.match_indices("[{").map(|(i, _)| i).find(|i| {
        serde_json::from_str::<Value>(stdout[*i..].trim()).is_ok_and(|value| value.is_array())
    })?;
    match serde_json::from_str::<Value>(stdout[start..].trim()) {
        Ok(Value::Array(events)) => Some(events),
        _ => None,
    }
}

/// `qwen -o json`'s events turned into the object `claude -p --output-format json` answers
/// (what the summaries read): `result`, `usage`, `is_error`, `num_turns`, `structured_output`
/// (the JSON object in the answer). Qwen Code reports no cost: `total_cost_usd` is 0 for a
/// local model (`local`) and absent otherwise (the caller then counts its estimate).
pub fn normalize_exec_output(stdout: &str, local: bool) -> Value {
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    let events = events_in(stdout);
    let result = events
        .iter()
        .flatten()
        .rfind(|event| event["type"] == "result");
    let mut value = json!({"type": "result", "num_turns": 1});
    if local {
        value["total_cost_usd"] = json!(0.0);
    }
    let Some(result) = result else {
        value["is_error"] = json!(true);
        value["result"] = json!(if events.is_none() {
            "qwen answered no JSON events"
        } else {
            "qwen answered no result"
        });
        value["usage"] = json!({"input_tokens": 0, "output_tokens": 0});
        return value;
    };
    value["num_turns"] = result["num_turns"].clone();
    value["usage"] = json!({
        "input_tokens": n(&result["usage"]["input_tokens"]),
        "output_tokens": n(&result["usage"]["output_tokens"]),
    });
    let text = result["result"].as_str().unwrap_or_default();
    if result["is_error"] == true || text.trim().is_empty() {
        value["is_error"] = json!(true);
        value["result"] = json!(
            result["error"]["message"]
                .as_str()
                .filter(|m| !m.is_empty())
                .unwrap_or("qwen answered no text")
        );
    } else {
        value["is_error"] = json!(false);
        if let Some(object) = crate::memory::summaries::json_in(text).filter(Value::is_object) {
            value["structured_output"] = object;
        }
        value["result"] = json!(text);
    }
    value
}

/// Qwen Code, as the installation sees it.
#[derive(Debug, Clone)]
pub struct Qwen {
    paths: QwenPaths,
}

impl Qwen {
    /// Qwen Code with its files at `paths`.
    pub fn new(paths: QwenPaths) -> Self {
        Self { paths }
    }

    /// Its files.
    pub fn paths(&self) -> &QwenPaths {
        &self.paths
    }
}

impl HookHandler for Qwen {
    /// The session's transcript queued for the indexing; the start answer is the start line and
    /// the start context of the session's directory.
    fn run(
        &self,
        setup: &crate::install::Setup,
        event: crate::memory::hook::HookEvent,
        input: Vec<u8>,
        stdout: &mut dyn std::io::Write,
        stderr: &mut dyn std::io::Write,
    ) -> u8 {
        hook::run_qwen_with_context(
            event,
            self.paths.projects.clone(),
            Some(crate::commands::hook_enqueue(setup)),
            Some(crate::commands::start_fetch(setup, Kind::Qwen)),
            std::io::Cursor::new(input),
            stdout,
            stderr,
        )
    }
}

impl OwnMemory for Qwen {
    fn now(&self, setup: &crate::install::Setup) -> Result<OwnMemoryNow, String> {
        install::own_memory_now(setup)
    }

    fn question(&self, setup: &crate::install::Setup, start_sentence: &str) -> OwnMemoryQuestion {
        let name = self.display_name();
        OwnMemoryQuestion {
            title: format!("{name}'s auto-memory"),
            lines: vec![
                format!(
                    "{name} also writes its own memory files and loads them into every session \
                     (with a second model call after each run);"
                ),
                "with graphersal-memory both would keep the same facts twice.".to_string(),
                start_sentence.to_string(),
                install::NOTHING_IS_LOST.to_string(),
            ],
            yes: format!(
                "switch it off (memory.enableManagedAutoMemory false in {})",
                setup.show(&self.paths.settings_file.display().to_string())
            ),
            no: "keep it on".to_string(),
        }
    }

    fn also(&self, setup: &crate::install::Setup) -> Vec<String> {
        vec![format!(
            "The same answer switches {}'s auto-memory off (memory.enableManagedAutoMemory in {}).",
            self.display_name(),
            setup.show(&self.paths.settings_file.display().to_string())
        )]
    }

    fn recap_title(&self) -> Option<&'static str> {
        Some("Qwen Code's auto-memory")
    }
}

impl Harness for Qwen {
    fn kind(&self) -> Kind {
        Kind::Qwen
    }

    fn find_program(&self, home: &Path, search: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
        find_program(home, search)
    }

    fn config_roots(&self) -> Vec<PathBuf> {
        vec![self.paths.qwen_home.clone()]
    }

    fn has_our_parts(&self, setup: &crate::install::Setup) -> bool {
        !install::inspect(setup).nothing_installed()
    }

    fn develop_on(&self, setup: &crate::install::Setup) -> bool {
        install::inspect(setup).develop_server != crate::install::PartState::Missing
    }

    fn start_hook_installed(&self, setup: &crate::install::Setup) -> bool {
        install::start_hook_installed(setup)
    }

    fn hook(&self) -> Option<&dyn HookHandler> {
        Some(self)
    }

    fn own_memory(&self) -> Option<&dyn OwnMemory> {
        Some(self)
    }

    fn own_memory_restored(
        &self,
        setup: &crate::install::Setup,
        state: &crate::install::State,
    ) -> Option<(PathBuf, String)> {
        install::own_memory_restored(setup, state)
    }

    fn other_memory(&self) -> Option<&dyn crate::install::coexist::OtherMemory> {
        Some(self)
    }

    fn export_hint(&self) -> String {
        "to give the agent a file, paste it into ~/.qwen/QWEN.md or a project's QWEN.md, or \
         import it with `@<path>` in one of them"
            .to_string()
    }

    #[cfg(test)]
    fn user_files(&self, home: &Path) {
        fixture::user_files(home);
    }

    fn has_sessions(&self) -> bool {
        self.paths.projects.is_dir()
    }

    fn status_lines(&self, setup: &crate::install::Setup) -> Vec<String> {
        install::status_lines(setup)
    }

    fn doctor(
        &self,
        setup: &crate::install::Setup,
        project: Option<&Path>,
    ) -> Vec<crate::install::Finding> {
        install::doctor(setup, project)
    }

    fn removal(
        &self,
        setup: &crate::install::Setup,
        state: &crate::install::State,
        develop_only: bool,
        conflicts: &mut Vec<String>,
    ) -> Result<Vec<(crate::install::Change, &'static str)>, String> {
        install::removal(setup, state, develop_only, conflicts)
    }

    fn plan(
        &self,
        setup: &crate::install::Setup,
        input: &crate::install::PlanInput<'_>,
    ) -> Result<crate::install::HarnessPlan, String> {
        install::plan(setup, input)
    }

    fn mcp_config_file(&self) -> &Path {
        &self.paths.settings_file
    }

    fn mcp_servers_key(&self) -> &'static str {
        "mcpServers"
    }

    /// `{"command", "args", "env": {GRAPHERSAL_MEMORY_HARNESS: "qwen"}, "alwaysLoadTools":
    /// true}`: the harness id tells the shim which sessions are its own; `alwaysLoadTools` keeps
    /// the tools out of Qwen Code's deferred `tool_search` detour.
    fn mcp_entry(&self, exe: &Path, args: &[String]) -> Value {
        json!({
            "command": exe.display().to_string(),
            "args": args,
            "env": {crate::runtime::shim::HARNESS_ENV: Kind::Qwen.id()},
            "alwaysLoadTools": true,
        })
    }

    fn remove_server_hint(&self, name: &str) -> String {
        format!("`qwen mcp remove {name}`")
    }

    fn settings_file(&self) -> &Path {
        &self.paths.settings_file
    }

    fn instruction_file(&self) -> &Path {
        &self.paths.instruction_file
    }

    fn projects_dir(&self) -> &Path {
        &self.paths.projects
    }

    fn has_file_memory(&self) -> bool {
        false
    }

    /// `~/graphersal-memory-export/qwen/<encoded root>/`.
    fn memory_dir(&self, root: &Path) -> PathBuf {
        self.paths
            .export_dir
            .join(crate::harnesses::claude_code::import::claude_slug(
                &root.display().to_string(),
            ))
    }

    fn global_memory_file(&self) -> PathBuf {
        self.paths.export_dir.join("global.md")
    }
}

/// Qwen Code's headless runs (`crate::harnesses::headless::Headless`): `qwen -p ... -o json`
/// in a sandbox `QWEN_HOME`.
pub struct HeadlessRun;

impl crate::harnesses::headless::Headless for HeadlessRun {
    fn matches(&self, command: &[String]) -> bool {
        is_qwen(command)
    }

    fn default_command(&self) -> Option<&'static str> {
        Some(DEFAULT_HEADLESS_COMMAND)
    }

    fn default_command_note(&self) -> &'static str {
        "Qwen Code only; the model of your Qwen Code configuration"
    }

    fn costs_nothing(&self, command: &[String]) -> bool {
        local_model(command)
    }

    fn free_note(&self, command: &[String]) -> Option<String> {
        local_model(command).then(|| {
            format!(
                "`{}` runs a model on this machine or its network",
                command.join(" ")
            )
        })
    }

    /// A run in a `QWEN_HOME` of its own in `work_dir` (the model settings and the login of the
    /// user's Qwen Code home copied; no MCP servers, hooks, memory or recording).
    fn summaries_run(
        &self,
        args: Vec<String>,
        work_dir: &Path,
        user_env: crate::harnesses::headless::UserEnv<'_>,
    ) -> Result<crate::harnesses::headless::Prepared, String> {
        let paths = user_env.and_then(|env| QwenPaths::resolve(env).ok());
        let settings = paths
            .as_ref()
            .and_then(|p| std::fs::read_to_string(&p.settings_file).ok());
        let env_file = paths.as_ref().map(|p| {
            if p.env_file.is_file() || p.explicit_home {
                p.env_file.clone()
            } else {
                p.home.join(".env")
            }
        });
        let login = paths.as_ref().map(|p| p.qwen_home.join("oauth_creds.json"));
        let sandbox = work_dir.join("qwen");
        let _ = std::fs::remove_dir_all(&sandbox);
        let env = build_sandbox(
            &sandbox,
            &sandbox_settings(settings.as_deref()),
            env_file.as_deref(),
            login.as_deref(),
        )?;
        Ok((exec_args(&args), env))
    }

    fn answer(&self, stdout: &str, command: &[String]) -> String {
        normalize_exec_output(stdout, local_model(command)).to_string()
    }

    fn bench_refusal(&self, _command: &[String]) -> Option<(&'static str, &'static str)> {
        Some((
            "the bench does not run through Qwen Code yet (planned).",
            NO_BENCH,
        ))
    }
}

/// What the conformance tests (`crate::harnesses::conformance_tests`) and the install tests start from: a
/// home with Qwen Code's configuration as a user has it (their own entries, comments, rules).
#[cfg(test)]
pub(crate) mod fixture {
    use std::path::Path;

    /// The user's own `~/.qwen/settings.json`: a comment, their model, an MCP server of another
    /// program, a SessionStart hook of theirs (a group with a matcher).
    pub(crate) const QWEN_SETTINGS: &str = "{\n  // my Qwen Code settings\n  \"security\": {\"auth\": {\"selectedType\": \"openai\"}},\n  \"model\": {\"name\": \"qwen3-coder\"},\n  \"mcpServers\": {\n    \"other\": {\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"other\"]\n    }\n  },\n  \"hooks\": {\n    \"SessionStart\": [\n      {\"matcher\": \"startup\", \"hooks\": [{\"type\": \"command\", \"command\": \"echo mine\"}]}\n    ]\n  }\n}\n";

    pub(crate) const QWEN_RULES: &str = "# My rules\n\nTabs, not spaces.\n";

    pub(crate) fn user_files(home: &Path) {
        let dir = home.join(".qwen");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.json"), QWEN_SETTINGS).unwrap();
        std::fs::write(dir.join("QWEN.md"), QWEN_RULES).unwrap();
        std::fs::write(
            dir.join(".env"),
            "OPENAI_API_KEY=local\nOPENAI_BASE_URL=http://127.0.0.1:1234/v1\n",
        )
        .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harnesses::headless::Headless;

    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn paths_follow_qwen_home_and_the_home_directory() {
        let env = |name: &str| match name {
            "HOME" => Some("/h".to_string()),
            _ => None,
        };
        let paths = QwenPaths::resolve(&env).unwrap();
        assert_eq!(paths.qwen_home, PathBuf::from("/h/.qwen"));
        assert_eq!(paths.settings_file, PathBuf::from("/h/.qwen/settings.json"));
        assert_eq!(paths.instruction_file, PathBuf::from("/h/.qwen/QWEN.md"));
        assert_eq!(paths.projects, PathBuf::from("/h/.qwen/projects"));
        assert_eq!(
            paths.export_dir,
            PathBuf::from("/h/graphersal-memory-export/qwen")
        );
        assert!(!paths.explicit_home);

        let moved = |name: &str| match name {
            "HOME" => Some("/h".to_string()),
            "QWEN_HOME" => Some("~/elsewhere".to_string()),
            _ => None,
        };
        let paths = QwenPaths::resolve(&moved).unwrap();
        assert_eq!(paths.qwen_home, PathBuf::from("/h/elsewhere"));
        assert!(paths.explicit_home);
        assert_eq!(paths.env_file, PathBuf::from("/h/elsewhere/.env"));
        // Blank and relative values are no home.
        for value in ["  ", "relative/dir"] {
            let env = |name: &str| match name {
                "HOME" => Some("/h".to_string()),
                "QWEN_HOME" => Some(value.to_string()),
                _ => None,
            };
            assert_eq!(
                QwenPaths::resolve(&env).unwrap().qwen_home,
                PathBuf::from("/h/.qwen")
            );
        }
        assert!(QwenPaths::resolve(&|_| None).is_err());
    }

    #[test]
    fn the_entry_is_ours_loads_its_tools_and_names_the_harness() {
        let agent = Qwen::new(QwenPaths::of_home(Path::new("/h")));
        let entry = agent.mcp_entry(Path::new("/x/graphersal-memory"), &["mcp".into()]);
        assert!(crate::harnesses::agent::is_our_entry(&entry));
        assert_eq!(entry["alwaysLoadTools"], true);
        assert_eq!(entry["env"]["GRAPHERSAL_MEMORY_HARNESS"], "qwen");
        assert!(agent.own_memory().is_some());
        assert!(!agent.has_file_memory());
        assert_eq!(agent.id(), "qwen");
        assert_eq!(agent.display_name(), "Qwen Code");
    }

    #[test]
    fn qwen_commands_are_recognised() {
        assert!(is_qwen(&words("qwen")));
        assert!(is_qwen(&words("/usr/local/bin/qwen -m x")));
        assert!(!is_qwen(&words("claude -p")));
        assert!(!is_qwen(&words("qwen-agent")));
        assert_eq!(
            crate::harnesses::headless::headless_of(&words("qwen")).map(|(kind, _)| kind),
            Some(Kind::Qwen)
        );
    }

    #[test]
    fn local_urls_are_the_machine_and_its_network() {
        for url in [
            "http://localhost:1234/v1",
            "http://127.0.0.1:1234",
            "http://192.168.0.115:1234/v1",
            "http://10.1.2.3/v1",
            "http://172.20.0.1:8000",
            "http://[::1]:8080/v1",
            "http://box.local:1234",
            "http://user:key@192.168.1.5/v1",
        ] {
            assert!(is_local_url(url), "{url}");
        }
        for url in [
            "https://api.openai.com/v1",
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "http://172.32.0.1:80",
            "http://8.8.8.8",
            "https://local.example.com",
        ] {
            assert!(!is_local_url(url), "{url}");
        }
        assert!(local_model(&words(
            "qwen --openai-base-url http://192.168.0.115:1234/v1"
        )));
        assert!(local_model(&words(
            "qwen --openai-base-url=http://localhost:1234/v1"
        )));
        assert!(!local_model(&words("qwen")));
        assert!(!local_model(&words(
            "qwen --openai-base-url https://api.openai.com/v1"
        )));
        assert!(!local_model(&words(
            "claude --openai-base-url http://localhost"
        )));
    }

    #[test]
    fn the_headless_arguments_add_what_the_command_lacks() {
        let args = exec_args(&words("qwen -m some-model"));
        assert_eq!(
            args,
            [
                "qwen",
                "-m",
                "some-model",
                "-p",
                PROMPT_STUB,
                "-o",
                "json",
                "--chat-recording=false",
                "--approval-mode",
                "plan"
            ]
        );
        // A command that has them is kept as it is.
        let own =
            words("qwen -p hi --output-format json --chat-recording=true --approval-mode yolo");
        assert_eq!(exec_args(&own), own);
    }

    #[test]
    fn the_sandbox_settings_keep_the_model_and_nothing_else() {
        let text = sandbox_settings(Some(fixture::QWEN_SETTINGS));
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["model"]["name"], "qwen3-coder");
        assert_eq!(value["security"]["auth"]["selectedType"], "openai");
        assert!(value["mcpServers"].is_null() && value["hooks"].is_null());
        assert_eq!(value["memory"]["enableManagedAutoMemory"], false);
        // No user file: still valid, with the memory off.
        let value: Value = serde_json::from_str(&sandbox_settings(None)).unwrap();
        assert_eq!(value["memory"]["enableManagedAutoMemory"], false);
    }

    #[test]
    fn a_summaries_run_gets_a_sandbox_home_with_the_users_model_and_login() {
        let tmp = crate::runtime::mcp_tests::TempDir::new("qwen-sandbox");
        let home = tmp.path().join("home");
        fixture::user_files(&home);
        std::fs::write(home.join(".qwen").join("oauth_creds.json"), "{\"t\":1}").unwrap();
        let env = {
            let home = home.display().to_string();
            move |name: &str| (name == "HOME").then(|| home.clone())
        };
        let work = tmp.path().join("work");
        let (args, vars) = HeadlessRun
            .summaries_run(words("qwen"), &work, Some(&env))
            .unwrap();
        assert!(args.contains(&"--chat-recording=false".to_string()));
        let sandbox = work.join("qwen");
        assert!(vars.contains(&("QWEN_HOME".to_string(), sandbox.display().to_string())));
        assert!(vars.contains(&("GRAPHERSAL_MEMORY_HOOK".to_string(), "off".to_string())));
        let settings = std::fs::read_to_string(sandbox.join("settings.json")).unwrap();
        assert!(settings.contains("qwen3-coder") && !settings.contains("mcpServers"));
        assert!(
            std::fs::read_to_string(sandbox.join(".env"))
                .unwrap()
                .contains("OPENAI_BASE_URL")
        );
        assert!(sandbox.join("oauth_creds.json").is_file());
        // The user's own files are untouched.
        assert_eq!(
            std::fs::read_to_string(home.join(".qwen").join("settings.json")).unwrap(),
            fixture::QWEN_SETTINGS
        );
    }

    /// `qwen -o json` of 0.29.10 (shortened): the init, an assistant message, the result.
    pub(crate) const RUN_OUTPUT: &str = r#"[{"type":"system","subtype":"init","session_id":"s","tools":[],"mcp_servers":[]},{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"{\"a\":1}"}]}},{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"{\"a\":1}","usage":{"input_tokens":6606,"output_tokens":21,"total_tokens":6627}}]"#;

    #[test]
    fn the_answer_is_the_result_of_the_events() {
        let value = normalize_exec_output(RUN_OUTPUT, true);
        assert_eq!(value["is_error"], false);
        assert_eq!(value["result"], "{\"a\":1}");
        assert_eq!(value["structured_output"]["a"], 1);
        assert_eq!(value["usage"]["input_tokens"], 6606);
        assert_eq!(value["usage"]["output_tokens"], 21);
        assert_eq!(value["total_cost_usd"], 0.0);
        // Not local: no cost claimed. A warning before the array is skipped.
        let value = normalize_exec_output(&format!("Warning: x\n{RUN_OUTPUT}\n"), false);
        assert_eq!(value["result"], "{\"a\":1}");
        assert!(value.get("total_cost_usd").is_none());
    }

    #[test]
    fn a_failed_run_is_an_error_with_the_reason() {
        let failed = r#"[{"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":0,"usage":{"input_tokens":0,"output_tokens":0},"error":{"message":"No auth type is selected."}}]"#;
        let value = normalize_exec_output(failed, false);
        assert_eq!(value["is_error"], true);
        assert_eq!(value["result"], "No auth type is selected.");
        for text in ["", "not json", "[]", "[{\"type\":\"system\"}]"] {
            let value = normalize_exec_output(text, false);
            assert_eq!(value["is_error"], true, "{text}");
        }
    }

    #[test]
    fn programs_are_found_on_the_search_path_and_in_npms_directory() {
        let tmp = crate::runtime::mcp_tests::TempDir::new("qwen-program");
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert_eq!(find_program(tmp.path(), Some(bin.as_os_str())), None);
        std::fs::write(bin.join("qwen"), "").unwrap();
        assert_eq!(
            find_program(tmp.path(), Some(bin.as_os_str())),
            Some(bin.join("qwen"))
        );
        // Off the search path only for this process's own PATH (`search` is None).
        let npm = tmp.path().join(".npm-global").join("bin");
        std::fs::create_dir_all(&npm).unwrap();
        std::fs::write(npm.join("qwen"), "").unwrap();
        assert_eq!(
            find_program(tmp.path(), Some(std::ffi::OsStr::new(""))),
            None,
            "an explicit search path is the whole search"
        );
    }

    #[test]
    fn the_bench_is_refused_and_summaries_are_not() {
        let command = words("qwen");
        assert!(HeadlessRun.bench_refusal(&command).is_some());
        assert!(HeadlessRun.summaries_refusal().is_none());
        assert_eq!(HeadlessRun.default_command(), Some("qwen"));
    }
}
