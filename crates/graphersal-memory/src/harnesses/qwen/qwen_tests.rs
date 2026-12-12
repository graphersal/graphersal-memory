//! Qwen Code on temporary homes with the store served in the test process: install and
//! uninstall (byte-identical round trips, idempotence, the own memory switch, the develop
//! server, conflicts), status and doctor. Nothing here touches the real `~/.qwen`.

use serde_json::json;

use crate::harnesses::agent::{Harness, Kind};
use crate::install::PartState;
use crate::install::install_tests::{Memory, read, run_install, run_uninstall, setup_in, snapshot};
use crate::install::{InstallOptions, UninstallOptions};
use crate::runtime::mcp_tests::TempDir;

fn qwen_only() -> InstallOptions {
    InstallOptions {
        yes: true,
        harnesses: Some(vec![Kind::Qwen]),
        ..InstallOptions::default()
    }
}

fn qwen_uninstall() -> UninstallOptions {
    UninstallOptions {
        yes: true,
        no_export: true,
        harnesses: Some(vec![Kind::Qwen]),
        ..UninstallOptions::default()
    }
}

fn settings_of(setup: &crate::install::Setup) -> serde_json::Value {
    crate::install::jsonedit::value_of(&read(&setup.qwen().settings_file)).unwrap()
}

#[test]
fn install_then_uninstall_leaves_existing_files_byte_identical() {
    let home = TempDir::new("qw-rt-home");
    let data = TempDir::new("qw-rt-data");
    crate::harnesses::qwen::fixture::user_files(home.path());
    let before = snapshot(home.path());
    let setup = setup_in(home.path(), data.path());
    let memory = Memory::open(data.path());
    let (code, out) = run_install(&setup, &memory, qwen_only());
    assert_eq!(code, 0, "{out}");
    assert!(
        out.starts_with("graphersal-memory install (Qwen Code)"),
        "{out}"
    );
    assert!(
        !out.contains("Claude Code"),
        "no Claude Code wording: {out}"
    );
    assert!(
        out.contains("Qwen Code asks before an MCP tool call"),
        "{out}"
    );

    // settings.json: the comment and their keys kept, our server beside theirs.
    let text = read(&setup.qwen().settings_file);
    assert!(
        text.starts_with("{\n  // my Qwen Code settings\n"),
        "{text}"
    );
    let settings = settings_of(&setup);
    assert_eq!(settings["model"]["name"], "qwen3-coder");
    assert_eq!(settings["mcpServers"]["other"]["command"], "npx");
    assert_eq!(
        settings["mcpServers"]["graphersal-memory"],
        json!({"command": "/opt/gm/bin/graphersal-memory",
               "args": ["mcp", "--profile", "use", "--data-dir", data.path().display().to_string()],
               "env": {"GRAPHERSAL_MEMORY_HARNESS": "qwen"},
               "alwaysLoadTools": true})
    );
    assert!(settings["mcpServers"]["graphersal-memory-develop"].is_null());
    // Their hook group (with its matcher) stays first; ours is a group of its own.
    let start = settings["hooks"]["SessionStart"].as_array().unwrap();
    assert_eq!(start.len(), 2, "{start:?}");
    assert_eq!(start[0]["matcher"], "startup");
    let command = start[1]["hooks"][0]["command"].as_str().unwrap();
    assert!(command.contains(" hook session-start"), "{command}");
    assert!(command.ends_with("--harness qwen"), "{command}");
    assert_eq!(start[1]["hooks"][0]["timeout"], 30);
    assert!(
        settings["hooks"]["SessionEnd"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap()
            .contains(" hook session-end")
    );
    // The own memory is switched off by default.
    assert_eq!(settings["memory"]["enableManagedAutoMemory"], false);
    // QWEN.md: theirs, then the block.
    let rules = read(&setup.qwen().instruction_file);
    assert!(
        rules.starts_with("# My rules\n\nTabs, not spaces.\n"),
        "{rules}"
    );
    assert!(
        rules.contains(crate::harnesses::qwen::install::RULE_BLOCK),
        "{rules}"
    );
    // Nothing of the other harnesses, and the state is named for Qwen Code.
    assert!(!setup.paths().user_config.exists() && !setup.paths().config_dir.exists());
    assert!(!setup.cursor().cursor_dir.exists() && !setup.codex().codex_home.exists());
    assert!(data.path().join("install/qwen.json").exists());
    let inspection = crate::harnesses::qwen::install::inspect(&setup);
    assert_eq!(inspection.use_server, PartState::Installed);
    assert_eq!(inspection.block, PartState::Installed);
    assert!(
        inspection
            .hooks
            .iter()
            .all(|(_, s)| *s == PartState::Installed)
    );
    assert!(inspection.blocked.is_empty() && inspection.errors.is_empty());
    assert!(crate::harnesses::qwen::install::start_hook_installed(
        &setup
    ));
    assert_eq!(setup.installed(), vec![Kind::Qwen]);

    // Idempotent.
    let again = snapshot(home.path());
    let (code, out) = run_install(&setup, &memory, qwen_only());
    assert_eq!(code, 0, "{out}");
    assert_eq!(snapshot(home.path()), again, "{out}");
    assert!(out.contains("already up to date"), "{out}");

    let (code, out) = run_uninstall(&setup, qwen_uninstall());
    assert_eq!(code, 0, "{out}");
    assert_eq!(snapshot(home.path()), before, "{out}");
    assert!(!data.path().join("install/qwen.json").exists());
    memory.close();
}

#[test]
fn files_install_created_go_and_the_users_later_additions_stay() {
    let home = TempDir::new("qw-new-home");
    let data = TempDir::new("qw-new-data");
    let setup = setup_in(home.path(), data.path());
    let memory = Memory::open(data.path());
    assert_eq!(run_install(&setup, &memory, qwen_only()).0, 0);
    assert!(setup.qwen().settings_file.is_file() && setup.qwen().instruction_file.is_file());
    // The user adds a setting and a line to QWEN.md after install: uninstall keeps them and
    // removes only what is ours (the structural removal, since the files changed).
    let settings = read(&setup.qwen().settings_file);
    std::fs::write(
        &setup.qwen().settings_file,
        settings.replacen("{\n", "{\n  \"theme\": \"dark\",\n", 1),
    )
    .unwrap();
    let rules = read(&setup.qwen().instruction_file);
    std::fs::write(
        &setup.qwen().instruction_file,
        format!("My own line.\n\n{rules}"),
    )
    .unwrap();
    let (code, out) = run_uninstall(&setup, qwen_uninstall());
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        settings_of(&setup),
        json!({"theme": "dark"}),
        "mcpServers, hooks and memory are gone with the containers install made"
    );
    assert_eq!(read(&setup.qwen().instruction_file).trim(), "My own line.");
    assert!(
        out.contains("Qwen Code's auto-memory: back to how it was before install"),
        "{out}"
    );
    memory.close();

    // Nothing but ours: the files go too.
    let home = TempDir::new("qw-gone-home");
    let data = TempDir::new("qw-gone-data");
    let setup = setup_in(home.path(), data.path());
    let memory = Memory::open(data.path());
    assert_eq!(run_install(&setup, &memory, qwen_only()).0, 0);
    // A touched copy of the settings (whitespace only) forces the structural path.
    let text = read(&setup.qwen().settings_file);
    std::fs::write(&setup.qwen().settings_file, format!("{text}\n")).unwrap();
    let (code, out) = run_uninstall(&setup, qwen_uninstall());
    assert_eq!(code, 0, "{out}");
    assert!(!setup.qwen().settings_file.exists(), "{out}");
    assert!(!setup.qwen().instruction_file.exists(), "{out}");
    memory.close();
}

