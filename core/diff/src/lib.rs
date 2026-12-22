use indexmap::{IndexMap, IndexSet};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileKind {
    Added,
    #[default]
    Modified,
    Deleted,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub kind: FileKind,
    pub added: Vec<u32>,
    pub replacing: Vec<u32>,
    pub removed: Vec<u32>,
    pub removed_after: Vec<u32>,
    pub renamed_from: Option<String>,
    pub untracked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MovedLines {
    pub reference: String,
    pub from: String,
    pub to: String,
}

static HUNK_HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@").unwrap());

impl FileChange {
    pub fn added_file(path: &str, lines: usize) -> FileChange {
        FileChange {
            path: path.to_string(),
            kind: FileKind::Added,
            added: (1..=lines as u32).collect(),
            ..FileChange::default()
        }
    }

    pub fn untracked_file(path: &str, lines: usize) -> FileChange {
        FileChange {
            untracked: true,
            ..FileChange::added_file(path, lines)
        }
    }

    pub fn touches(&self, first: u32, last: u32) -> bool {
        let inside = |line: &u32| (first..=last).contains(line);
        self.added.iter().any(inside) || self.removed_after.iter().any(inside)
    }

    pub fn added_all(&self, first: u32, last: u32) -> bool {
        (first..=last).all(|line| self.added.binary_search(&line).is_ok())
    }
}

pub fn path_after(line: &str, prefix: &str) -> Option<String> {
    let path = line.strip_prefix(prefix)?;
    let path = path.strip_suffix('\t').unwrap_or(path);
    if path == "/dev/null" {
        return None;
    }
    Some(
        path.strip_prefix("b/")
            .or_else(|| path.strip_prefix("a/"))
            .unwrap_or(path)
            .to_string(),
    )
}

#[derive(Default)]
struct UnreadHunkLines {
    older: u32,
    newer: u32,
}

impl UnreadHunkLines {
    fn holds(&mut self, line: &str) -> bool {
        let (older, newer) = match line.as_bytes().first() {
            Some(b'-') => (1, 0),
            Some(b'+') => (0, 1),
            Some(b' ') => (1, 1),
            _ => return false,
        };
        if self.older < older || self.newer < newer {
            return false;
        }
        self.older -= older;
        self.newer -= newer;
        true
    }
}

pub fn parse_unified_zero(diff: &str) -> Vec<FileChange> {
    let mut files: Vec<FileChange> = Vec::new();
    let mut old_path: Option<String> = None;
    let mut renamed_from: Option<String> = None;
    let mut unread = UnreadHunkLines::default();
    for line in diff.lines() {
        if unread.holds(line) {
            continue;
        }
        if line.starts_with("diff --git") {
            old_path = None;
            renamed_from = None;
            continue;
        }
        if let Some(path) = line.strip_prefix("rename from ") {
            renamed_from = Some(path.to_string());
            continue;
        }
        if let Some(path) = line.strip_prefix("rename to ") {
            files.push(FileChange {
                path: path.to_string(),
                renamed_from: renamed_from.clone(),
                ..FileChange::default()
            });
            continue;
        }
        if line.starts_with("--- ") {
            old_path = path_after(line, "--- ");
            continue;
        }
        if line.starts_with("+++ ") {
            if renamed_from.is_some() {
                continue;
            }
            let new_path = path_after(line, "+++ ");
            let (path, kind) = match (&old_path, new_path) {
                (None, Some(path)) => (path, FileKind::Added),
                (Some(_), Some(path)) => (path, FileKind::Modified),
                (Some(path), None) => (path.clone(), FileKind::Deleted),
                (None, None) => continue,
            };
            files.push(FileChange {
                path,
                kind,
                ..FileChange::default()
            });
            continue;
        }
        let Some(header) = HUNK_HEADER.captures(line) else {
            continue;
        };
        let Some(file) = files.last_mut() else {
            continue;
        };
        let number = |at: usize, default: u32| {
            header
                .get(at)
                .and_then(|found| found.as_str().parse().ok())
                .unwrap_or(default)
        };
        let old_start = number(1, 0);
        let old_count = number(2, 1);
        let new_start = number(3, 0);
        let new_count = number(4, 1);
        unread = UnreadHunkLines {
            older: old_count,
            newer: new_count,
        };
        let added: Vec<u32> = (new_start..new_start + new_count).collect();
        file.removed.extend(old_start..old_start + old_count);
        if old_count > 0 && new_count == 0 {
            file.removed_after.push(new_start.max(1));
        }
        if old_count > 0 {
            file.replacing.extend(&added);
        }
        file.added.extend(added);
    }
    files
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveSyntax {
    Swift,
    Kotlin,
}

static SWIFT_FUNCTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\s*)(?:[@\w]+(?:\([^)]*\))?\s+)*func\s+(\w+)\s*\(([^)]*)").unwrap()
});
static KOTLIN_FUNCTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(\s*)(?:[@\w]+(?:\([^)]*\))?\s+)*fun\s+(?:<[^>]*>\s*)?(?:[\w.]+\.)?(\w+)\s*\(([^)]*)",
    )
    .unwrap()
});
static STRING_LITERAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""(?:\\.|[^"\\])*""#).unwrap());
static KOTLIN_LITERAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'"#).unwrap());

impl MoveSyntax {
    pub fn of(path: &str) -> Option<MoveSyntax> {
        if path.ends_with(".swift") {
            Some(MoveSyntax::Swift)
        } else if path.ends_with(".kt") || path.ends_with(".kts") {
            Some(MoveSyntax::Kotlin)
        } else {
            None
        }
    }

    fn function(self) -> &'static Regex {
        match self {
            MoveSyntax::Swift => &SWIFT_FUNCTION,
            MoveSyntax::Kotlin => &KOTLIN_FUNCTION,
        }
    }

    fn literals(self) -> &'static Regex {
        match self {
            MoveSyntax::Swift => &STRING_LITERAL,
            MoveSyntax::Kotlin => &KOTLIN_LITERAL,
        }
    }
}

