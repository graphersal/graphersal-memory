//! Claude Code inside the Claude desktop app (its Code tab). The app runs the same Claude Code
//! with the same files (`~/.claude.json`, `~/.claude/settings.json`, `~/.claude/CLAUDE.md`, the
//! transcripts under `~/.claude/projects/`), so install, the hooks and the session indexing
//! need nothing of their own. Two things differ, both seen on macOS with the app's Claude Code
//! 2.1.326 (2026-11-19; Windows not seen yet):
//!
//! - the app brings its own `claude` program, `~/Library/Application Support/Claude/
//!   claude-code/<version>/<build>/claude.app/Contents/MacOS/claude`, and a user of the app may
//!   have no `claude` on `PATH` ([`app_programs`]);
//! - a session started without a folder works in a scratch folder of its own,
//!   `.../Claude/scratch-workspaces/<account>/<organization>/scratch-<date>-<id>`: one project
//!   per chat would be lost after it. All of them are one project, the scratch-workspaces
//!   folder ([`scratch_root`], shown as [`SCRATCH_NAME`]).

use std::path::{Path, PathBuf};

/// The name the UI shows for the project of the desktop app's scratch sessions.
pub const SCRATCH_NAME: &str = "Claude desktop scratch";

/// The folder of the desktop app's data under `home` (macOS).
fn app_support(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join("Claude")
}

/// The `claude` programs the desktop app brought, newest version first:
/// `<app data>/claude-code/<version>/<build>/claude.app/Contents/MacOS/claude`.
pub fn app_programs(home: &Path) -> Vec<PathBuf> {
    let root = app_support(home).join("claude-code");
    let Ok(versions) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut found: Vec<(Vec<u64>, PathBuf)> = Vec::new();
    for version in versions.flatten() {
        let name = version.file_name().to_string_lossy().to_string();
        let Some(order) = version_order(&name) else {
            continue;
        };
        let Ok(builds) = std::fs::read_dir(version.path()) else {
            continue;
        };
        for build in builds.flatten() {
            let program = build
                .path()
                .join("claude.app")
                .join("Contents")
                .join("MacOS")
                .join("claude");
            if program.is_file() {
                found.push((order.clone(), program));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, program)| program).collect()
}

/// `2.1.326` as numbers to order by; `None` for a name that is not a version.
fn version_order(name: &str) -> Option<Vec<u64>> {
    let parts: Option<Vec<u64>> = name.split('.').map(|part| part.parse().ok()).collect();
    parts.filter(|parts| !parts.is_empty())
}

/// The desktop app's scratch-workspaces folder when `dir` is in it (a folder named
/// `scratch-workspaces` inside one named `Claude`), else `None`.
pub fn scratch_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|ancestor| {
            named(ancestor, "scratch-workspaces")
                && ancestor.parent().is_some_and(|app| named(app, "Claude"))
        })
        .map(Path::to_path_buf)
}

fn named(path: &Path, name: &str) -> bool {
    path.file_name()
        .is_some_and(|own| own.to_string_lossy().eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program_in(home: &Path, version: &str, build: &str) -> PathBuf {
        let dir = app_support(home)
            .join("claude-code")
            .join(version)
            .join(build)
            .join("claude.app")
            .join("Contents")
            .join("MacOS");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("claude"), "").unwrap();
        dir.join("claude")
    }

    #[test]
    fn the_newest_app_program_comes_first() {
        let home = crate::runtime::mcp_tests::TempDir::new("claude-desktop");
        assert!(app_programs(home.path()).is_empty());
        let old = program_in(home.path(), "2.1.99", "aaa");
        let new = program_in(home.path(), "2.1.326", "bbb");
        // Not a version, and a version folder without the program: left out.
        program_in(home.path(), "latest", "ccc");
        std::fs::create_dir_all(app_support(home.path()).join("claude-code").join("2.2.0"))
            .unwrap();
        assert_eq!(app_programs(home.path()), vec![new, old]);
    }

    #[test]
    fn scratch_sessions_share_the_scratch_workspaces_folder() {
        let root = Path::new("Users")
            .join("u")
            .join("Library")
            .join("Application Support")
            .join("Claude")
            .join("scratch-workspaces");
        let chat = root
            .join("acc")
            .join("org")
            .join("scratch-2026-10-04-6ac82f");
        assert_eq!(scratch_root(&chat), Some(root.clone()));
        assert_eq!(scratch_root(&root), Some(root.clone()));
        // Windows' roaming folder spells it the same way, any case.
        let windows = Path::new("AppData")
            .join("Roaming")
            .join("claude")
            .join("Scratch-Workspaces")
            .join("a");
        assert!(scratch_root(&windows).is_some());
        // A folder of that name elsewhere is a project like any other.
        let mine = Path::new("work").join("scratch-workspaces").join("x");
        assert_eq!(scratch_root(&mine), None);
        assert_eq!(scratch_root(Path::new("work")), None);
    }
}