#[test]
fn the_own_memory_is_switched_off_on_request_and_back_on_at_uninstall() {
    let home = TempDir::new("qw-mem-home");
    let data = TempDir::new("qw-mem-data");
    let dir = home.path().join(".qwen");
    std::fs::create_dir_all(&dir).unwrap();
    let original = "{\n  \"model\": {\"name\": \"m\"},\n  \"memory\": {\n    // mine\n    \"enableManagedAutoMemory\": true,\n    \"enableManagedAutoDream\": false\n  }\n}\n";
    std::fs::write(dir.join("settings.json"), original).unwrap();
    let setup = setup_in(home.path(), data.path());
    let memory = Memory::open(data.path());
    let (code, out) = run_install(&setup, &memory, qwen_only());
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Nothing is lost"), "{out}");
    let text = read(&setup.qwen().settings_file);
    assert!(
        text.contains("// mine\n    \"enableManagedAutoMemory\": false"),
        "{text}"
    );
    assert!(
        crate::harnesses::qwen::install::status_lines(&setup)
            .iter()
            .any(|l| l.contains("set by install")),
    );
    let now = crate::harnesses::qwen::install::own_memory_now(&setup).unwrap();
    assert!(!now.on && now.askable && !now.off_by_user && now.answered);
    // The user edits the file meanwhile; uninstall puts the key back by hand, not from the backup.
    std::fs::write(
        &setup.qwen().settings_file,
        text.replacen("\"model\"", "\"theme\": \"dark\", \"model\"", 1),
    )
    .unwrap();
    let (code, out) = run_uninstall(&setup, qwen_uninstall());
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("Qwen Code's auto-memory: back to how it was before install"),
        "{out}"
    );
    let left = settings_of(&setup);
    assert_eq!(left["memory"]["enableManagedAutoMemory"], true);
    assert_eq!(left["theme"], "dark");
    assert!(left["mcpServers"].is_null() && left["hooks"].is_null());

    // Kept on when asked to.
    let (code, out) = run_install(
        &setup,
        &memory,
        InstallOptions {
            keep_auto_memory: true,
            ..qwen_only()
        },
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("memory.enableManagedAutoMemory: kept as it is (auto-memory on)"),
        "{out}"
    );
    assert_eq!(
        settings_of(&setup)["memory"]["enableManagedAutoMemory"],
        true
    );
    memory.close();

    // The user's own `false` is theirs: install does not claim it, uninstall does not undo it.
    let home = TempDir::new("qw-own-off-home");
    let data = TempDir::new("qw-own-off-data");
    let dir = home.path().join(".qwen");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("settings.json"),
        "{\"memory\": {\"enableManagedAutoMemory\": false}}\n",
    )
    .unwrap();
    let setup = setup_in(home.path(), data.path());
    let memory = Memory::open(data.path());
    assert_eq!(run_install(&setup, &memory, qwen_only()).0, 0);
    let now = crate::harnesses::qwen::install::own_memory_now(&setup).unwrap();
    assert!(!now.on && now.off_by_user && !now.askable);
    assert_eq!(run_uninstall(&setup, qwen_uninstall()).0, 0);
    assert_eq!(
        settings_of(&setup),
        json!({"memory": {"enableManagedAutoMemory": false}})
    );
    memory.close();
}

