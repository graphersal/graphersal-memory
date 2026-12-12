//! The registry of harnesses: the one place that names every harness graphersal-memory
//! supports (adding one: its module, its [`Kind`] variant and its lines here: its field of
//! [`Harnesses`] with its accessors, and its [`driver`]). Everything else asks the [`Harness`]
//! it gets from here.

pub mod agent;
pub mod claude_code;
pub mod codewhale;
pub mod codex;
#[cfg(test)]
pub(crate) mod conformance_tests;
pub mod cursor;
pub mod dsh;
pub mod headless;
pub mod opencode;
pub mod qwen;
use std::path::Path;

use crate::harnesses::agent::{Harness, Kind};
use crate::harnesses::claude_code::ClaudeCode;
use crate::harnesses::codewhale::CodeWhale;
use crate::harnesses::codex::Codex;
use crate::harnesses::cursor::Cursor;
use crate::harnesses::dsh::Dsh;
use crate::harnesses::opencode::OpenCode;
use crate::harnesses::qwen::Qwen;
use crate::install::Setup;
use crate::memory::sessions::SessionSource;
use crate::runtime::protocol::StartContextMode;

/// Every harness with its files on this machine: built once with the setup
/// (`Harnesses::resolve`), asked through `Setup::agent_of`.
#[derive(Debug, Clone)]
pub struct Harnesses {
    claude_code: ClaudeCode,
    opencode: OpenCode,
    codex: Codex,
    cursor: Cursor,
    codewhale: CodeWhale,
    dsh: Dsh,
    qwen: Qwen,
}

impl Harnesses {
    /// The harnesses with their files from the environment `env` (`probe`: opencode's line from
    /// `opencode --version`; the hooks never ask the binary); Cursor's registry of transcripts
    /// is in `data_dir`.
    pub fn resolve(
        env: &dyn Fn(&str) -> Option<String>,
        data_dir: &Path,
        probe: bool,
    ) -> Result<Self, String> {
        let detected = opencode::detect(env, None, probe)?;
        Ok(Self {
            claude_code: ClaudeCode::new(
                crate::harnesses::claude_code::install::ClaudePaths::resolve(env)?,
            ),
            opencode: OpenCode::new(opencode::OpenCodePaths::resolve_for(env, detected)?),
            codex: Codex::new(codex::CodexPaths::resolve(env)?),
            cursor: Cursor::new(cursor::CursorPaths::resolve(env, data_dir)?),
            codewhale: CodeWhale::new(codewhale::CodeWhalePaths::resolve(env)?),
            dsh: Dsh::new(dsh::DshPaths::resolve(env)?),
            qwen: Qwen::new(qwen::QwenPaths::resolve(env)?),
        })
    }

    /// The harnesses of the home directory `home`, without environment overrides (tests).
    #[cfg(test)]
    pub fn of_home(home: &Path, data_dir: &Path) -> Self {
        let text = home.display().to_string();
        let env = |name: &str| (name == "HOME").then(|| text.clone());
        Self {
            claude_code: ClaudeCode::new(
                crate::harnesses::claude_code::install::ClaudePaths::resolve(&env)
                    .unwrap_or_else(|err| panic!("{err}")),
            ),
            opencode: OpenCode::new(opencode::OpenCodePaths::of_home(home)),
            codex: Codex::new(codex::CodexPaths::of_home(home)),
            cursor: Cursor::new(cursor::CursorPaths::of_home(home, data_dir)),
            codewhale: CodeWhale::new(codewhale::CodeWhalePaths::of_home(home)),
            dsh: Dsh::new(dsh::DshPaths::of_home(home)),
            qwen: Qwen::new(qwen::QwenPaths::of_home(home)),
        }
    }

    /// The harness the bench runs through for `command` (Claude Code's when the command is
    /// no harness's the bench knows).
    pub fn bench_for(&self, command: &[String]) -> std::sync::Arc<dyn crate::bench::BenchSupport> {
        crate::harnesses::headless::headless_of(command)
            .and_then(|(kind, _)| self.get(kind).bench())
            .unwrap_or_else(|| std::sync::Arc::new(self.claude_code.clone()))
    }

