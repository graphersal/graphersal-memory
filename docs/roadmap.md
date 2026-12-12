# Roadmap

What graphersal-memory 0.4.0 does today, and what we plan next. Planned work is tracked in
[GitHub issues](https://github.com/graphersal/graphersal-memory/issues); a use case we have not
thought of is welcome there.

## In 0.4.0

| Area | What you get |
|---|---|
| Memory core | A local graph store with the memory tools over MCP (search, read, remember, forget, pin, past sessions), project and global memories, and two MCP servers: `use` (on) and `develop` (structure tools, off by default). |
| Shared daemon | Several agent sessions share one memory at once. A small background daemon starts on demand and exits after two idle hours, with no ports and no setup; upgrades and crashes are handled without your help. |
| One-command install | `install` (a short wizard) and `uninstall` for Claude Code, opencode 1.x and 2.x, OpenAI Codex CLI, Cursor, CodeWhale (new in 0.2.0, a preview), Qwen Code (`qwen`, new in 0.4.0, a preview, run live on macOS with a local model: install, hooks, past sessions, summaries; no `bench`, no import of its own memory) and DeepSeek Harness (`dsh`; new in 0.3.0, a preview, not yet run live: install, uninstall, status, doctor, past sessions, the short start context, other memory reported; no summaries or `bench` through it), any combination on one store; Claude Code in the Claude desktop app with the same install (its own `claude` found, folder-less chats one project; checked live on macOS); `status` and `doctor`; the import of Claude Code's file memory; the export back into files on `uninstall` (`export --to-files`); a moved repository keeps its memories (`projects`). |
| Embedding model | `minishlab/potion-retrieval-32M` (English) or `minishlab/potion-multilingual-128M`, downloaded once from Hugging Face and run locally on the CPU, or a built-in embedder with no download. |
| Start context | Pinned, "how to work" and "about you" memories at the start of every session, within a character budget (8,000 by default), so a harness's own file memory can be switched off without losing your rules. |
| Conflicts | `remember` checks a new memory against its nearest neighbours; a later decision supersedes an older one and keeps its history; open conflicts and unchecked imported memories in `conflicts()`, settled with `settle`. |
| Memories against instruction files | The lines of the instruction files your harness loads (`CLAUDE.md`, `AGENTS.md`, rules files) are compared with the memories near them, never imported and never edited; confirmed contradictions show in the start context, `status`, `doctor` and the UI. |
| Past sessions | Finished sessions of every supported harness indexed in the background (raw turns), with opt-in summaries (decisions, corrections, outcomes, open threads) through your own harness, a cost estimate and a monthly budget cap. |
| Built-in A/B | `bench`: no memory, your file memory and graphersal-memory on questions generated from your own raw sessions, sandboxed and judged, with a cost estimate, a budget and a dry run; `bench rule-changes` for rules that change. |
| Browser UI | `graphersal-memory ui`: overview, memories (moved between a project and the global memory there), a graph of the memories and their decisions (links added, changed and removed there), the start context with its order and budget, conflicts and past sessions, on loopback with a token per run. |
| Upgrades | `graphersal-memory upgrade` through the release's installer or cargo, then `install --refresh` brings the rule block, the MCP entries and the hooks to the new version, every choice kept; "Version X available" in the browser UI (one check a day, off by a setting). |
| Store maintenance | Automatic checkpoints, history older than 30 days pruned, store sizes in `status` and `doctor`. |
| Releases | Binaries for Linux (x86_64, arm64), macOS (arm64, x86_64) and Windows (x86_64), smoke-tested on each platform, with `SHA256SUMS`, build provenance and one-line installers; `cargo install`. |

## Next

- **CodeWhale beyond the preview**: a memory written through it, Linux and Windows
  ([codewhale-live-check.md](codewhale-live-check.md)), and `bench` through `codewhale exec`.
- **Qwen Code beyond the preview** ([qwen-live-check.md](qwen-live-check.md)): `bench` through
  `qwen -p` (arms with their own `QWEN_HOME`, a model login copied into them); the import of its
  own memory files (`<project>-<hash>/memory/`, a managed tree with a generated index: the format
  is to be read from a run that writes one); SessionEnd of an interactive session; Linux and
  Windows.
- **DeepSeek Harness beyond the preview**: the live run ([dsh-live-check.md](dsh-live-check.md));
  the right project per session in its `web`, Desktop and `acp` profiles (today the directory
  dsh was started in); summaries and `bench` through `dsh` once it can run without tools;
  switching another memory tool off through our block in its home layer (today it is reported
  with the steps by hand); and the servers of the Desktop app's own profile layer, which are not
  seen yet.
- **Verify what is built but not yet run live**: Cursor with a live login
  ([cursor-live-check.md](cursor-live-check.md)), the harnesses on Windows, the browser UI on
  Linux and Windows, and the memory tools through Codex with a stronger local model.
- **Measure the instruction-file check** on more real instruction files, and tune its thresholds.
- **`bench` with your whole current setup**: an arm that copies your MCP servers, hooks and
  memory files (another memory tool included), so that tool is compared too, without touching its
  live data.
- **A browser UI without CDNs**, so it works offline, and more settings in it.
- **A larger measurement**: a rerun of the A/B as the memory grows, and a synthetic scale test.
- **Move to the next graphersal-serve** (today pinned to `=0.6.2`): its `/api/info` carries the
  host-neutral marker `protocol: "graphersal/1"` by itself, which the newer playground needs to
  recognise the host; name the host with `ContextBuilder::server_name` (the default is still
  `graphersal-dev`); the DEV badge now needs `ContextBuilder::dev(true)` (hosts answer
  `dev: false` otherwise), so leave it off unless wanted; `SERVER_ID` is renamed
  `DEFAULT_SERVER_NAME`. Check the browser UI's profile and the `ui` relay against it.

## Later

- **Isolated project stores**: a project's memory in a store of its own, to hand over or delete
  on its own.
- **People who don't use a terminal**: a desktop app with an install wizard, and a path for
  desktop chat apps such as Claude Desktop.
- **Rules from the graph into instruction files**: today the always-applying memories reach the
  agent through the start context; writing them into a harness's own instruction files is
  planned (`export` without `--to-files` says so).

Ideas beyond that: a code knowledge base as a second mode of the same tool, user-defined LLM tasks
stored in the database (for example "extract open TODOs from sessions"), and sharing a successful
memory structure with a team.
