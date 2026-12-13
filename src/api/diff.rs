use crate::api::dto::diff_dto::{FileOutlineDto, HunkOutlineDto, OutlineArgs, OutlineDto, RowDto, RowKind, RowsArgs};
use crate::common::error::AppError;
use crate::domain::diff::{DiffFile, DiffView, Hunk, LineKind};
use crate::domain::ids::ViewId;
use crate::service::diff_service;
use crate::state::AppState;

const NO_NEWLINE_TEXT: &str = "\\ No newline at end of file";

fn file_rows(file: &DiffFile) -> u32 {
    1 + file.hunks.iter().map(|hunk| 1 + hunk.lines.len() as u32).sum::<u32>()
}

fn shown_path(file: &DiffFile) -> String {
    file.new_path.as_ref().or(file.old_path.as_ref()).map(|path| path.shown()).unwrap_or_default()
}

fn hunk_header(hunk: &Hunk) -> String {
    let context = String::from_utf8_lossy(&hunk.context);
    let ranges = format!("@@ -{},{} +{},{} @@", hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count);
    if context.is_empty() { ranges } else { format!("{ranges} {context}") }
}

fn line_count(file: &DiffFile, kind: LineKind) -> u32 {
    file.lines.iter().filter(|line| line.kind == kind).count() as u32
}

fn outline(view: &DiffView) -> OutlineDto {
    let mut row = 0;
    let files = view
        .files
        .iter()
        .map(|file| {
            let file_row = row;
            row += 1;
            let hunks = file
                .hunks
                .iter()
                .map(|hunk| {
                    let rows = 1 + hunk.lines.len() as u32;
                    let outlined = HunkOutlineDto {
                        key: hunk.key,
                        row,
                        rows,
                        old_start: hunk.old_start,
                        old_count: hunk.old_count,
                        new_start: hunk.new_start,
                        new_count: hunk.new_count,
                        context: String::from_utf8_lossy(&hunk.context).into_owned(),
                    };
                    row += rows;
                    outlined
                })
                .collect();
            FileOutlineDto {
                key: file.key,
                row: file_row,
                path: shown_path(file),
                old_path: file.old_path.as_ref().filter(|old| Some(*old) != file.new_path.as_ref()).map(|old| old.shown()),
                change: file.change,
                binary: file.binary,
                old_mode: file.old_mode.map(|mode| format!("{mode:06o}")),
                new_mode: file.new_mode.map(|mode| format!("{mode:06o}")),
                additions: line_count(file, LineKind::Added),
                deletions: line_count(file, LineKind::Deleted),
                hunks,
            }
        })
        .collect();
    OutlineDto { view: view.id, total_rows: row, files }
}

fn header_row(row: u32, file: &DiffFile) -> RowDto {
    RowDto { row, kind: RowKind::FileHeader, file: file.key, hunk: None, line: None, line_kind: None, old_no: None, new_no: None, text: shown_path(file), word_ranges: Vec::new() }
}

fn rows_in(view: &DiffView, from: u32, count: u32) -> Vec<RowDto> {
    let until = from.saturating_add(count);
    let mut rows = Vec::new();
    let mut row = 0;
    for file in &view.files {
        let rows_of_file = file_rows(file);
        if row + rows_of_file <= from {
            row += rows_of_file;
            continue;
        }
        if row >= until {
            break;
        }
        if row >= from {
            rows.push(header_row(row, file));
        }
        row += 1;
        for hunk in &file.hunks {
            let rows_of_hunk = 1 + hunk.lines.len() as u32;
            if row + rows_of_hunk <= from {
                row += rows_of_hunk;
                continue;
            }
            if row >= until {
                break;
            }
            if row >= from {
                rows.push(RowDto { row, kind: RowKind::HunkHeader, file: file.key, hunk: Some(hunk.key), line: None, line_kind: None, old_no: None, new_no: None, text: hunk_header(hunk), word_ranges: Vec::new() });
            }
            row += 1;
            let skipped = from.saturating_sub(row) as usize;
            row += skipped as u32;
            for line in file.lines[hunk.lines.clone()].iter().skip(skipped) {
                if row >= until {
                    break;
                }
                let text = if line.kind == LineKind::NoNewline { NO_NEWLINE_TEXT.to_string() } else { String::from_utf8_lossy(&line.bytes).into_owned() };
                rows.push(RowDto { row, kind: RowKind::Line, file: file.key, hunk: Some(hunk.key), line: Some(line.id), line_kind: Some(line.kind), old_no: line.old_no, new_no: line.new_no, text, word_ranges: Vec::new() });
                row += 1;
            }
        }
    }
    rows
}

fn held_view<T>(state: &AppState, view: ViewId, read: impl FnOnce(&DiffView) -> T) -> Result<T, AppError> {
    let views = state.views();
    let held = views.held.get(&view).ok_or_else(|| AppError::Stale(format!("diff view {}", view.0)))?;
    Ok(read(held))
}

pub fn diff_outline(state: &AppState, args: OutlineArgs) -> Result<OutlineDto, AppError> {
    let view = diff_service::open_view(state, args.request)?;
    held_view(state, view, outline)
}

pub fn diff_rows(state: &AppState, args: RowsArgs) -> Result<Vec<RowDto>, AppError> {
    held_view(state, args.view, |view| rows_in(view, args.from, args.count))
}
