use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

use crate::api::commands::dispatch;
use crate::common::error::AppError;
use crate::infra::git::GIT_BINARY;
use crate::state::AppState;

const DEFAULT_FIXTURES: &str = ".out/fixtures";
const COPIES_FOLDER: &str = "check";
const FIXTURES_FLAG: &str = "--fixtures";
const NOTES: &str = "notes.txt";
const LINE_04: usize = 3;
const LINE_06: usize = 5;
const LINE_50: usize = 49;
const WHITESPACE_REAL_EDIT_LINE: usize = 24;
const COMMIT_TITLE: &str = "check commit";
const COMMIT_DESCRIPTION: &str = "made by obelus check";

enum Miss {
    Failed(String),
    NotBuilt(String),
}

impl From<AppError> for Miss {
    fn from(error: AppError) -> Self {
        match error {
            AppError::NotBuilt { command, lane } => Miss::NotBuilt(format!("{command}, lane {lane}")),
            other => Miss::Failed(other.to_string()),
        }
    }
}

type Checked = Result<(), Miss>;

fn failed<T>(reason: impl Into<String>) -> Result<T, Miss> {
    Err(Miss::Failed(reason.into()))
}

#[derive(Clone, Copy)]
enum Side {
    Unstaged,
    Staged,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Side::Unstaged => "unstaged",
            Side::Staged => "staged",
        }
    }
}

struct CheckRepo {
    root: PathBuf,
    state: AppState,
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

impl CheckRepo {
    fn opened(root: PathBuf) -> Result<CheckRepo, Miss> {
        let repo = CheckRepo { root, state: AppState::default() };
        repo.call("open_repo", json!({ "path": repo.root.display().to_string() }))?;
        Ok(repo)
    }

    fn copied(fixtures: &Path, fixture: &str, copies: &Path, case: &str) -> Result<CheckRepo, Miss> {
        let root = copies.join(case);
        if root.exists() {
            fs::remove_dir_all(&root).map_err(|error| Miss::Failed(format!("clearing {}: {error}", root.display())))?;
        }
        copy_folder(&fixtures.join(fixture), &root).map_err(|error| Miss::Failed(format!("copying {fixture}: {error}")))?;
        CheckRepo::opened(root)
    }

    fn reopened(&self) -> Result<CheckRepo, Miss> {
        CheckRepo::opened(self.root.clone())
    }

    fn call(&self, command: &str, args: Value) -> Result<Value, Miss> {
        Ok(dispatch(&self.state, command, &args.to_string())?)
    }

    fn git(&self, args: &[&str]) -> Result<Vec<u8>, Miss> {
        let output = Command::new(GIT_BINARY).current_dir(&self.root).args(args).output().map_err(|error| Miss::Failed(error.to_string()))?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            failed(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim()))
        }
    }

    fn index_bytes(&self, path: &str) -> Result<Vec<u8>, Miss> {
        self.git(&["show", &format!(":{path}")])
    }

    fn head_bytes(&self, path: &str) -> Result<Vec<u8>, Miss> {
        self.git(&["show", &format!("HEAD:{path}")])
    }

    fn worktree_bytes(&self, path: &str) -> Result<Vec<u8>, Miss> {
        fs::read(self.root.join(path)).map_err(|error| Miss::Failed(format!("reading {path}: {error}")))
    }

    fn outline(&self, side: Side, ignore_whitespace: bool) -> Result<Value, Miss> {
        self.call("diff_outline", json!({ "request": { "side": side.name(), "context": "aroundChanges", "ignoreWhitespace": ignore_whitespace } }))
    }

    fn hunk(&self, outline: &Value, file_path: &str, hunk_index: usize) -> Result<Value, Miss> {
        let file = outline["files"].as_array().into_iter().flatten().find(|file| file["path"] == file_path);
        let Some(file) = file else { return failed(format!("{file_path} not in the diff")) };
        let Some(hunk) = file["hunks"].get(hunk_index) else { return failed(format!("{file_path} has no hunk {hunk_index}")) };
        Ok(hunk.clone())
    }

    fn hunk_action(&self, command: &str, side: Side, ignore_whitespace: bool, file_path: &str, hunk_index: usize) -> Result<Value, Miss> {
        let outline = self.outline(side, ignore_whitespace)?;
        let hunk = self.hunk(&outline, file_path, hunk_index)?;
        self.call(command, json!({ "view": outline["view"], "hunk": hunk["key"] }))
    }

    fn lines_action(&self, command: &str, side: Side, file_path: &str, hunk_index: usize, texts: &[&str]) -> Result<Value, Miss> {
        let outline = self.outline(side, false)?;
        let hunk = self.hunk(&outline, file_path, hunk_index)?;
        let row = hunk["row"].as_u64().unwrap_or(0);
        let count = hunk["rows"].as_u64().unwrap_or(0);
        let rows = self.call("diff_rows", json!({ "view": outline["view"], "from": row, "count": count }))?;
        let changed = |row: &&Value| matches!(row["lineKind"].as_str(), Some("added") | Some("deleted"));
        let lines: Vec<Value> = rows.as_array().into_iter().flatten().filter(changed).filter(|row| texts.contains(&row["text"].as_str().unwrap_or_default())).map(|row| row["line"].clone()).collect();
        if lines.len() != texts.len() {
            return failed(format!("found {} of {} selected lines", lines.len(), texts.len()));
        }
        self.call(command, json!({ "view": outline["view"], "hunk": hunk["key"], "lines": lines }))
    }

    fn file_action(&self, command: &str, path: &str) -> Result<Value, Miss> {
        let status = self.call("status", json!({}))?;
        let entry = status["entries"].as_array().into_iter().flatten().find(|entry| entry["path"] == path);
        let Some(entry) = entry else { return failed(format!("{path} not in status")) };
        self.call(command, json!({ "snapshot": status["snapshot"], "entries": [entry["key"]] }))
    }
}