    /// Claude Code with other files (tests).
    #[cfg(test)]
    pub fn set_claude_paths(&mut self, paths: crate::harnesses::claude_code::install::ClaudePaths) {
        self.claude_code = ClaudeCode::new(paths);
    }

    /// Claude Code with its configuration directory at `dir` (`bench --claude-dir`).
    pub fn set_claude_config_dir(&mut self, dir: &Path) -> Result<(), String> {
        let text = dir.display().to_string();
        self.claude_code = ClaudeCode::new(
            crate::harnesses::claude_code::install::ClaudePaths::resolve(&|name: &str| {
                (name == "CLAUDE_CONFIG_DIR").then(|| text.clone())
            })?,
        );
        Ok(())
    }

    /// The harness of `kind`.
    pub fn get(&self, kind: Kind) -> &dyn Harness {
        match kind {
            Kind::ClaudeCode => &self.claude_code,
            Kind::OpenCode => &self.opencode,
            Kind::Codex => &self.codex,
            Kind::Cursor => &self.cursor,
            Kind::CodeWhale => &self.codewhale,
            Kind::Dsh => &self.dsh,
            Kind::Qwen => &self.qwen,
        }
    }
}

/// Each harness and its files by name, for its own module (and tests): shared code asks
/// `Setup::agent_of(kind)` instead.
impl Setup {
    /// Claude Code.
    pub fn agent(&self) -> &ClaudeCode {
        &self.harnesses.claude_code
    }

    /// Claude Code's files.
    pub fn paths(&self) -> &crate::harnesses::claude_code::install::ClaudePaths {
        self.harnesses.claude_code.paths()
    }

    /// opencode's files.
    pub fn opencode(&self) -> &opencode::OpenCodePaths {
        self.harnesses.opencode.paths()
    }

    /// Codex.
    pub fn codex_agent(&self) -> &Codex {
        &self.harnesses.codex
    }

    /// Codex's files.
    pub fn codex(&self) -> &codex::CodexPaths {
        self.harnesses.codex.paths()
    }

    /// Cursor.
    pub fn cursor_agent(&self) -> &Cursor {
        &self.harnesses.cursor
    }

    /// Cursor's files (and the registry of its transcripts in the data directory).
    pub fn cursor(&self) -> &cursor::CursorPaths {
        self.harnesses.cursor.paths()
    }

    /// CodeWhale.
    pub fn codewhale_agent(&self) -> &CodeWhale {
        &self.harnesses.codewhale
    }

    /// CodeWhale's files.
    pub fn codewhale(&self) -> &codewhale::CodeWhalePaths {
        self.harnesses.codewhale.paths()
    }

    /// DeepSeek Harness.
    pub fn dsh_agent(&self) -> &Dsh {
        &self.harnesses.dsh
    }

    /// DeepSeek Harness's files.
    pub fn dsh(&self) -> &dsh::DshPaths {
        self.harnesses.dsh.paths()
    }

    /// Qwen Code.
    pub fn qwen_agent(&self) -> &Qwen {
        &self.harnesses.qwen
    }

    /// Qwen Code's files.
    pub fn qwen(&self) -> &qwen::QwenPaths {
        self.harnesses.qwen.paths()
    }

    /// Replaces Qwen Code's files (tests of another home).
    #[cfg(test)]
    pub fn set_qwen(&mut self, paths: qwen::QwenPaths) {
        self.harnesses.qwen = Qwen::new(paths);
    }

    /// Replaces DeepSeek Harness's files (tests of another home).
    #[cfg(test)]
    pub fn set_dsh(&mut self, paths: dsh::DshPaths) {
        self.harnesses.dsh = Dsh::new(paths);
    }

    /// Replaces opencode's files (tests of another line).
    #[cfg(test)]
    pub fn set_opencode(&mut self, paths: opencode::OpenCodePaths) {
        self.harnesses.opencode = OpenCode::new(paths);
    }
}

