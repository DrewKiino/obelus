use indexmap::IndexMap;
use regex::Regex;
use std::sync::LazyLock;

use crate::review::{FileDiff, Hunk, Row, RowKind, mark_replacements};
use crate::{FileChange, FileKind, matching_blocks, path_after};

pub const PATCH_CONTEXT_LINES: u32 = 3;

static HUNK_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$").expect("hunk header pattern")
});

struct PatchLine {
    inner: RowKind,
    text: String,
    line: Option<u32>,
}

impl PatchLine {
    fn key(&self) -> String {
        let sign = match self.inner {
            RowKind::Context => ' ',
            RowKind::Added => '+',
            RowKind::Removed => '-',
            RowKind::Note => '@',
        };
        format!("{sign}{}", self.text)
    }
}

fn patch_lines(patch: &str) -> Vec<PatchLine> {
    let mut lines = Vec::new();
    let mut next_line: Option<u32> = None;
    for line in patch.lines() {
        if let Some(found) = HUNK_HEADER.captures(line) {
            next_line = found[1].parse().ok();
            lines.push(PatchLine {
                inner: RowKind::Note,
                text: format!("@@{}", &found[2]),
                line: None,
            });
            continue;
        }
        let Some(at) = next_line.as_mut() else {
            continue;
        };
        let (inner, text) = match line.chars().next() {
            Some(' ') => (RowKind::Context, &line[1..]),
            Some('+') => (RowKind::Added, &line[1..]),
            Some('-') => (RowKind::Removed, &line[1..]),
            _ => continue,
        };
        let number = (inner != RowKind::Removed).then_some(*at);
        if number.is_some() {
            *at += 1;
        }
        lines.push(PatchLine {
            inner,
            text: text.to_string(),
            line: number,
        });
    }
    lines
}

fn patched_path(lines: &[&str]) -> Option<String> {
    let mut old_path = None;
    for line in lines {
        if line.starts_with("--- ") {
            old_path = path_after(line, "--- ");
        } else if line.starts_with("+++ ") {
            return path_after(line, "+++ ").or(old_path);
        }
    }
    None
}

pub fn split_patch(text: &str) -> IndexMap<String, String> {
    let mut files = IndexMap::new();
    let mut current: Vec<&str> = Vec::new();
    let mut keep = |current: &mut Vec<&str>| {
        if let Some(path) = patched_path(current) {
            files.insert(path, current.join("\n") + "\n");
        }
        current.clear();
    };
    for line in text.lines() {
        if line.starts_with("diff --git") {
            keep(&mut current);
        }
        current.push(line);
    }
    keep(&mut current);
    files
}

fn row(kind: RowKind, older: Option<&PatchLine>, newer: Option<&PatchLine>) -> Option<Row> {
    let line = newer.or(older)?;
    let (kind, inner) = match line.inner {
        RowKind::Note => (RowKind::Note, None),
        inner => (kind, Some(inner)),
    };
    Some(Row {
        kind,
        inner,
        old: older.and_then(|line| line.line),
        new: newer.and_then(|line| line.line),
        text: line.text.clone(),
        marks: Vec::new(),
        tokens: Vec::new(),
    })
}

pub fn interdiff(old_patch: &str, new_patch: &str) -> Vec<Row> {
    let old = patch_lines(old_patch);
    let new = patch_lines(new_patch);
    let old_keys: Vec<String> = old.iter().map(PatchLine::key).collect();
    let new_keys: Vec<String> = new.iter().map(PatchLine::key).collect();
    let mut rows = Vec::new();
    let (mut old_at, mut new_at) = (0, 0);
    for (old_match, new_match, count) in matching_blocks(&old_keys, &new_keys) {
        rows.extend(
            old[old_at..old_match]
                .iter()
                .filter_map(|line| row(RowKind::Removed, Some(line), None)),
        );
        rows.extend(
            new[new_at..new_match]
                .iter()
                .filter_map(|line| row(RowKind::Added, None, Some(line))),
        );
        rows.extend((0..count).filter_map(|offset| {
            row(
                RowKind::Context,
                Some(&old[old_match + offset]),
                Some(&new[new_match + offset]),
            )
        }));
        old_at = old_match + count;
        new_at = new_match + count;
    }
    rows
}

fn is_change(row: &Row) -> bool {
    matches!(row.kind, RowKind::Added | RowKind::Removed)
}

fn removes_a_line(row: &Row) -> bool {
    row.kind == RowKind::Removed || row.new.is_none()
}

pub fn changed(rows: &[Row]) -> bool {
    rows.iter().any(is_change)
}

pub fn change_of(path: &str, kind: FileKind, rows: &[Row]) -> FileChange {
    let mut change = FileChange {
        path: path.to_string(),
        kind,
        ..FileChange::default()
    };
    let mut last_new_line = 0u32;
    let mut index = 0;
    while index < rows.len() {
        if !is_change(&rows[index]) {
            if let Some(line) = rows[index].new {
                last_new_line = line;
            }
            index += 1;
            continue;
        }
        let start = index;
        while index < rows.len() && is_change(&rows[index]) {
            index += 1;
        }
        let block = &rows[start..index];
        let added: Vec<u32> = block
            .iter()
            .filter(|row| row.kind == RowKind::Added)
            .filter_map(|row| row.new)
            .collect();
        let removals: Vec<u32> = block
            .iter()
            .filter(|row| removes_a_line(row))
            .map(|row| row.old.unwrap_or(last_new_line))
            .collect();
        if !removals.is_empty() {
            change.removed.extend(removals);
            change.replacing.extend(&added);
            if added.is_empty() {
                change.removed_after.push(last_new_line.max(1));
            }
        }
        if let Some(&line) = added.last() {
            last_new_line = line;
        }
        change.added.extend(added);
    }
    for lines in [&mut change.added, &mut change.replacing] {
        lines.sort_unstable();
        lines.dedup();
    }
    change
}

pub fn shown(rows: Vec<Row>, context: u32) -> FileDiff {
    let context = context as usize;
    let mut kept = vec![false; rows.len()];
    for (index, _) in rows.iter().enumerate().filter(|(_, row)| is_change(row)) {
        let last = (index + context).min(rows.len() - 1);
        kept[index.saturating_sub(context)..=last].fill(true);
    }
    let size = rows.iter().map(|row| row.text.chars().count() + 1).sum();
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut previous_kept = false;
    for (row, keep) in rows.into_iter().zip(kept) {
        if !keep {
            previous_kept = false;
            continue;
        }
        if !previous_kept {
            hunks.push(Hunk {
                header: String::new(),
                rows: Vec::new(),
            });
        }
        previous_kept = true;
        if let Some(hunk) = hunks.last_mut() {
            hunk.rows.push(row);
        }
    }
    for hunk in &mut hunks {
        let first_old = hunk.rows.iter().find_map(|row| row.old).unwrap_or(0);
        let first_new = hunk.rows.iter().find_map(|row| row.new).unwrap_or(0);
        hunk.header = format!("@@ -{first_old} +{first_new} @@");
        mark_replacements(&mut hunk.rows);
    }
    FileDiff {
        binary: false,
        size,
        hunks,
    }
}