fn expect_bytes(what: &str, got: &[u8], wanted: &[u8]) -> Checked {
    if got == wanted {
        return Ok(());
    }
    let first_difference = got.iter().zip(wanted).position(|(left, right)| left != right).unwrap_or(got.len().min(wanted.len()));
    let around = |bytes: &[u8]| bytes.iter().skip(first_difference).take(6).map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" ");
    failed(format!("{what} differs at byte {first_difference}: has {}, wanted {}", around(got), around(wanted)))
}

fn mixed(base: &[u8], edited: &[u8], edited_lines: &[usize]) -> Vec<u8> {
    let base_lines: Vec<&[u8]> = base.split_inclusive(|byte| *byte == b'\n').collect();
    let edited_lines_text: Vec<&[u8]> = edited.split_inclusive(|byte| *byte == b'\n').collect();
    base_lines.iter().enumerate().flat_map(|(index, line)| if edited_lines.contains(&index) { edited_lines_text[index] } else { line }.iter().copied()).collect()
}

struct Case {
    name: &'static str,
    fixture: &'static str,
    run: fn(&CheckRepo) -> Checked,
}

fn stage_hunk(repo: &CheckRepo) -> Checked {
    let (head, work) = (repo.head_bytes(NOTES)?, repo.worktree_bytes(NOTES)?);
    repo.hunk_action("stage_hunk", Side::Unstaged, false, NOTES, 0)?;
    expect_bytes("index", &repo.index_bytes(NOTES)?, &mixed(&head, &work, &[LINE_04, LINE_06]))?;
    expect_bytes("worktree", &repo.worktree_bytes(NOTES)?, &work)
}

fn unstage_hunk(repo: &CheckRepo) -> Checked {
    let (head, work) = (repo.head_bytes(NOTES)?, repo.worktree_bytes(NOTES)?);
    repo.git(&["add", NOTES])?;
    repo.hunk_action("unstage_hunk", Side::Staged, false, NOTES, 0)?;
    expect_bytes("index", &repo.index_bytes(NOTES)?, &mixed(&head, &work, &[LINE_50]))?;
    expect_bytes("worktree", &repo.worktree_bytes(NOTES)?, &work)
}

fn discard_hunk(repo: &CheckRepo) -> Checked {
    let (head, work) = (repo.head_bytes(NOTES)?, repo.worktree_bytes(NOTES)?);
    repo.hunk_action("discard_hunk", Side::Unstaged, false, NOTES, 0)?;
    expect_bytes("index", &repo.index_bytes(NOTES)?, &head)?;
    expect_bytes("worktree", &repo.worktree_bytes(NOTES)?, &mixed(&head, &work, &[LINE_50]))
}

fn stage_lines(repo: &CheckRepo) -> Checked {
    let (head, work) = (repo.head_bytes(NOTES)?, repo.worktree_bytes(NOTES)?);
    repo.lines_action("stage_lines", Side::Unstaged, NOTES, 0, &["line 04", "line 04 changed"])?;
    expect_bytes("index", &repo.index_bytes(NOTES)?, &mixed(&head, &work, &[LINE_04]))?;
    expect_bytes("worktree", &repo.worktree_bytes(NOTES)?, &work)
}