#[test]
fn the_develop_server_is_registered_only_on_request_and_conflicts_are_kept() {
    let home = TempDir::new("qw-dev-home");
    let data = TempDir::new("qw-dev-data");
    let setup = setup_in(home.path(), data.path());
    let memory = Memory::open(data.path());
    let (code, out) = run_install(
        &setup,
        &memory,
        InstallOptions {
            enable_develop: true,
            ..qwen_only()
        },
    );
    assert_eq!(code, 0, "{out}");
    let settings = settings_of(&setup);
    let develop = &settings["mcpServers"]["graphersal-memory-develop"];
    assert_eq!(develop["args"][2], "develop");
    assert!(
        develop["alwaysLoadTools"].is_null(),
        "its many tools load on demand"
    );
    assert!(setup.qwen_agent().develop_on(&setup));
    let (code, out) = run_uninstall(
        &setup,
        UninstallOptions {
            disable_develop_only: true,
            ..qwen_uninstall()
        },
    );
    assert_eq!(code, 0, "{out}");
    let settings = settings_of(&setup);
    assert!(settings["mcpServers"]["graphersal-memory-develop"].is_null());
    assert_eq!(
        settings["mcpServers"]["graphersal-memory"]["args"][2],
        "use"
    );
    assert!(!setup.qwen_agent().develop_on(&setup));
    memory.close();

    // Another program's server under our name: kept, reported, nothing written there.
    let home = TempDir::new("qw-conflict-home");
    let data = TempDir::new("qw-conflict-data");
    let dir = home.path().join(".qwen");
    std::fs::create_dir_all(&dir).unwrap();
    let theirs = "{\"mcpServers\": {\"graphersal-memory\": {\"command\": \"/somewhere/else\"}}}\n";
    std::fs::write(dir.join("settings.json"), theirs).unwrap();
    let setup = setup_in(home.path(), data.path());
    let memory = Memory::open(data.path());
    let (code, out) = run_install(&setup, &memory, qwen_only());
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("is not ours"), "{out}");
    // Their entry is as it was (the rest of our parts are written beside it, as for the other
    // harnesses); it is a conflict for status and doctor.
    assert_eq!(
        settings_of(&setup)["mcpServers"]["graphersal-memory"],
        json!({"command": "/somewhere/else"})
    );
    assert!(matches!(
        crate::harnesses::qwen::install::inspect(&setup).use_server,
        PartState::Conflict(_)
    ));
    memory.close();
}

#[test]
fn the_rule_block_follows_the_language_and_a_hand_edit_is_kept() {
    let home = TempDir::new("qw-rule-home");
    let data = TempDir::new("qw-rule-data");
    let setup = setup_in(home.path(), data.path());
    let memory = Memory::open(data.path());
    assert_eq!(run_install(&setup, &memory, qwen_only()).0, 0);
    assert!(read(&setup.qwen().instruction_file).contains("Store and search memories in English"));
    let (code, out) = run_install(
        &setup,
        &memory,
        InstallOptions {
            language: Some(crate::install::language::Language::Any),
            ..qwen_only()
        },
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        read(&setup.qwen().instruction_file)
            .contains("Store memories in the language the user uses")
    );
    // A hand edit inside the block: kept, reported.
    let edited =
        read(&setup.qwen().instruction_file).replace("Search it before", "Search it first, before");
    std::fs::write(&setup.qwen().instruction_file, &edited).unwrap();
    let (code, out) = run_install(&setup, &memory, qwen_only());
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("edited by hand"), "{out}");
    assert_eq!(read(&setup.qwen().instruction_file), edited);
    memory.close();
}