fn selector(name: &str, params: &str) -> String {
    let labels: String = params
        .split(',')
        .map(str::trim)
        .filter(|param| !param.is_empty())
        .filter_map(|param| {
            let before_colon = param.split(':').next().unwrap_or_default();
            before_colon
                .split(char::is_whitespace)
                .find(|word| !word.is_empty())
                .map(|first| format!("{first}:"))
        })
        .collect();
    format!("{name}({labels})")
}

pub fn scopes(lines: &[String], language: MoveSyntax) -> Vec<Option<String>> {
    let mut depth: i64 = 0;
    let mut stack: Vec<(String, i64)> = Vec::new();
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let function = language.function().captures(line);
        let opened_at = depth;
        let without_literals = language.literals().replace_all(line, "\"\"");
        let code = without_literals.split("//").next().unwrap_or_default();
        for ch in code.chars() {
            if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                while stack.last().is_some_and(|(_, opened)| depth <= *opened) {
                    stack.pop();
                }
            }
        }
        if let Some(function) = function
            && depth > opened_at
        {
            let name = function.get(2).map_or("", |found| found.as_str());
            let params = function.get(3).map_or("", |found| found.as_str());
            stack.push((selector(name, params), opened_at));
        }
        out.push(stack.last().map(|(name, _)| name.clone()));
    }
    out
}

fn longest_match(
    a: &[String],
    b: &[String],
    b2j: &IndexMap<&str, Vec<usize>>,
    (alo, ahi, blo, bhi): (usize, usize, usize, usize),
) -> (usize, usize, usize) {
    let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0);
    let mut j2len: IndexMap<usize, usize> = IndexMap::new();
    for (i, line) in a.iter().enumerate().take(ahi).skip(alo) {
        let mut next: IndexMap<usize, usize> = IndexMap::new();
        for &j in b2j.get(line.as_str()).map_or(&[][..], Vec::as_slice) {
            if j < blo {
                continue;
            }
            if j >= bhi {
                break;
            }
            let k = j
                .checked_sub(1)
                .and_then(|before| j2len.get(&before))
                .copied()
                .unwrap_or(0)
                + 1;
            next.insert(j, k);
            if k > bestsize {
                besti = i + 1 - k;
                bestj = j + 1 - k;
                bestsize = k;
            }
        }
        j2len = next;
    }
    while besti > alo && bestj > blo && a[besti - 1] == b[bestj - 1] {
        besti -= 1;
        bestj -= 1;
        bestsize += 1;
    }
    while besti + bestsize < ahi
        && bestj + bestsize < bhi
        && a[besti + bestsize] == b[bestj + bestsize]
    {
        bestsize += 1;
    }
    (besti, bestj, bestsize)
}