fn unstage_lines(repo: &CheckRepo) -> Checked {
    let (head, work) = (repo.head_bytes(NOTES)?, repo.worktree_bytes(NOTES)?);
    repo.git(&["add", NOTES])?;
    repo.lines_action("unstage_lines", Side::Staged, NOTES, 0, &["line 04", "line 04 changed"])?;
    expect_bytes("index", &repo.index_bytes(NOTES)?, &mixed(&head, &work, &[LINE_06, LINE_50]))?;
    expect_bytes("worktree", &repo.worktree_bytes(NOTES)?, &work)
}

fn discard_lines(repo: &CheckRepo) -> Checked {
    let (head, work) = (repo.head_bytes(NOTES)?, repo.worktree_bytes(NOTES)?);
    repo.lines_action("discard_lines", Side::Unstaged, NOTES, 0, &["line 04", "line 04 changed"])?;
    expect_bytes("index", &repo.index_bytes(NOTES)?, &head)?;
    expect_bytes("worktree", &repo.worktree_bytes(NOTES)?, &mixed(&head, &work, &[LINE_06, LINE_50]))
}

fn whole_hunk_staged(path: &'static str) -> impl Fn(&CheckRepo) -> Checked {
    move |repo| {
        let work = repo.worktree_bytes(path)?;
        repo.hunk_action("stage_hunk", Side::Unstaged, false, path, 0)?;
        expect_bytes("index", &repo.index_bytes(path)?, &work)
    }
}

fn stage_hunk_latin1(repo: &CheckRepo) -> Checked {
    whole_hunk_staged("caf.txt")(repo)
}

fn stage_hunk_crlf(repo: &CheckRepo) -> Checked {
    whole_hunk_staged("windows.txt")(repo)
}

fn stage_hunk_no_newline(repo: &CheckRepo) -> Checked {
    whole_hunk_staged("tail.txt")(repo)
}

fn stage_hunk_new_file(repo: &CheckRepo) -> Checked {
    whole_hunk_staged("new.txt")(repo)
}

fn stage_lines_no_newline(repo: &CheckRepo) -> Checked {
    repo.lines_action("stage_lines", Side::Unstaged, "tail.txt", 0, &["three", "three changed"])?;
    expect_bytes("index", &repo.index_bytes("tail.txt")?, b"one\ntwo\nthree changed")
}

fn stage_hunk_ignoring_whitespace(repo: &CheckRepo) -> Checked {
    let path = "list.txt";
    let (head, work) = (repo.head_bytes(path)?, repo.worktree_bytes(path)?);
    repo.hunk_action("stage_hunk", Side::Unstaged, true, path, 0)?;
    expect_bytes("index", &repo.index_bytes(path)?, &mixed(&head, &work, &[WHITESPACE_REAL_EDIT_LINE]))
}

fn undo_discard(repo: &CheckRepo) -> Checked {
    let work = repo.worktree_bytes(NOTES)?;
    repo.hunk_action("discard_hunk", Side::Unstaged, false, NOTES, 0)?;
    repo.call("undo_discard", json!({}))?;
    expect_bytes("worktree", &repo.worktree_bytes(NOTES)?, &work)
}

fn undo_discard_after_restart(repo: &CheckRepo) -> Checked {
    let work = repo.worktree_bytes(NOTES)?;
    repo.lines_action("discard_lines", Side::Unstaged, NOTES, 0, &["line 04", "line 04 changed"])?;
    repo.reopened()?.call("undo_discard", json!({}))?;
    expect_bytes("worktree", &repo.worktree_bytes(NOTES)?, &work)
}

fn stage_file_untracked(repo: &CheckRepo) -> Checked {
    repo.file_action("stage_file", "new.txt")?;
    expect_bytes("index", &repo.index_bytes("new.txt")?, &repo.worktree_bytes("new.txt")?)
}

fn stage_file_binary(repo: &CheckRepo) -> Checked {
    repo.file_action("stage_file", "image.bin")?;
    expect_bytes("index", &repo.index_bytes("image.bin")?, &repo.worktree_bytes("image.bin")?)
}

fn stage_file_mode(repo: &CheckRepo) -> Checked {
    repo.file_action("stage_file", "script.sh")?;
    let listed = String::from_utf8_lossy(&repo.git(&["ls-files", "-s", "script.sh"])?).into_owned();
    if listed.starts_with("100755 ") { Ok(()) } else { failed(format!("index mode is {}", listed.split(' ').next().unwrap_or_default())) }
}

fn stage_file_deleted(repo: &CheckRepo) -> Checked {
    repo.file_action("stage_file", "gone.txt")?;
    let listed = repo.git(&["ls-files", "gone.txt"])?;
    if listed.is_empty() { Ok(()) } else { failed("gone.txt is still in the index") }
}

