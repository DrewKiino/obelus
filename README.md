# Obelus

Obelus shows what changed in a git checkout: the diff of each changed file, and a change map. The change map is the Component level of the [C4 model](https://c4model.com). It has a box for each folder with changed functions and an arrow for each folder that calls another.

Obelus watches the folder and updates when a file changes. It reads committed, uncommitted and untracked files.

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

Open the page to see the watch. The page has five views, from left to right:

- **Branches**: every watch. Click one to show it.
- **History**: every branch's commits, with the commits the diff covers marked. The commits on the checked-out branch that the default branch (`origin/HEAD`) does not have come first. A line divides them from the other commits, which follow newest first. Use it to choose the diff, as described in [Choosing the diff on the page](#choosing-the-diff-on-the-page).
- **Files**: the changed files as a tree. Files git does not track yet, and folders that hold only those files, are a little lighter. Click a file to select only that file. Click it again to clear the selection. Command-click adds or removes one file, and Shift-click selects every file between the last file you clicked and this one. When files are selected, Diffs shows only those files and the Map focuses their boxes.
- **Diffs**: each changed file with its diff. A diff of more than 500 changed lines starts folded. Click the chevron on its header to open it. The two buttons at the top show the diffs inline, with removed lines above added lines, or side by side, with the old file on the left and the new file on the right. Inline is the default, and Obelus keeps the choice in its settings.
- **Map**: the change map. Each folder is a frame inside its parent folder's frame. Each box shows how many lines changed in its folder, and its colour is stronger when more lines changed: the box with the most lines is at full colour, and a box with no changes is lightest. Test files are not on the map: files in an Xcode test target, under `Tests/` in a Swift package, under `src/test` or `src/androidTest` in Kotlin, under `tests/` in Rust, and TypeScript files named `.test.` or `.spec.` or under `__tests__`. The buttons at the top show all the boxes, or only the boxes with changes. Click a box to select its files, which shows only those files in Diffs, and to show only the box, the boxes it connects to and the lines between them. Click the box again, or click an empty part of the Map, to clear the selection and show everything.

The views sit in at most four panes, so at least two views share a pane. Diffs and Map share one at the start. Each view has a tab at the top of its pane. Click a tab to choose which view a shared pane shows. Drag a tab onto another pane's tabs, or onto the middle of that pane, to move the view into that pane. Drag a tab to the left or right edge of a pane to give the view its own pane beside it, when there are fewer than four. A pane that holds Diffs or Map fills the rest of the page, every other pane is 15%, and an empty 52-pixel column sits on the left. Obelus keeps the layout in its settings.

The page updates by itself when you edit, commit or push.

## Comparisons

A comparison says which changes a watch counts. It is the one input every command and tool takes, and it is `uncommitted` when you leave it out.

| Comparison | What it counts |
|---|---|
| `uncommitted` | The work not committed yet |
| `unpushed` | Every commit not pushed yet, and the work not committed |
| `default` | What the folder as it is now has that the default branch (`origin/HEAD`) lacks, since the two split |
| `range [<old-base>..<old-tip>] <new-base>[..<new-tip>]` | The commits after `<new-base>`, up to `<new-tip>` or the folder as it is now. With the old series, how they differ from it |
| `branch [<a>] <b>` | What `<a>` (the folder as it is now when left out) has that `<b>` lacks, since the two split |
| `commits <commit>... [uncommitted]` | What the commits change together, applied in order onto the parent of the oldest one. A commit that needs a commit left out is skipped |

Every comparison except `commits` is a range diff: a new series of commits (`<base>..<tip>`, as in git), and an optional old series. With no old series, the change is the new series' diff. With an old series, it is the difference between the two series' diffs, as `git range-diff` shows it, and each line in the file panel has two marks: how the line changed between the series, then what it does in its own diff.

Commit names such as `HEAD` and `@{upstream}` are looked up again on every redraw, so `uncommitted` follows each commit and `unpushed` follows each push.

## Choosing the diff on the page

| Do this in the history | The diff becomes |
|---|---|
| Choose **Diff Settings** > Only uncommitted, Only unpushed or Against default | `uncommitted`, `unpushed` or `default` |
| Click a commit of the checked-out branch | That commit. Click it again to go back to the diff you had before |
| Cmd-click commits, or click one and Shift-click another to select the commits between | `commits`, for the commits of the checked-out branch you selected |
| Click the name of a branch that another watch has checked out | No change to the diff. The page shows that watch |
| Cmd-click two branch names | `branch`: the second against the first |
| Cmd-click **Uncommitted changes** and a branch name | `branch`: the folder as it is now against that branch |

The **Diff Settings** button shows the diff the watch uses now, for example "Against default" or "3 commits".

## Commands

| Command | What it does |
|---|---|
| `obelus serve [--port <port>]` | Runs the engine and prints the page's URL |
| `obelus watch <folder> [<comparison>]` | Starts watching a git checkout |
| `obelus diff <id> <comparison>` | Sets which changes a watch counts |
| `obelus watches` | Lists the watches and the page's URL |
| `obelus read <id>` | Prints a watch's changed files and change map as JSON |
| `obelus unwatch <id>` | Stops a watch |
| `obelus graph <folder> <out> [<comparison>]` | Writes `changes.json` and `change-map.svg` once, with no engine |
| `obelus mcp` | Serves the Obelus tools to an agent over stdio |

## Use with an agent

`obelus mcp` is an MCP server. It gives an agent four tools:

- `start_watching`: watch a folder with a comparison.
- `read_changes`: read the changed files and the change map as JSON.
- `set_diff`: set which changes a watch counts. The comparison is an object with a `mode` of `onlyUncommitted`, `onlyUnpushed`, `againstDefault`, `rangeDiff` (with `new` and an optional `old`, each a `base` and a `tip`), `againstBranch` (with `b` and an optional `a`) or `commits` (with `ids` and an optional `uncommitted`).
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
  service/      the engine: watches and builds
  domain/       watch and build records
  infra/        git, file watcher, SQLite store, language servers, highlighting
page/           the page (HTML, CSS, JS), built into the binary

core/draw       turns the change map into SVG
   │ uses
core/uml        the call graph, and the change map built from it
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
