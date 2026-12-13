use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const GIT_BINARY: &str = "/usr/bin/git";
const FIXED_DATE: &str = "2026-12-11T12:00:00+00:00";
const LARGE_REPLACED_LINES: usize = 9_990;

struct Fixture {
    root: PathBuf,
    commits: u32,
}

impl Fixture {
    fn create(parent: &Path, name: &str) -> Fixture {
        let root = parent.join(name);
        if root.exists() {
            fs::remove_dir_all(&root).expect("old fixture removed");
        }
        fs::create_dir_all(&root).expect("fixture folder made");
        let fixture = Fixture { root, commits: 0 };
        fixture.git(&["init", "-q", "-b", "main"]);
        fixture.git(&["config", "user.name", "Obelus Fixture"]);
        fixture.git(&["config", "user.email", "fixture@obelus.invalid"]);
        fixture.git(&["config", "core.autocrlf", "false"]);
        fixture.git(&["config", "commit.gpgsign", "false"]);
        fixture
    }

    fn git(&self, args: &[&str]) {
        let status = Command::new(GIT_BINARY)
            .current_dir(&self.root)
            .args(["-c", "protocol.file.allow=always"])
            .args(args)
            .env("GIT_AUTHOR_DATE", FIXED_DATE)
            .env("GIT_COMMITTER_DATE", FIXED_DATE)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .expect("git runs");
        if !status.status.success() {
            panic!("git {} failed in {}: {}", args.join(" "), self.root.display(), String::from_utf8_lossy(&status.stderr));
        }
    }

    fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
        let full = self.root.join(path);
        if let Some(folder) = full.parent() {
            fs::create_dir_all(folder).expect("folder made");
        }
        fs::write(full, bytes).expect("file written");
    }

    fn commit_all(&mut self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
        self.commits += 1;
    }
}

fn numbered_lines(count: usize, prefix: &str) -> String {
    (1..=count).map(|number| format!("{prefix} {number:02}\n")).collect()
}

fn replaced_line(text: &str, line_number: usize, replacement: &str) -> String {
    text.lines()
        .enumerate()
        .map(|(index, line)| if index + 1 == line_number { replacement.to_string() } else { line.to_string() })
        .map(|line| line + "\n")
        .collect()
}

type FixtureBuilder = (&'static str, usize, fn(&Path) -> Fixture);

struct Built {
    name: &'static str,
    expected_entries: usize,
    expected_commits: u32,
    fixture: Fixture,
}

fn multiple_hunks(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "multiple-hunks");
    let text = numbered_lines(65, "line");
    fixture.write("notes.txt", &text);
    fixture.commit_all("notes");
    let edited = replaced_line(&replaced_line(&replaced_line(&text, 4, "line 04 changed"), 6, "line 06 changed"), 50, "line 50 changed");
    fixture.write("notes.txt", edited);
    fixture
}

fn new_file(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "new-file");
    fixture.write("kept.txt", "kept\n");
    fixture.commit_all("kept");
    fixture.write("new.txt", "first line\nsecond line\n");
    fixture
}

fn deleted_file(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "deleted-file");
    fixture.write("gone.txt", "one\ntwo\nthree\n");
    fixture.write("kept.txt", "kept\n");
    fixture.commit_all("two files");
    fs::remove_file(fixture.root.join("gone.txt")).expect("file removed");
    fixture
}

fn rename(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "rename");
    fixture.write("before.txt", numbered_lines(20, "row"));
    fixture.commit_all("before");
    fixture.git(&["mv", "before.txt", "after.txt"]);
    fixture
}

fn binary(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "binary");
    fixture.write("image.bin", [0u8, 1, 2, 3, 0, 255, 254, 0]);
    fixture.commit_all("binary");
    fixture.write("image.bin", [0u8, 9, 8, 7, 0, 255, 254, 0, 42]);
    fixture
}

fn mode_only(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "mode-only");
    fixture.write("script.sh", "#!/bin/sh\necho hello\n");
    fixture.commit_all("script");
    let path = fixture.root.join("script.sh");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("mode set");
    fixture
}

fn no_newline(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "no-newline");
    fixture.write("tail.txt", "one\ntwo\nthree");
    fixture.commit_all("no final newline");
    fixture.write("tail.txt", "one\ntwo changed\nthree changed");
    fixture
}

fn latin1(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "latin1");
    fixture.write("caf.txt", b"first\ncaf\xe9 au lait\nlast\n");
    fixture.commit_all("latin-1");
    fixture.write("caf.txt", b"first\ncaf\xe9 noir\nlast\n");
    fixture
}

fn crlf(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "crlf");
    fixture.write("windows.txt", "one\r\ntwo\r\nthree\r\n");
    fixture.commit_all("crlf");
    fixture.write("windows.txt", "one\r\ntwo changed\r\nthree\r\n");
    fixture
}

fn whitespace(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "whitespace");
    let text = numbered_lines(30, "item");
    fixture.write("list.txt", &text);
    fixture.commit_all("list");
    let edited = replaced_line(&replaced_line(&text, 3, "item  03"), 25, "item 25 changed");
    fixture.write("list.txt", edited);
    fixture
}