pub fn matching_blocks(a: &[String], b: &[String]) -> Vec<(usize, usize, usize)> {
    let mut b2j: IndexMap<&str, Vec<usize>> = IndexMap::new();
    for (j, line) in b.iter().enumerate() {
        b2j.entry(line.as_str()).or_default().push(j);
    }
    let mut queue = vec![(0, a.len(), 0, b.len())];
    let mut blocks = Vec::new();
    while let Some(span) = queue.pop() {
        let (alo, ahi, blo, bhi) = span;
        let (i, j, k) = longest_match(a, b, &b2j, span);
        if k > 0 {
            blocks.push((i, j, k));
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    blocks.sort_unstable();
    let mut joined = Vec::new();
    let (mut i1, mut j1, mut k1) = (0, 0, 0);
    for (i2, j2, k2) in blocks {
        if i1 + k1 == i2 && j1 + k1 == j2 {
            k1 += k2;
        } else {
            if k1 > 0 {
                joined.push((i1, j1, k1));
            }
            (i1, j1, k1) = (i2, j2, k2);
        }
    }
    if k1 > 0 {
        joined.push((i1, j1, k1));
    }
    joined.push((a.len(), b.len(), 0));
    joined
}

struct MoveRun {
    first: usize,
    last: usize,
    from: String,
    to: String,
}

pub fn moved_in(
    path: &str,
    base: &[String],
    head: &[String],
    language: MoveSyntax,
) -> Vec<MovedLines> {
    let base_scope = scopes(base, language);
    let head_scope = scopes(head, language);
    let still_at_head: IndexSet<&str> = head_scope.iter().flatten().map(String::as_str).collect();
    let mut head_lines_of: IndexMap<Option<&str>, IndexSet<&str>> = IndexMap::new();
    for (text, scope) in head.iter().zip(&head_scope) {
        head_lines_of
            .entry(scope.as_deref())
            .or_default()
            .insert(text.trim());
    }
    let mut runs: Vec<MoveRun> = Vec::new();
    for (a, b, size) in matching_blocks(base, head) {
        for k in 0..size {
            let line = head[b + k].trim();
            if line.is_empty() || line == "}" || line == "{" {
                continue;
            }
            let (Some(was), Some(now)) = (&base_scope[a + k], &head_scope[b + k]) else {
                continue;
            };
            let gone_from_old = !head_lines_of
                .get(&Some(was.as_str()))
                .is_some_and(|lines| lines.contains(line));
            if was == now || !still_at_head.contains(was.as_str()) || !gone_from_old {
                continue;
            }
            let n = b + k + 1;
            match runs.last_mut() {
                Some(run) if run.to == *now && run.from == *was && n - run.last <= 2 => {
                    run.last = n;
                }
                _ => runs.push(MoveRun {
                    first: n,
                    last: n,
                    from: was.clone(),
                    to: now.clone(),
                }),
            }
        }
    }
    runs.into_iter()
        .map(|run| MovedLines {
            reference: if run.first == run.last {
                format!("{path}:{}", run.first)
            } else {
                format!("{path}:{}-{}", run.first, run.last)
            },
            from: run.from,
            to: run.to,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{FileChange, FileKind, MoveSyntax, matching_blocks, parse_unified_zero, scopes};

    const TWO_FUNCTIONS: &str = "struct A {\n    func open() {\n        let x = 1\n        let y = 2\n        print(x + y)\n    }\n\n    func route(_ target: String) {\n        print(target)\n    }\n}\n";

    #[test]
    fn a_renamed_file_keeps_its_old_path_and_its_changed_lines() {
        let diff = "diff --git a/Old.swift b/New.swift\n\
                    similarity index 90%\n\
                    rename from Old.swift\n\
                    rename to New.swift\n\
                    --- a/Old.swift\n\
                    +++ b/New.swift\n\
                    @@ -3 +3 @@\n\
                    -let a = 1\n\
                    +let a = 2\n";
        assert_eq!(
            parse_unified_zero(diff),
            [FileChange {
                path: "New.swift".to_string(),
                renamed_from: Some("Old.swift".to_string()),
                added: vec![3],
                replacing: vec![3],
                removed: vec![3],
                ..FileChange::default()
            }]
        );
    }

    #[test]
    fn a_rename_without_text_changes_is_listed_before_the_next_file() {
        let diff = "diff --git a/Old.swift b/New.swift\n\
                    similarity index 100%\n\
                    rename from Old.swift\n\
                    rename to New.swift\n\
                    diff --git a/Gone.swift b/Gone.swift\n\
                    deleted file mode 100644\n\
                    --- a/Gone.swift\n\
                    +++ /dev/null\n\
                    @@ -1,2 +0,0 @@\n\
                    -one\n\
                    -two\n";
        let files = parse_unified_zero(diff);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].renamed_from.as_deref(), Some("Old.swift"));
        assert!(files[0].added.is_empty());
        assert_eq!(files[1].kind, FileKind::Deleted);
        assert_eq!(files[1].renamed_from, None);
        assert_eq!(files[1].removed, [1, 2]);
    }

    #[test]
    fn a_changed_line_that_looks_like_a_header_stays_a_line() {
        let diff = "diff --git a/query.sql b/query.sql\n\
                    --- a/query.sql\n\
                    +++ b/query.sql\n\
                    @@ -1 +1 @@\n\
                    --- old note\n\
                    +++ new note\n\
                    @@ -9,0 +10 @@\n\
                    +select 1\n";
        let files = parse_unified_zero(diff);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "query.sql");
        assert_eq!(files[0].added, [1, 10]);
        assert_eq!(files[0].removed, [1]);
    }

    #[test]
    fn a_path_with_a_space_loses_the_tab_git_adds() {
        let diff = "diff --git a/My File.swift b/My File.swift\n\
                    --- a/My File.swift\t\n\
                    +++ b/My File.swift\t\n\
                    @@ -1 +1 @@\n\
                    -a\n\
                    +b\n";
        assert_eq!(parse_unified_zero(diff)[0].path, "My File.swift");
    }

    #[test]
    fn matching_blocks_agree_with_difflib() {
        let lines =
            |items: &[&str]| -> Vec<String> { items.iter().map(|s| s.to_string()).collect() };
        assert_eq!(
            matching_blocks(&lines(&["a", "b", "c", "d"]), &lines(&["a", "x", "c", "d"])),
            [(0, 0, 1), (2, 2, 2), (4, 4, 0)]
        );
        assert_eq!(
            matching_blocks(&lines(&["q", "a", "b"]), &lines(&["a", "b", "q"])),
            [(1, 0, 2), (3, 3, 0)]
        );
    }

    #[test]
    fn scopes_follow_functions_in_both_languages() {
        let lines = |text: &str| -> Vec<String> { text.lines().map(str::to_string).collect() };
        assert_eq!(
            scopes(&lines(TWO_FUNCTIONS), MoveSyntax::Swift)[2..5],
            [
                Some("open()".to_string()),
                Some("open()".into()),
                Some("open()".into())
            ]
        );
        let kotlin = lines(
            "class K {\n    private fun String.load(id: Int, name: String) {\n        val c = '{'\n        go(\"}\")\n    }\n}\n",
        );
        assert_eq!(
            scopes(&kotlin, MoveSyntax::Kotlin),
            [
                None,
                Some("load(id:name:)".to_string()),
                Some("load(id:name:)".into()),
                Some("load(id:name:)".into()),
                None,
                None
            ]
        );
    }
}
