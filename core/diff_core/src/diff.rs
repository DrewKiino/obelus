use crate::Error;
use indexmap::{IndexMap, IndexSet};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    pub base: String,
    pub head: String,
    pub numstat: Vec<FileCount>,
    pub lines: IndexMap<String, ChangedLines>,
    pub moved: Vec<MovedLines>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileCount {
    pub path: String,
    pub added: u64,
    pub removed: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChangedLines {
    pub added: Vec<u64>,
    pub removed: Vec<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MovedLines {
    #[serde(rename = "ref")]
    pub reference: String,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    pub signal: Signal,
    pub annotated: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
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
static HUNK_HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@(.*)").unwrap());

impl Language {
    pub fn of(path: &str) -> Option<Language> {
        if path.ends_with(".swift") {
            Some(Language::Swift)
        } else if path.ends_with(".kt") || path.ends_with(".kts") {
            Some(Language::Kotlin)
        } else {
            None
        }
    }

    fn function(self) -> &'static Regex {
        match self {
            Language::Swift => &SWIFT_FUNCTION,
            Language::Kotlin => &KOTLIN_FUNCTION,
        }
    }

    fn literals(self) -> &'static Regex {
        match self {
            Language::Swift => &STRING_LITERAL,
            Language::Kotlin => &KOTLIN_LITERAL,
        }
    }
}

fn head_side_of_rename(raw: &str) -> String {
    let Some(arrow) = raw.find(" => ") else {
        return raw.to_string();
    };
    match (raw[..arrow].rfind('{'), raw[arrow..].find('}')) {
        (Some(open), Some(close)) => {
            let close = arrow + close;
            let joined = format!(
                "{}{}{}",
                &raw[..open],
                &raw[arrow + 4..close],
                &raw[close + 1..]
            );
            joined.replace("//", "/")
        }
        _ => raw[arrow + 4..].to_string(),
    }
}

pub fn parse_numstat(text: &str) -> Vec<FileCount> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, '\t');
            let added = fields.next()?;
            let removed = fields.next()?;
            let path = fields.next()?;
            Some(FileCount {
                path: head_side_of_rename(path),
                added: added.parse().unwrap_or(0),
                removed: removed.parse().unwrap_or(0),
            })
        })
        .collect()
}

pub fn annotate(diff: &str) -> (IndexMap<String, ChangedLines>, String) {
    let mut files: IndexMap<String, ChangedLines> = IndexMap::new();
    let mut annotated: Vec<String> = Vec::new();
    let mut current: Option<String> = None;
    let mut removed_path = String::new();
    let (mut old_no, mut new_no) = (0u64, 0u64);
    let (mut old_left, mut new_left) = (0u64, 0u64);
    for line in diff.lines() {
        let in_hunk = old_left > 0 || new_left > 0;
        if !in_hunk {
            if line.starts_with("diff --git") {
                current = None;
                continue;
            }
            if let Some(path) = line.strip_prefix("--- ") {
                removed_path = path.strip_prefix("a/").unwrap_or(path).to_string();
                continue;
            }
            if let Some(path) = line.strip_prefix("+++ ") {
                current = path.strip_prefix("b/").map(str::to_string);
                match &current {
                    Some(path) => {
                        files.entry(path.clone()).or_default();
                        annotated.push(format!("=== {path}"));
                    }
                    None => annotated.push(format!("=== {removed_path} (deleted at head)")),
                }
                continue;
            }
            if let Some(header) = HUNK_HEADER.captures(line) {
                let number = |at: usize, default: u64| {
                    header
                        .get(at)
                        .and_then(|found| found.as_str().parse().ok())
                        .unwrap_or(default)
                };
                old_no = number(1, 0);
                old_left = number(2, 1);
                new_no = number(3, 0);
                new_left = number(4, 1);
                let context = header.get(5).map_or("", |found| found.as_str());
                annotated.push(format!("@@ {}", context.trim()));
                continue;
            }
            continue;
        }
        let body = line.get(1..).unwrap_or_default();
        if line.starts_with('\\') {
            continue;
        }
        if line.starts_with('+') {
            new_left = new_left.saturating_sub(1);
            if let Some(path) = &current {
                files.entry(path.clone()).or_default().added.push(new_no);
                annotated.push(format!("{new_no:>5} + {body}"));
            }
            new_no += 1;
        } else if line.starts_with('-') {
            old_left = old_left.saturating_sub(1);
            if let Some(path) = &current {
                files.entry(path.clone()).or_default().removed.push(old_no);
                annotated.push(format!("  base{old_no:>4} - {body}"));
            }
            old_no += 1;
        } else {
            old_left = old_left.saturating_sub(1);
            new_left = new_left.saturating_sub(1);
            if current.is_some() {
                annotated.push(format!("{new_no:>5}   {body}"));
            }
            old_no += 1;
            new_no += 1;
        }
    }
    (files, annotated.join("\n"))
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

pub fn scopes(lines: &[String], language: Language) -> Vec<Option<String>> {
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
    language: Language,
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

fn git(repo: &Path, args: &[String]) -> Result<Option<String>, Error> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|error| Error::Git(format!("git could not start: {error}")))?;
    if !output.status.success() {
        return Ok(None);
    }
    Ok(Some(
        String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
    ))
}

fn git_text(repo: &Path, args: &[String]) -> Result<String, Error> {
    git(repo, args)?.ok_or_else(|| {
        Error::Git(format!(
            "git {} failed in {}",
            args.join(" "),
            repo.display()
        ))
    })
}

fn lines_at(repo: &Path, sha: &str, path: &str) -> Result<Option<Vec<String>>, Error> {
    let args = vec![
        "cat-file".to_string(),
        "blob".to_string(),
        format!("{sha}:{path}"),
    ];
    Ok(git(repo, &args)?.map(|text| text.lines().map(str::to_string).collect()))
}

fn diff_args(base: &str, head: &str, shape: &[&str], exclude: &[String]) -> Vec<String> {
    let mut args = vec!["diff".to_string()];
    args.extend(shape.iter().map(|flag| (*flag).to_string()));
    args.push(base.to_string());
    args.push(head.to_string());
    args.push("--".to_string());
    args.push(".".to_string());
    args.extend(exclude.iter().map(|pattern| format!(":(exclude){pattern}")));
    args
}

pub fn read(repo: &Path, base: &str, head: &str, exclude: &[String]) -> Result<Read, Error> {
    let numstat = parse_numstat(&git_text(
        repo,
        &diff_args(base, head, &["--numstat"], exclude),
    )?);
    let (lines, annotated) = annotate(&git_text(repo, &diff_args(base, head, &["-U3"], exclude))?);
    let mut moved = Vec::new();
    for path in lines.keys() {
        let Some(language) = Language::of(path) else {
            continue;
        };
        let Some(before) = lines_at(repo, base, path)? else {
            continue;
        };
        let Some(after) = lines_at(repo, head, path)? else {
            continue;
        };
        moved.extend(moved_in(path, &before, &after, language));
    }
    Ok(Read {
        signal: Signal {
            base: base.to_string(),
            head: head.to_string(),
            numstat,
            lines,
            moved,
        },
        annotated: format!("{annotated}\n"),
    })
}