fn unstage_file_rename(repo: &CheckRepo) -> Checked {
    repo.file_action("unstage_file", "after.txt")?;
    let staged = repo.git(&["diff", "--cached", "--name-only"])?;
    if staged.is_empty() { Ok(()) } else { failed(format!("still staged: {}", String::from_utf8_lossy(&staged).trim())) }
}

fn commit_and_history(repo: &CheckRepo) -> Checked {
    repo.hunk_action("stage_hunk", Side::Unstaged, false, NOTES, 0)?;
    let done = repo.call("commit", json!({ "title": COMMIT_TITLE, "description": COMMIT_DESCRIPTION }))?;
    let head = String::from_utf8_lossy(&repo.git(&["rev-parse", "HEAD"])?).trim().to_string();
    if done["id"] != head.as_str() {
        return failed(format!("commit answered {}, HEAD is {head}", done["id"]));
    }
    let message = repo.git(&["log", "-1", "--format=%B"])?;
    expect_bytes("commit message", &message, format!("{COMMIT_TITLE}\n\n{COMMIT_DESCRIPTION}\n\n").as_bytes())?;
    let history = repo.call("history", json!({ "from": 0, "count": 1 }))?;
    let first = &history["commits"][0];
    if first["id"] == head.as_str() && first["title"] == COMMIT_TITLE { Ok(()) } else { failed("history does not show the new commit first") }
}

const CASES: [Case; 20] = [
    Case { name: "stage hunk", fixture: "multiple-hunks", run: stage_hunk },
    Case { name: "unstage hunk", fixture: "multiple-hunks", run: unstage_hunk },
    Case { name: "discard hunk", fixture: "multiple-hunks", run: discard_hunk },
    Case { name: "stage lines", fixture: "multiple-hunks", run: stage_lines },
    Case { name: "unstage lines", fixture: "multiple-hunks", run: unstage_lines },
    Case { name: "discard lines", fixture: "multiple-hunks", run: discard_lines },
    Case { name: "stage hunk", fixture: "latin1", run: stage_hunk_latin1 },
    Case { name: "stage hunk", fixture: "crlf", run: stage_hunk_crlf },
    Case { name: "stage hunk", fixture: "no-newline", run: stage_hunk_no_newline },
    Case { name: "stage lines", fixture: "no-newline", run: stage_lines_no_newline },
    Case { name: "stage hunk, whitespace off", fixture: "whitespace", run: stage_hunk_ignoring_whitespace },
    Case { name: "stage hunk", fixture: "new-file", run: stage_hunk_new_file },
    Case { name: "undo discard", fixture: "multiple-hunks", run: undo_discard },
    Case { name: "undo discard, restarted", fixture: "multiple-hunks", run: undo_discard_after_restart },
    Case { name: "stage file", fixture: "new-file", run: stage_file_untracked },
    Case { name: "stage file", fixture: "binary", run: stage_file_binary },
    Case { name: "stage file", fixture: "mode-only", run: stage_file_mode },
    Case { name: "stage file", fixture: "deleted-file", run: stage_file_deleted },
    Case { name: "unstage file", fixture: "rename", run: unstage_file_rename },
    Case { name: "commit, then history", fixture: "multiple-hunks", run: commit_and_history },
];

pub fn run_checks<'a>(mut arguments: impl Iterator<Item = &'a str>) -> i32 {
    let fixtures = PathBuf::from(if arguments.next() == Some(FIXTURES_FLAG) { arguments.next().unwrap_or(DEFAULT_FIXTURES) } else { DEFAULT_FIXTURES });
    let Ok(fixtures) = fixtures.canonicalize() else {
        println!("no fixtures at {}; run make fixtures first", fixtures.display());
        return 1;
    };
    let copies = fixtures.with_file_name(COPIES_FOLDER);
    let mut passed = 0;
    let mut not_built = 0;
    for (number, case) in CASES.iter().enumerate() {
        let outcome = CheckRepo::copied(&fixtures, case.fixture, &copies, &format!("{number:02}-{}", case.fixture)).and_then(|repo| (case.run)(&repo));
        let said = match outcome {
            Ok(()) => {
                passed += 1;
                "ok".to_string()
            }
            Err(Miss::NotBuilt(what)) => {
                not_built += 1;
                format!("not built ({what})")
            }
            Err(Miss::Failed(reason)) => format!("FAIL  {reason}"),
        };
        println!("{:<28} {:<16} {said}", case.name, case.fixture);
    }
    println!("{passed} of {} pass, {not_built} not built", CASES.len());
    i32::from(passed != CASES.len())
}
