# Command cheat sheet

`graphersal-memory <command> --help` has every option. Harnesses: `claude-code`, `opencode`,
`codex`, `cursor`, `codewhale`, `dsh`, `qwen`, `all`.

## install

```sh
graphersal-memory install                         # wizard: asks, shows the plan, asks once more
graphersal-memory install --dry-run               # the plan only, nothing changes
graphersal-memory install --harness codex         # one harness (default: the wizard offers those found)
graphersal-memory install --harness all --yes     # every harness found, no questions
```

| Option | What it does |
|---|---|
| `--harness <h>` | Which harness(es) to set up |
| `--dry-run` | Show what would change, no questions |
| `-y`, `--yes` | Every question takes its default or its flag |
| `--language english\|any` | Memory language (default `english`) |
| `--model <repo>\|builtin` | Embedding model; `builtin` = no download |
| `--no-import` | Do not import the existing file memory now |
| `--keep-auto-memory` | Leave the harness's own auto-memory on |
| `--enable-develop` | Also register the develop MCP server |
| `--summaries` | Switch session summaries on (costs model usage) |
| `--refresh` | After a manual upgrade: bring the installed parts up to this version |

Running it again changes only what differs.

## upgrade

```sh
graphersal-memory upgrade            # plan, ask, install the latest release, restart the daemon
graphersal-memory upgrade --check    # only: is there a newer release?
graphersal-memory upgrade --dry-run  # the plan only
graphersal-memory upgrade --yes      # no question
```

## status, doctor

```sh
graphersal-memory status   # daemon, stores, what is installed where
graphersal-memory doctor   # checks the installation, says how to fix each problem
```

## ui

```sh
graphersal-memory ui                         # opens the browser UI
graphersal-memory ui --no-browser --port 0   # print the address only; --port picks the port
```

Runs until Ctrl+C, or 15 minutes after its last browser tab closed.

## uninstall

```sh
graphersal-memory uninstall --dry-run              # what would be removed
graphersal-memory uninstall                        # every harness it is installed in, asks first
graphersal-memory uninstall --harness cursor --yes # one harness, no question
graphersal-memory uninstall --purge                # also delete the data directory (every memory)
```

| Option | What it does |
|---|---|
| `--harness <h>` | Which harness(es) (default: all it is installed in) |
| `--dry-run` | Show what would change |
| `-y`, `--yes` | Do not ask |
| `--purge` | Also delete the data directory with every memory |
| `--no-export` | Skip writing the memories back into the harness's file memory first |
| `--disable-develop` | Only unregister the develop MCP server |

Removes exactly what install added; your configuration comes back byte for byte.

## Every command

`--data-dir <dir>` (or `GRAPHERSAL_MEMORY_DIR`) and `--run-dir <dir>`
(or `GRAPHERSAL_MEMORY_RUN_DIR`) pick another data or run directory.
