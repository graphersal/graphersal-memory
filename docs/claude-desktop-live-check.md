# Claude Code in the Claude desktop app: live check

The Claude desktop app's Code tab runs Claude Code with the terminal's files, so graphersal-memory
needs no install of its own there ([Harnesses](harnesses.md#in-the-claude-desktop-app)). This
checklist shows it works. It takes about 15 minutes on macOS with the app and graphersal-memory
installed for Claude Code (`graphersal-memory install --harness claude-code`). Save what each
step shows.

## Steps

1. **Found without a terminal `claude`.** `graphersal-memory install --dry-run --harness
   claude-code` lists Claude Code. With `claude` on your `PATH` this proves little: the unit
   tests cover the app's program alone.

2. **Restart the app** (quit it, open it again) so it reads the configuration again.

3. **MCP server.** In a Code session on a folder that is a git repository, ask: "Which MCP tools
   of graphersal-memory do you have?"
   - Are `memories`, `recall`, `memory`, `remember`, `forget`, `pin`, `conflicts`, `settle`,
     `sessions` and `session` listed?

4. **Start context.** In a new session, ask: "What do the graphersal-memory memories that always
   apply say?"
   - Does it answer from the start context (your pinned and feedback memories) without calling a
     tool? Then the SessionStart hook ran.

5. **A memory round trip.** Ask it to remember a made-up project fact, then in a new session in
   the same folder ask about it.
   - Is it found? Does `graphersal-memory ui` show it under that folder's project?

6. **A chat without a folder.** Start a session without choosing a folder, ask it to remember a
   made-up fact, then start another such session and ask about it.
   - Is it found? Does the UI's project list show one "Claude desktop scratch" for both?

7. **Sessions.** After the sessions above (or a `session-end`), run
   `graphersal-memory status`.
   - Are the app's sessions counted? Does `sessions` in a new session find what was said?

8. **The daemon started by the app.** Quit the app and every terminal Claude Code session, end
   the daemon with `kill <pid>` (the pid from `graphersal-memory status`; not `daemon stop`,
   after which no session starts a daemon again until you start one), open the app and start a
   Code session, so the app's MCP server starts the daemon with the app's environment. Then
   `graphersal-memory doctor`.
   - Is the daemon running and `doctor` clean? With summaries on: does it say
     `summaries: on, through claude`, and does a finished session get its summary?

9. **Done.** Note the app's version (Claude → About) and its Claude Code version (the folder name
   under `~/Library/Application Support/Claude/claude-code/`).

## Not covered

- The Windows app: where it keeps its `claude` and its scratch folders is not known yet.
- Cowork sessions run in a virtual machine without graphersal-memory.
