# Qwen Code: live check

Qwen Code (`qwen`, `@qwen-code/qwen-code`) support is a **preview**. It was built from a live run of
**0.29.10** on macOS with an OpenAI-compatible local model (LM Studio, `openai/gpt-oss-20b`) in an
isolated `QWEN_HOME`, and from the source of that version. This is what that run settled and what
the live run that ends the preview still has to settle. The notes of the research are in
`ai/qwen-code.md` (not in the repository).

## Settled (macOS, 0.29.10, one local model)

- [x] `qwen mcp list` and `system/init` show the `mcpServers` member; the model calls a memory tool
  (`mcp__graphersal-memory__remember`) and the shim serves it.
- [x] By default MCP tools are deferred behind `tool_search`/`tool_call`; `alwaysLoadTools: true` on
  the entry puts them in the model's tool list.
- [x] A headless run refuses an MCP tool that is not allowed; `--allowed-tools
  'mcp__graphersal-memory__*'` allows it.
- [x] A user SessionStart hook runs in `-p` with no approval; its plain stdout reaches the model.
- [x] `~/.qwen/QWEN.md` and `~/.qwen/AGENTS.md` both reach the model.
- [x] A transcript is `~/.qwen/projects/<cwd with / as ->/chats/<id>.jsonl`; a hook-ended session
  is indexed and found by `recall`; a long enough one is summarized through `qwen -p` in a sandbox
  `QWEN_HOME` and its facts found by `sessions`.
- [x] `install` then `uninstall` through the real binary: the comment and every other key of
  `settings.json` stay; the file Qwen Code rewrote (`"$version"`) loses only our parts; `QWEN.md`
  created by install is deleted.
- [x] `QWEN_HOME` moves every file; a sandbox `QWEN_HOME` with `--bare` ignores `settings.json`
  and `.env` (so the summaries sandbox does not use `--bare`).

## Open

- [ ] **SessionEnd of an interactive session**: the hook receives `transcript_path` and its
  group runs (bundle: `prompt_input_exit`, `/clear`, ACP shutdown). Run `qwen`, ask one thing, exit
  with Ctrl-D, and look for the session in `graphersal-memory status` (it must be indexed
  without waiting 30 minutes).
- [ ] **Instructions of the MCP server**: does Qwen Code put a server's `instructions` in the
  model's context at all? Today the start context rides on the SessionStart hook; without the hook
  the short start context is requested (`StartContextMode::Short`).
- [ ] **QWEN.md limits**: the size above which Qwen Code cuts a memory file, and the order of the
  global and project files.
- [ ] **Hook approval in an interactive session**: user hooks needed none in `-p`; confirm in the
  terminal UI (a prompt there would make `action_needed` necessary, as for Codex).
- [ ] **`/model` and other settings changes** write `settings.json` back: confirm our keys and the
  JSONC comments survive (they survived the headless runs; only `"$version"` was added).
- [ ] **Own memory import**: run Qwen Code with auto-memory on until it writes a project memory
  (`~/.qwen/projects/<project>-<hash>/memory/`), then read the topic files and the generated
  `MEMORY.md` and decide whether `Harness::memory_dirs` can read them (today they are reported by
  `status`/`doctor` and not imported). `QWEN_MEMORY_HEADLESS=1` turns the extractor on in `-p`.
- [ ] **Hosted models and Qwen OAuth**: the summaries sandbox copies `oauth_creds.json`; run it
  once with a Qwen OAuth login and once with a hosted OpenAI-compatible key.
- [ ] **Linux and Windows**: the program's location (`qwen.cmd`), the hook command line (`cmd.exe`
  or PowerShell?), paths with spaces.
- [ ] **A small context window**: with the ten memory tools loaded, the first request was about
  14,000 characters of system prompt, 14,000 of tool definitions and 11,000 of messages, before
  our rule block and start context; a model loaded with an 8,192-token window answered "the number of tokens to keep from the
  initial prompt is greater than the context length". Qwen Code needs a model with 16k or more.
- [ ] **`bench` through `qwen -p`**: arms with their own `QWEN_HOME`, `--bare` with explicit
  `--openai-*` flags, the cost guard for a model that reports tokens only.

## Not planned

- Writing into Qwen Code's own memory files (the export is plain Markdown, as for Cursor and dsh).
- Writing `trust` or a permission rule for the memory tools: the approval stays the user's.