/// The setup-free parts of a harness: what the daemon uses with a request's directory or a
/// harness command only.
pub struct Driver {
    /// Its sessions, as the indexing reads them.
    pub sessions: &'static dyn SessionSource,
    /// Its headless runs, when it has a command graphersal-memory can drive or refuse.
    pub headless: Option<&'static dyn crate::harnesses::headless::Headless>,
    /// The slugs of the memories imported from its own memory store (`NativeMemory`), which
    /// the export leaves out of the harness's files as it does for other tools' memories.
    pub native_slugs: Option<fn(&Path) -> std::collections::BTreeSet<String>>,
    /// The start context its MCP connections get, given whether its own start hook delivers
    /// it (`Harness::start_hook_installed`).
    pub start_context: fn(bool) -> StartContextMode,
    /// Its scratch folders, where sessions without a project folder run (one project for all
    /// of them, [`scratch_root`]).
    pub scratch: Option<Scratch>,
}

/// Where a harness runs sessions that have no project folder.
pub struct Scratch {
    /// The folder all its scratch sessions share, when a directory is in one.
    pub root: fn(&Path) -> Option<std::path::PathBuf>,
    /// The project's name in the UI.
    pub name: &'static str,
}

/// The project folder of a session in a harness's scratch folder (all its scratch sessions
/// share it), else `None`.
pub fn scratch_root(dir: &Path) -> Option<std::path::PathBuf> {
    Kind::ALL
        .into_iter()
        .filter_map(|kind| driver(kind).scratch.as_ref())
        .find_map(|scratch| (scratch.root)(dir))
}

/// The UI's name of a project whose folder is a harness's scratch folder.
pub fn scratch_name(dir: &Path) -> Option<&'static str> {
    Kind::ALL
        .into_iter()
        .filter_map(|kind| driver(kind).scratch.as_ref())
        .find(|scratch| (scratch.root)(dir).as_deref() == Some(dir))
        .map(|scratch| scratch.name)
}

/// The whole start context in the MCP instructions.
fn full(_hook: bool) -> StartContextMode {
    StartContextMode::Full
}

/// The setup-free parts of `kind`.
pub fn driver(kind: Kind) -> &'static Driver {
    match kind {
        Kind::ClaudeCode => &Driver {
            sessions: &crate::harnesses::claude_code::sessions::ClaudeSessions,
            headless: Some(&crate::harnesses::claude_code::ClaudeHeadless),
            native_slugs: None,
            start_context: crate::harnesses::claude_code::start_context,
            scratch: Some(Scratch {
                root: crate::harnesses::claude_code::desktop::scratch_root,
                name: crate::harnesses::claude_code::desktop::SCRATCH_NAME,
            }),
        },
        Kind::OpenCode => &Driver {
            sessions: &crate::harnesses::opencode::sessions::Sessions,
            headless: Some(&crate::harnesses::opencode::HeadlessRun),
            native_slugs: None,
            start_context: full,
            scratch: None,
        },
        Kind::Codex => &Driver {
            sessions: &crate::harnesses::codex::sessions::Sessions,
            headless: Some(&crate::harnesses::codex::HeadlessRun),
            native_slugs: None,
            start_context: full,
            scratch: None,
        },
        Kind::Cursor => &Driver {
            sessions: &crate::harnesses::cursor::sessions::Sessions,
            headless: Some(&crate::harnesses::cursor::HeadlessRun),
            native_slugs: None,
            start_context: full,
            scratch: None,
        },
        Kind::CodeWhale => &Driver {
            sessions: &crate::harnesses::codewhale::sessions::Sessions,
            headless: Some(&crate::harnesses::codewhale::HeadlessRun),
            native_slugs: Some(crate::harnesses::codewhale::memory::imported_slugs),
            start_context: crate::harnesses::codewhale::start_context,
            scratch: None,
        },
        Kind::Dsh => &Driver {
            sessions: &crate::harnesses::dsh::sessions::Sessions,
            headless: Some(&crate::harnesses::dsh::HeadlessRun),
            native_slugs: None,
            start_context: crate::harnesses::dsh::start_context,
            scratch: None,
        },
        Kind::Qwen => &Driver {
            sessions: &crate::harnesses::qwen::sessions::Sessions,
            headless: Some(&crate::harnesses::qwen::HeadlessRun),
            native_slugs: None,
            start_context: crate::harnesses::qwen::start_context,
            scratch: None,
        },
    }
}

/// The sessions of `kind`, as the indexing reads them: without a setup (the daemon indexes
/// with a request's directory).
pub fn sessions(kind: Kind) -> &'static dyn SessionSource {
    driver(kind).sessions
}
