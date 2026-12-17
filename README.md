# Obelus

Obelus draws what changed in a git checkout. It finds the functions that changed and the calls between them, then shows them as diagrams:

- **Sequence diagrams**: one for each changed entry function, showing the calls it makes in order.
- **A component diagram**: the Component level of the [C4 model](https://c4model.com). It has a box for each folder with changed functions and an arrow for each folder that calls another.

Obelus watches the folder and redraws the diagrams when a file changes. It reads committed, uncommitted and untracked files.

Calls come from each language's own language server, not from text matching.

## Requirements

- macOS
- git
- A Rust toolchain (the version is set in `rust-toolchain.toml`)
- The language server for each language you want to read:

| Language | Files | Server Obelus runs |
|---|---|---|
| Rust | `.rs` | `rust-analyzer` |
| Swift | `.swift` (Swift packages and Xcode projects) | `sourcekit-lsp` (comes with Xcode) |
| Kotlin | `.kt`, `.kts` | `kotlin-lsp` |
| TypeScript | `.ts`, `.tsx`, `.mts`, `.cts` | `tsc --lsp` (TypeScript 7) |

When a server is missing, Obelus lists those files as not read, with the reason, and draws the rest.

## Install

```sh
make install
```

This builds a release binary and copies it to `~/.local/bin/obelus`. Make sure `~/.local/bin` is on your `PATH`. If `obelus serve` is running, `make install` stops it. Start it again after the install.

## Use

Start the engine:

```sh
obelus serve
```

This prints the URL of the page, for example `http://127.0.0.1:7337/<key>/`. The page works only on your machine. Use `--port` to change the port.

Watch a checkout:

```sh
obelus watch ~/code/my-app
```

Open the page to see the watch. The page shows:

- The changed files, each with its diff. A diff of more than 500 changed lines starts folded. Click the chevron on its header to open it.
- A sequence diagram for each changed entry function.
- The component diagram, opened with the **Components** button.

The page updates by itself when you edit, commit or push.

## Comparisons

A comparison says which changes a watch counts. It is the one input every command and tool takes, and it is `uncommitted` when you leave it out.

| Comparison | What it counts |
|---|---|
| `uncommitted` | The work not committed yet |
| `unpushed` | Every commit not pushed yet, and the work not committed |
| `rebase [<onto>]` | How your commits and uncommitted work differ from the commits you pushed before you rebased onto `<onto>` (`origin/HEAD` when left out) |
| `range [<old-base>..<old-tip>] <new-base>[..<new-tip>]` | The commits after `<new-base>`, up to `<new-tip>` or the folder as it is now. With the old series, how they differ from it |

Every comparison is a range diff: a new series of commits, and an optional old series to compare it with. `<base>..<tip>` means the commits after `<base>`, up to and including `<tip>`, as in git. With no old series, the change is the new series' diff. With an old series, the change is the diff between the two series' diffs, the way `git range-diff` compares them, and the file panel shows two marks on each line: the first says how the line changed between the series, the second what the line does in its own diff.

Commit names such as `HEAD` and `@{upstream}` are looked up again on every redraw, so `uncommitted` follows each commit and `unpushed` follows each push.

## Commands

| Command | What it does |
|---|---|
| `obelus serve [--port <port>]` | Runs the engine and prints the page's URL |
| `obelus watch <folder> [<comparison>]` | Starts watching a git checkout |
| `obelus compare <id> <comparison>` | Sets which changes a watch counts |
| `obelus watches` | Lists the watches and the page's URL |
| `obelus read <id> [--file <path>]` | Prints a watch's graph as JSON |
| `obelus draw <id> [--file <path>]` | Prints a watch's graph as SVG |
| `obelus unwatch <id>` | Stops a watch |
| `obelus graph <folder> <out> [<comparison>]` | Writes `sequences.json` and `sequences.svg` once, with no engine |
| `obelus mcp` | Serves the Obelus tools to an agent over stdio |

With `--file`, `read` and `draw` keep only the sequences that pass through that file.

## Use with an agent

`obelus mcp` is an MCP server. It gives an agent four tools:

- `start_watching`: watch a folder with a comparison.
- `read_graph`: read the changed functions and their calls as JSON.
- `set_comparison`: set which changes a watch counts. The comparison is an object with a `mode` of `onlyUncommitted`, `onlyUnpushed`, `againstRebase` (with an optional `onto`) or `rangeDiff` (with `new` and an optional `old`, each a `base` and a `tip`).
- `stop_watching`: stop a watch.

To add it to Claude Code:

```sh
claude mcp add obelus -- obelus mcp
```

Keep `obelus serve` running. The agent's watches show on the same page.

## How the code is laid out

```
src/            the obelus binary
  api/          CLI, HTTP page server, MCP server, local socket
  service/      the engine: watches, builds and drawings
  domain/       watch and build records
  infra/        git, file watcher, SQLite store, language servers, highlighting
page/           the page (HTML, CSS, JS), built into the binary

core/draw       turns diagram data into SVG
   │ uses
core/uml        the call graph, and the sequence and component data built from it
   │ uses
core/diff       line diffs and word-level matching
```

The `core` crates do no input or output. The binary gives them git and the language servers through the traits in `core/uml/src/ports.rs`.

Obelus keeps its data in `~/Library/Application Support/Obelus`.

## Development

```sh
make build    # release build
make lint     # clippy with warnings as errors, and a format check
```

## License

MIT. See [LICENSE](LICENSE).