fn submodule(parent: &Path) -> Fixture {
    let mut inner = Fixture::create(parent, "submodule-source");
    inner.write("inner.txt", "inner\n");
    inner.commit_all("inner one");
    let mut fixture = Fixture::create(parent, "submodule");
    fixture.write("top.txt", "top\n");
    fixture.commit_all("top");
    let source = inner.root.display().to_string();
    fixture.git(&["submodule", "add", "-q", &source, "inner"]);
    fixture.commit_all("add submodule");
    let checkout = Fixture { root: fixture.root.join("inner"), commits: 0 };
    checkout.write("inner.txt", "inner two\n");
    checkout.git(&["commit", "-q", "-am", "inner two"]);
    fixture
}

fn lfs_pointer(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "lfs-pointer");
    let pointer = |oid: &str, size: u32| format!("version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize {size}\n");
    fixture.write("asset.psd", pointer(&"a".repeat(64), 1024));
    fixture.commit_all("pointer");
    fixture.write("asset.psd", pointer(&"b".repeat(64), 2048));
    fixture
}

fn large(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "large");
    fixture.write("big.txt", numbered_lines(LARGE_REPLACED_LINES + 20, "before"));
    fixture.commit_all("big");
    let mut edited: String = numbered_lines(LARGE_REPLACED_LINES, "after");
    edited.extend((LARGE_REPLACED_LINES + 1..=LARGE_REPLACED_LINES + 20).map(|number| format!("before {number:02}\n")));
    fixture.write("big.txt", edited);
    fixture
}

fn branched_history(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "branched-history");
    fixture.write("base.txt", "base\n");
    fixture.commit_all("base");
    for (branch, file) in [("spike/one", "one.txt"), ("spike/two", "two.txt")] {
        fixture.git(&["checkout", "-q", "-b", branch, "main"]);
        fixture.write(file, "first\n");
        fixture.commit_all(&format!("{branch}: first"));
        fixture.write(file, "first\nsecond\n");
        fixture.commit_all(&format!("{branch}: second"));
        fixture.git(&["checkout", "-q", "main"]);
        fixture.write("base.txt", format!("base\n{branch} landed\n"));
        fixture.commit_all(&format!("main before {branch}"));
        fixture.git(&["merge", "-q", "--no-ff", "-m", &format!("merge {branch}"), branch]);
        fixture.commits += 1;
    }
    fixture
}

fn external_edit(parent: &Path) -> Fixture {
    let mut fixture = Fixture::create(parent, "external-edit");
    fixture.write("watched.txt", "watched\n");
    fixture.commit_all("watched");
    fixture
}

fn status_entries(root: &Path) -> usize {
    let output = Command::new(GIT_BINARY).current_dir(root).args(["status", "--porcelain=v1", "-z", "--untracked-files=all"]).output().expect("git status runs");
    let mut count = 0;
    let mut records = output.stdout.split(|byte| *byte == 0).filter(|record| !record.is_empty());
    while let Some(record) = records.next() {
        count += 1;
        if record.first() == Some(&b'R') || record.first() == Some(&b'C') {
            records.next();
        }
    }
    count
}

fn commit_count(root: &Path) -> u32 {
    let output = Command::new(GIT_BINARY).current_dir(root).args(["rev-list", "--count", "--all"]).output().expect("git rev-list runs");
    String::from_utf8_lossy(&output.stdout).trim().parse().unwrap_or(0)
}

fn main() {
    let parent = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".out/fixtures".to_string()));
    fs::create_dir_all(&parent).expect("fixtures folder made");
    let parent = parent.canonicalize().expect("fixtures folder resolves");
    let builders: [FixtureBuilder; 15] = [
        ("multiple-hunks", 1, multiple_hunks),
        ("new-file", 1, new_file),
        ("deleted-file", 1, deleted_file),
        ("rename", 1, rename),
        ("binary", 1, binary),
        ("mode-only", 1, mode_only),
        ("no-newline", 1, no_newline),
        ("latin1", 1, latin1),
        ("crlf", 1, crlf),
        ("whitespace", 1, whitespace),
        ("submodule", 1, submodule),
        ("lfs-pointer", 1, lfs_pointer),
        ("large", 1, large),
        ("branched-history", 0, branched_history),
        ("external-edit", 0, external_edit),
    ];
    let built: Vec<Built> = builders
        .into_iter()
        .map(|(name, expected_entries, build)| {
            let fixture = build(&parent);
            let expected_commits = fixture.commits;
            Built { name, expected_entries, expected_commits, fixture }
        })
        .collect();
    let mut matching = 0;
    for entry in &built {
        let entries = status_entries(&entry.fixture.root);
        let commits = commit_count(&entry.fixture.root);
        let matches = entries == entry.expected_entries && commits == entry.expected_commits;
        matching += usize::from(matches);
        println!("{:<18} entries {} (expected {})  commits {} (expected {})  {}", entry.name, entries, entry.expected_entries, commits, entry.expected_commits, if matches { "ok" } else { "MISMATCH" });
    }
    println!("{matching} of {} fixtures match, in {}", built.len(), parent.display());
    if matching != built.len() {
        std::process::exit(1);
    }
}
