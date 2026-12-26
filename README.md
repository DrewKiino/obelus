<p align="center"><img src="icons/icon.png" width="128" alt="The Obelus app icon"></p>

# Obelus

Obelus is a Mac app that shows what changed in a git checkout. It shows the diff of each changed file and a change map. The change map is the Component level of the [C4 model](https://c4model.com). It has a box for each folder with changed code and for each folder that this code calls. An arrow goes from the folder that calls to the folder that it calls.

Obelus updates when a file changes. It reads committed, uncommitted and untracked files. The calls come from the language server of each language, not from text matches.

## Install

1. Download [Obelus.zip](https://github.com/DrewKiino/obelus/releases/latest/download/Obelus.zip) from the latest release. The app is signed and notarized for Apple silicon Macs.
2. Open the zip and move Obelus.app to `/Applications`.
3. Link the command: `mkdir -p ~/.local/bin && ln -sfn /Applications/Obelus.app/Contents/MacOS/Obelus ~/.local/bin/obelus`. Make sure that `~/.local/bin` is on your `PATH`.

Obelus needs these items:

- macOS 26 or later, and git.
- A language server for each language that you want Obelus to read:

| Language | Files | Server |
|---|---|---|
| Rust | `.rs` | `rust-analyzer` |
| Swift | `.swift` (Swift packages and Xcode projects) | `sourcekit-lsp` (comes with Xcode) |
| Kotlin | `.kt`, `.kts` | `kotlin-lsp` |
| TypeScript | `.ts`, `.tsx`, `.mts`, `.cts` | `tsc --lsp` (TypeScript 7) |

When a server is not there, Obelus lists those files as not read, with the reason. It draws the other files.

### Build from source

Building needs a Rust toolchain (`rust-toolchain.toml` sets the version) and the Tauri CLI (`cargo install tauri-cli`).

```sh
make install
```

This command builds Obelus.app and puts it in `/Applications`. It also links `~/.local/bin/obelus` to the command in the app. Make sure that `~/.local/bin` is on your `PATH`. When Obelus runs, `make install` stops it first.

## Start

1. Watch a checkout: `obelus watch ~/code/my-app`.
2. Open Obelus from `/Applications`.

The top of the window has one tab for each watch. Click a tab to show its watch. Click × on a tab to stop the watch.

Below the tabs, the window has four views:

| View | What it shows |
|---|---|
| **History** | The commits of each branch. The commits that the diff covers have a mark. Use it to [choose the diff](#choose-the-diff-in-the-window). |
| **Files** | The changed files as a tree. Click a file to show only that file. Command-click adds or removes a file. Shift-click adds the files between 2 clicks. |
| **Diffs** | The diff of each changed file, inline or side by side. A diff of more than 500 changed lines starts folded. |
| **Map** | The change map. A box with more changed lines has a stronger colour. Click a box to show only its files and the boxes that connect to it. |

Yellow shows a changed line or box, green shows an added one, and red shows a removed one. The map does not show test files.

When git finds that a file was renamed, Obelus shows its old path and only the lines that changed.

The views sit in a maximum of 4 panes. Drag a view's tab onto a pane to move the view there. Drag it to the edge of a pane to make a new pane. Drag the line between 2 panes to change their sizes. Obelus keeps the layout and the sizes.

The window updates when you edit, commit or push.

## The helper

The Obelus helper runs the watches. The helper is Obelus.app with no window, and it has an icon in the menu bar.

- The window, the `obelus` command and agents start the helper when it does not run. They all use the same helper.
- Close the window or press Command-Q, and the helper continues to watch. Its Dock icon goes away.
- Click the menu bar icon and choose **Open Obelus** to show the window again.
- Choose **Quit Obelus** to stop the helper. The watches start again when Obelus starts.

## Tabs from other machines

Obelus on one machine can show the watches of another machine. Each Obelus reads only the checkouts on its own machine and sends the results to the machines that show them.

1. Install the same version of Obelus on the two machines.
2. Make sure that `ssh <machine>` connects without a password.
3. Connect one time: `obelus connect <machine>`. Obelus connects again each time it starts.

Click **+** after the tabs to open a watch of a connected machine. Its tab has a blue wireless mark. The mark is grey while Obelus connects again.

- A watch streams only while at least one machine shows it. The status line of the watch gives the names of those machines.
- When you click × on the tab, the stream to your machine stops. The watch continues on its own machine.
- When you change the diff in the tab, it changes for each machine that shows the watch.
- A connection works in the two directions. Each of the two machines can show the watches of the other one.

## Comparisons

A comparison tells Obelus which changes to count. Each command and each agent tool takes one. When you do not give one, Obelus uses `uncommitted`.

| Comparison | What it counts |
|---|---|
| `uncommitted` | The work that you did not commit |
| `unpushed` | Each commit that you did not push, and the work that you did not commit |
| `default` | What the folder has that the default branch (`origin/HEAD`) does not have, since the two split |
| `range [<old-base>..<old-tip>] <new-base>[..<new-tip>]` | The commits after `<new-base>`, up to `<new-tip>` or the folder as it is now. With the old series, how the two series differ |
| `branch [<a>] <b>` | What `<a>` has that `<b>` does not have, since the two split. Without `<a>`, Obelus uses the folder as it is now |
| `commits <commit>... [uncommitted]` | What the commits change together, applied in sequence onto the parent of the oldest one. Obelus skips a commit that needs a commit you did not select |

With an old series, Obelus shows how the diffs of the two series differ, as `git range-diff` does. Each line then has two marks: how the line changed between the series, and what it does in its own diff.

Obelus finds commit names such as `HEAD` and `@{upstream}` again at each redraw. Thus `uncommitted` follows each commit, and `unpushed` follows each push.

## Choose the diff in the window

| Do this in History | The diff becomes |
|---|---|
| Choose **Diff Settings** > Only uncommitted, Only unpushed or Against default | `uncommitted`, `unpushed` or `default` |
| Click a commit of the checked-out branch | That commit. Click it again to go back to the diff from before |
| Command-click commits, or click one and Shift-click another | `commits`, for the commits that you selected |
| Click the name of a branch that another watch has checked out | The same diff. The window shows that watch |
| Command-click two branch names | `branch`: the second branch against the first |
| Command-click **Uncommitted changes** and a branch name | `branch`: the folder as it is now against that branch |

The **Diff Settings** button shows the diff that the watch uses, for example "Against default" or "3 commits".

## Commands

| Command | What it does |
|---|---|
| `obelus watch <folder> [<comparison>]` | Starts a watch on a git checkout |
| `obelus diff <id> <comparison>` | Sets which changes a watch counts |
| `obelus watches [<machine>]` | Lists the tabs, or the watches of a connected machine |
| `obelus read <id>` | Prints the changed files and the change map of a watch as JSON |
| `obelus unwatch <id>` | Stops a watch |
| `obelus connect [<user>@]<machine>` | Connects to the Obelus of another machine over ssh |
| `obelus disconnect <machine>` | Stops that connection and closes its tabs |
| `obelus machines` | Lists the machines and shows if they are connected |
| `obelus subscribe <machine>/<id>` | Opens a watch of another machine in a tab here |
| `obelus subscribe <id> <machine>` | Opens a watch of this machine in a tab on a connected machine |
| `obelus unsubscribe <id> [<machine>]` | Closes a tab that `subscribe` opened |
| `obelus graph <folder> <out> [<comparison>]` | Writes `changes.json` and `change-map.svg` one time, without the helper |
| `obelus mcp` | Gives the Obelus tools to an agent over stdio |

## Use with an agent

`obelus mcp` is an MCP server with eight tools:

- `start_watching`: starts a watch on a folder with a comparison.
- `read_changes`: reads the changed files and the change map as JSON.
- `set_diff`: sets which changes a watch counts.
- `stop_watching`: stops a watch.
- `list_watches`: lists the tabs, or the watches of a connected machine.
- `list_machines`: lists the machines and shows if they are connected.
- `subscribe`: opens a watch in a tab on another machine, or a watch of another machine in a tab here.
- `unsubscribe`: closes that tab.

In `set_diff`, the comparison is an object with a `mode`. The modes are `onlyUncommitted`, `onlyUnpushed`, `againstDefault`, `rangeDiff`, `againstBranch` and `commits`. The tool description gives the fields of each mode.

Add Obelus to Claude Code:

```sh
claude mcp add obelus -- obelus mcp
```

The watches of an agent show in the same window as your watches.

## Code

```
src/            the Obelus app, which is also the obelus command
  api/          the app and its window, CLI, MCP server, local socket
  service/      the engine: watches and builds, and the links to other machines
  domain/       watch and build records, file diffs, the traits of the app
  infra/        git, file watcher, SQLite store, highlights, ssh
page/           the page in the window (HTML, CSS, JS), built into the binary
icons/          the app icon (AppIcon.icon) and the menu bar icon

core/language-servers   asks the language server of each language for functions and calls
core/draw               turns the change map into SVG
   │ both use
core/uml                the call graph, and the change map from it
   │ uses
core/diff               reads git diffs, finds the lines that match and that moved
```

`core/diff`, `core/uml` and `core/draw` do no input or output. The binary gives them git and the language servers through the traits in `core/uml`.

Obelus keeps its data in `~/Library/Application Support/Obelus`.

## Development

```sh
make build    # builds Obelus.app
make icons    # compiles icons/AppIcon.icon into the icon files for the build
make lint     # runs clippy with warnings as errors, and a format check
```

`make build` signs with the first Developer ID Application identity in the keychain, or signs ad hoc when there is none. Set `APPLE_SIGNING_IDENTITY` to choose another identity.

To publish a release, set the same version in `Cargo.toml` and `tauri.conf.json`, then push the tag `v<version>`. The release workflow builds, signs and notarizes Obelus.app on GitHub Actions, and attaches Obelus.zip to the release.

## License

MIT. See [LICENSE](LICENSE).
