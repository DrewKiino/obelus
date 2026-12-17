use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

use crate::matching_blocks;

pub const REVIEW_CONTEXT_LINES: u32 = 7;
const LONGEST_MARKED_LINE: usize = 1000;
const LEAST_SHARED_FOR_MARKS: f64 = 0.5;

static HUNK_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@").expect("hunk header pattern")
});

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RowKind {
    Context,
    Added,
    Removed,
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token(pub u32, pub u32, pub String);

pub type LineTokens = Vec<Vec<Token>>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub kind: RowKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<RowKind>,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
    pub marks: Vec<(usize, usize)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tokens: Vec<Token>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hunk {
    pub header: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileDiff {
    pub binary: bool,
    pub size: usize,
    pub hunks: Vec<Hunk>,
}

fn unmarked(length: usize, kept: impl Iterator<Item = (usize, usize)>) -> Vec<(usize, usize)> {
    let mut marks = Vec::new();
    let mut at = 0;
    for (start, count) in kept {
        if start > at {
            marks.push((at, start));
        }
        at = start + count;
    }
    if at < length {
        marks.push((at, length));
    }
    marks
}

fn mark_pair(removed: &mut Row, added: &mut Row) {
    let before: Vec<String> = removed.text.chars().map(String::from).collect();
    let after: Vec<String> = added.text.chars().map(String::from).collect();
    if before.len() > LONGEST_MARKED_LINE || after.len() > LONGEST_MARKED_LINE {
        return;
    }
    let blocks = matching_blocks(&before, &after);
    let shared: usize = blocks.iter().map(|&(_, _, count)| count).sum();
    let similarity = 2.0 * shared as f64 / (before.len() + after.len()).max(1) as f64;
    if similarity < LEAST_SHARED_FOR_MARKS {
        return;
    }
    removed.marks = unmarked(
        before.len(),
        blocks.iter().map(|&(start, _, count)| (start, count)),
    );
    added.marks = unmarked(
        after.len(),
        blocks.iter().map(|&(_, start, count)| (start, count)),
    );
}

pub(crate) fn mark_replacements(rows: &mut [Row]) {
    let mut index = 0;
    while index < rows.len() {
        let removed_start = index;
        while index < rows.len() && rows[index].kind == RowKind::Removed {
            index += 1;
        }
        let added_start = index;
        while index < rows.len() && rows[index].kind == RowKind::Added {
            index += 1;
        }
        let pairs = (added_start - removed_start).min(index - added_start);
        for offset in 0..pairs {
            let (left, right) = rows.split_at_mut(added_start);
            mark_pair(&mut left[removed_start + offset], &mut right[offset]);
        }
        if index == removed_start {
            index += 1;
        }
    }
}

pub fn file_diff(patch: &str) -> FileDiff {
    let mut diff = FileDiff {
        size: patch.chars().count(),
        ..FileDiff::default()
    };
    let (mut old, mut new) = (0u32, 0u32);
    for line in patch.lines() {
        if let Some(found) = HUNK_HEADER.captures(line) {
            old = found[1].parse().unwrap_or(0);
            new = found[2].parse().unwrap_or(0);
            diff.hunks.push(Hunk {
                header: line.to_string(),
                rows: Vec::new(),
            });
            continue;
        }
        let Some(hunk) = diff.hunks.last_mut() else {
            if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
                diff.binary = true;
            }
            continue;
        };
        let (kind, text) = match line.chars().next() {
            Some(' ') => (RowKind::Context, &line[1..]),
            Some('-') => (RowKind::Removed, &line[1..]),
            Some('+') => (RowKind::Added, &line[1..]),
            Some('\\') => (RowKind::Note, line.trim_start_matches('\\').trim()),
            _ => continue,
        };
        let (row_old, row_new) = match kind {
            RowKind::Context => (Some(old), Some(new)),
            RowKind::Removed => (Some(old), None),
            RowKind::Added => (None, Some(new)),
            RowKind::Note => (None, None),
        };
        match kind {
            RowKind::Context => {
                old += 1;
                new += 1;
            }
            RowKind::Removed => old += 1,
            RowKind::Added => new += 1,
            RowKind::Note => {}
        }
        hunk.rows.push(Row {
            kind,
            inner: None,
            old: row_old,
            new: row_new,
            text: text.to_string(),
            marks: Vec::new(),
            tokens: Vec::new(),
        });
    }
    for hunk in &mut diff.hunks {
        mark_replacements(&mut hunk.rows);
    }
    diff
}

pub fn paint(diff: &mut FileDiff, before: &LineTokens, after: &LineTokens) {
    let line_of = |tokens: &LineTokens, line: Option<u32>| {
        line.and_then(|line| tokens.get(line as usize - 1))
            .cloned()
            .unwrap_or_default()
    };
    for row in diff.hunks.iter_mut().flat_map(|hunk| hunk.rows.iter_mut()) {
        row.tokens = match row.kind {
            RowKind::Removed => line_of(before, row.old),
            RowKind::Added | RowKind::Context => line_of(after, row.new),
            RowKind::Note => Vec::new(),
        };
    }
}