#[test]
fn status_and_doctor_name_the_parts_and_what_blocks_them() {
    let home = TempDir::new("qw-sd-home");
    let data = TempDir::new("qw-sd-data");
    let setup = setup_in(home.path(), data.path());
    let memory = Memory::open(data.path());
    let lines = crate::harnesses::qwen::install::status_lines(&setup);
    assert!(
        lines.iter().any(|l| l.contains("Not installed")),
        "{lines:?}"
    );
    assert_eq!(run_install(&setup, &memory, qwen_only()).0, 0);
    let lines = crate::harnesses::qwen::install::status_lines(&setup).join("\n");
    for part in [
        "MCP server graphersal-memory (use,",
        "hook SessionStart",
        "hook SessionEnd",
        "rule block",
        "auto-memory",
        "sessions: 0 transcript(s)",
    ] {
        assert!(lines.contains(part), "{part}: {lines}");
    }
    // The binary of the test's setup (`/opt/gm/bin/...`) does not exist: the only problem.
    let findings = crate::harnesses::qwen::install::doctor(&setup, None);
    let problems: Vec<&str> = findings
        .iter()
        .filter(|f| f.problem)
        .map(|f| f.text.as_str())
        .collect();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("does not exist"), "{problems:?}");
    // Hooks off, the server excluded, a second registration in the project: each is a problem.
    let project = TempDir::new("qw-sd-project");
    std::fs::create_dir_all(project.path().join(".qwen")).unwrap();
    std::fs::write(
        project.path().join(".qwen").join("settings.json"),
        "{\"mcpServers\": {\"graphersal-memory\": {\"command\": \"x\"}}}",
    )
    .unwrap();
    let text = read(&setup.qwen().settings_file);
    std::fs::write(
        &setup.qwen().settings_file,
        text.replacen(
            "{\n",
            "{\n  \"disableAllHooks\": true,\n  \"mcp\": {\"excluded\": [\"graphersal-*\"]},\n",
            1,
        ),
    )
    .unwrap();
    let findings = crate::harnesses::qwen::install::doctor(&setup, Some(project.path()));
    let problems: Vec<&str> = findings
        .iter()
        .filter(|f| f.problem)
        .map(|f| f.text.as_str())
        .collect();
    assert!(
        problems
            .iter()
            .any(|t| t.contains("hooks are switched off")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|t| t.contains("mcp.excluded")),
        "{problems:?}"
    );
    assert!(
        problems
            .iter()
            .any(|t| t.contains("starts the memory twice")),
        "{problems:?}"
    );
    // A broken file is named, not a crash.
    std::fs::write(&setup.qwen().settings_file, "{ broken").unwrap();
    let findings = crate::harnesses::qwen::install::doctor(&setup, None);
    assert!(
        findings
            .iter()
            .any(|f| f.problem && f.text.contains("is not valid JSON")),
        "{findings:?}"
    );
    memory.close();
}

#[test]
fn qwen_is_detected_by_its_program_and_a_moved_home_is_followed() {
    let home = TempDir::new("qw-det-home");
    let data = TempDir::new("qw-det-data");
    let moved = home.path().join("elsewhere");
    let mut setup = crate::install::install_tests::bare_setup_in(home.path(), data.path());
    std::fs::create_dir_all(home.path().join(".qwen")).unwrap();
    assert!(!setup.detected().contains(&Kind::Qwen));
    assert!(
        setup
            .leftovers()
            .iter()
            .any(|(kind, _)| *kind == Kind::Qwen),
        "a configuration without the program is a leftover, never offered"
    );
    let bin = home.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("qwen"), "").unwrap();
    setup.search_path = Some(bin.clone().into_os_string());
    assert!(setup.detected().contains(&Kind::Qwen));

    // `$QWEN_HOME` moves every file.
    let env = {
        let (h, m) = (
            home.path().display().to_string(),
            moved.display().to_string(),
        );
        move |name: &str| match name {
            "HOME" => Some(h.clone()),
            "QWEN_HOME" => Some(m.clone()),
            _ => None,
        }
    };
    setup.set_qwen(crate::harnesses::qwen::QwenPaths::resolve(&env).unwrap());
    let memory = Memory::open(data.path());
    assert_eq!(run_install(&setup, &memory, qwen_only()).0, 0);
    assert!(moved.join("settings.json").is_file() && moved.join("QWEN.md").is_file());
    assert!(!home.path().join(".qwen").join("settings.json").exists());
    assert_eq!(run_uninstall(&setup, qwen_uninstall()).0, 0);
    assert!(!moved.join("settings.json").exists());
    memory.close();
}
