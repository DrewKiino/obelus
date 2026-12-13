use std::collections::HashSet;

use crate::domain::diff::{DiffFile, Hunk, LineKind};
use crate::domain::ids::LineId;
use crate::domain::status::ChangeKind;

const NO_NEWLINE_MARKER: &[u8] = b"\\ No newline at end of file\n";
const OLD_SIDE_PREFIX: &[u8] = b"--- ";
const NEW_SIDE_PREFIX: &[u8] = b"+++ ";
const DIFF_LINE_PREFIX: &[u8] = b"diff --git ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchMode {
    Index,
    Worktree,
}

pub enum Selection<'a> {
    WholeHunk,
    Lines(&'a HashSet<LineId>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PatchLineKind {
    Context,
    Deleted,
    Added,
}

impl PatchLineKind {
    fn prefix(self) -> u8 {
        match self {
            PatchLineKind::Context => b' ',
            PatchLineKind::Deleted => b'-',
            PatchLineKind::Added => b'+',
        }
    }

    fn on_old_side(self) -> bool {
        self != PatchLineKind::Added
    }

    fn on_new_side(self) -> bool {
        self != PatchLineKind::Deleted
    }
}

struct PatchLine<'a> {
    kind: PatchLineKind,
    bytes: &'a [u8],
    ends_line: bool,
}

impl PatchMode {
    fn on_target_side(self, kind: PatchLineKind) -> bool {
        match self {
            PatchMode::Index => kind.on_new_side(),
            PatchMode::Worktree => kind.on_old_side(),
        }
    }

    fn target_only(self) -> PatchLineKind {
        match self {
            PatchMode::Index => PatchLineKind::Added,
            PatchMode::Worktree => PatchLineKind::Deleted,
        }
    }

    fn kept_only(self) -> PatchLineKind {
        match self {
            PatchMode::Index => PatchLineKind::Deleted,
            PatchMode::Worktree => PatchLineKind::Added,
        }
    }

    fn unselected(self, kind: LineKind) -> Option<PatchLineKind> {
        match (self, kind) {
            (PatchMode::Index, LineKind::Deleted) | (PatchMode::Worktree, LineKind::Added) => Some(PatchLineKind::Context),
            _ => None,
        }
    }
}

fn picked_lines<'a>(file: &'a DiffFile, hunk: &Hunk, selection: &Selection, mode: PatchMode) -> Vec<PatchLine<'a>> {
    let lines = &file.lines[hunk.lines.clone()];
    let mut picked = Vec::new();
    for (place, line) in lines.iter().enumerate() {
        let ends_line = lines.get(place + 1).is_none_or(|next| next.kind != LineKind::NoNewline);
        let chosen = match line.kind {
            LineKind::NoNewline => None,
            LineKind::Context => Some(PatchLineKind::Context),
            LineKind::Deleted | LineKind::Added => {
                let selected = match selection {
                    Selection::WholeHunk => true,
                    Selection::Lines(ids) => ids.contains(&line.id),
                };
                match (selected, line.kind) {
                    (true, LineKind::Deleted) => Some(PatchLineKind::Deleted),
                    (true, _) => Some(PatchLineKind::Added),
                    (false, kind) => mode.unselected(kind),
                }
            }
        };
        if let Some(kind) = chosen {
            picked.push(PatchLine { kind, bytes: &line.bytes, ends_line });
        }
    }
    picked
}

fn with_target_line_ends(picked: Vec<PatchLine<'_>>, mode: PatchMode) -> Vec<PatchLine<'_>> {
    let last_on_target = picked.iter().rposition(|line| mode.on_target_side(line.kind));
    let mut fixed = Vec::with_capacity(picked.len() + 1);
    for (place, line) in picked.into_iter().enumerate() {
        let needs_line_end = !line.ends_line && mode.on_target_side(line.kind) && Some(place) != last_on_target;
        match (needs_line_end, line.kind) {
            (false, _) => fixed.push(line),
            (true, PatchLineKind::Context) => {
                fixed.push(PatchLine { kind: mode.kept_only(), bytes: line.bytes, ends_line: false });
                fixed.push(PatchLine { kind: mode.target_only(), bytes: line.bytes, ends_line: true });
            }
            (true, kind) => fixed.push(PatchLine { kind, bytes: line.bytes, ends_line: true }),
        }
    }
    fixed
}

fn header_lines(header: &[u8]) -> impl Iterator<Item = &[u8]> {
    header.split_inclusive(|byte| *byte == b'\n')
}

fn other_side_name(name_line: &[u8], from: &[u8], to: &[u8], prefix: &[u8]) -> Option<Vec<u8>> {
    let name = name_line.strip_prefix(from)?;
    let (quote, unquoted) = match name.strip_prefix(b"\"") {
        Some(inner) => (&b"\""[..], inner),
        None => (&b""[..], name),
    };
    let path = unquoted.get(2..)?;
    Some([to, quote, prefix, path].concat())
}

fn modification_header(header: &[u8]) -> Option<Vec<u8>> {
    let diff_line = header_lines(header).find(|line| line.starts_with(DIFF_LINE_PREFIX))?;
    let old_line = header_lines(header).find(|line| line.starts_with(OLD_SIDE_PREFIX))?;
    let new_line = header_lines(header).find(|line| line.starts_with(NEW_SIDE_PREFIX))?;
    let (old_line, new_line) = if old_line.starts_with(b"--- /dev/null") {
        (other_side_name(new_line, NEW_SIDE_PREFIX, OLD_SIDE_PREFIX, b"a/")?, new_line.to_vec())
    } else if new_line.starts_with(b"+++ /dev/null") {
        (old_line.to_vec(), other_side_name(old_line, OLD_SIDE_PREFIX, NEW_SIDE_PREFIX, b"b/")?)
    } else {
        (old_line.to_vec(), new_line.to_vec())
    };
    Some([diff_line, &old_line, &new_line].concat())
}

fn patch_header(file: &DiffFile, selection: &Selection, mode: PatchMode) -> Option<Vec<u8>> {
    let creates_on_target = matches!((file.change, mode), (ChangeKind::Added, PatchMode::Index) | (ChangeKind::Deleted, PatchMode::Worktree));
    let removes_on_target = matches!(file.change, ChangeKind::Added | ChangeKind::Deleted) && !creates_on_target;
    match selection {
        Selection::Lines(_) if removes_on_target => modification_header(&file.header),
        _ => Some(file.header.clone()),
    }
}

fn range(start: u32, count: u32) -> String {
    let start = if count > 0 { start.max(1) } else { start };
    format!("{start},{count}")
}

pub fn build_patch(file: &DiffFile, hunk: &Hunk, selection: Selection, mode: PatchMode) -> Option<Vec<u8>> {
    let picked = picked_lines(file, hunk, &selection, mode);
    if !picked.iter().any(|line| line.kind != PatchLineKind::Context) {
        return None;
    }
    let lines = with_target_line_ends(picked, mode);
    let old_count = lines.iter().filter(|line| line.kind.on_old_side()).count() as u32;
    let new_count = lines.iter().filter(|line| line.kind.on_new_side()).count() as u32;
    let mut patch = patch_header(file, &selection, mode)?;
    patch.extend_from_slice(format!("@@ -{} +{} @@\n", range(hunk.old_start, old_count), range(hunk.new_start, new_count)).as_bytes());
    for line in lines {
        patch.push(line.kind.prefix());
        patch.extend_from_slice(line.bytes);
        patch.push(b'\n');
        if !line.ends_line {
            patch.extend_from_slice(NO_NEWLINE_MARKER);
        }
    }
    Some(patch)
}
