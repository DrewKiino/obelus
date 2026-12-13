use crate::api::dto::diff_dto::{ChangeRunDto, FileOutlineDto, HunkOutlineDto, OutlineArgs, OutlineDto, RowDto, RowKind, RowLayout, RowsArgs};
use crate::common::error::AppError;
use crate::domain::diff::{DiffFile, DiffView, Hunk, Line, LineKind};
use crate::domain::ids::ViewId;
use crate::service::diff_service;
use crate::state::AppState;

const NO_NEWLINE_TEXT: &str = "\\ No newline at end of file";
const WORD_DIFF_MAX_CELLS: usize = 40_000;

fn display_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
    }
}

fn line_text(line: &Line) -> String {
    if line.kind == LineKind::NoNewline { NO_NEWLINE_TEXT.to_string() } else { display_text(&line.bytes) }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Old,
    New,
    Both,
}

struct ChangeBlock {
    start: usize,
    old_lines: usize,
    new_lines: usize,
    split_offset: u32,
}

impl ChangeBlock {
    fn end(&self) -> usize {
        self.start + self.old_lines + self.new_lines
    }

    fn split_rows(&self) -> u32 {
        self.old_lines.max(self.new_lines) as u32
    }
}

struct HunkLayout {
    blocks: Vec<ChangeBlock>,
    split_rows: u32,
}

impl HunkLayout {
    fn block_holding(&self, index: usize) -> Option<&ChangeBlock> {
        let after = self.blocks.partition_point(|block| block.start <= index);
        after.checked_sub(1).map(|place| &self.blocks[place])
    }

    fn split_offset(&self, index: usize) -> u32 {
        match self.block_holding(index) {
            None => index as u32,
            Some(block) if index >= block.end() => block.split_offset + block.split_rows() + (index - block.end()) as u32,
            Some(block) if index < block.start + block.old_lines => block.split_offset + (index - block.start) as u32,
            Some(block) => block.split_offset + (index - block.start - block.old_lines) as u32,
        }
    }

    fn partner(&self, lines: &[Line], index: usize) -> Option<usize> {
        let block = self.block_holding(index).filter(|block| index < block.end())?;
        let new_start = block.start + block.old_lines;
        let partner = if index < new_start { new_start + (index - block.start) } else { block.start + (index - new_start) };
        let in_other_side = if index < new_start { partner < block.end() } else { partner < new_start };
        let kinds = (lines[index].kind, lines.get(partner).map(|line| line.kind));
        let pairs = matches!(kinds, (LineKind::Deleted, Some(LineKind::Added)) | (LineKind::Added, Some(LineKind::Deleted)));
        (in_other_side && pairs).then_some(partner)
    }
}

fn hunk_layout(lines: &[Line]) -> HunkLayout {
    let mut blocks: Vec<ChangeBlock> = Vec::new();
    let mut row = 0;
    let mut previous = Side::Both;
    for (index, line) in lines.iter().enumerate() {
        let side = match line.kind {
            LineKind::Context => Side::Both,
            LineKind::Deleted => Side::Old,
            LineKind::Added => Side::New,
            LineKind::NoNewline => previous,
        };
        let open_block = blocks.last_mut().filter(|block| block.end() == index);
        match (side, open_block) {
            (Side::Old, Some(block)) if block.new_lines == 0 => block.old_lines += 1,
            (Side::New, Some(block)) => block.new_lines += 1,
            (_, closed_block) => {
                row += closed_block.map(|block| block.split_rows()).unwrap_or(0);
                match side {
                    Side::Both => row += 1,
                    Side::Old => blocks.push(ChangeBlock { start: index, old_lines: 1, new_lines: 0, split_offset: row }),
                    Side::New => blocks.push(ChangeBlock { start: index, old_lines: 0, new_lines: 1, split_offset: row }),
                }
            }
        }
        previous = side;
    }
    if let Some(block) = blocks.last().filter(|block| block.end() == lines.len()) {
        row += block.split_rows();
    }
    HunkLayout { blocks, split_rows: row }
}

fn hunk_lines<'a>(file: &'a DiffFile, hunk: &Hunk) -> &'a [Line] {
    &file.lines[hunk.lines.clone()]
}

fn file_layouts(file: &DiffFile) -> Vec<HunkLayout> {
    file.hunks.iter().map(|hunk| hunk_layout(hunk_lines(file, hunk))).collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TokenClass {
    Word,
    Space,
    Other,
}

fn token_class(character: char) -> TokenClass {
    if character.is_alphanumeric() || character == '_' {
        TokenClass::Word
    } else if character.is_whitespace() {
        TokenClass::Space
    } else {
        TokenClass::Other
    }
}

struct Token<'a> {
    text: &'a str,
    start: u32,
    end: u32,
}

fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut found: Vec<Token> = Vec::new();
    let mut unit = 0;
    let mut previous: Option<TokenClass> = None;
    for (byte, character) in text.char_indices() {
        let class = token_class(character);
        let width = character.len_utf16() as u32;
        let joins = previous == Some(class) && class != TokenClass::Other;
        match found.last_mut() {
            Some(last) if joins => {
                last.text = &text[byte - last.text.len()..byte + character.len_utf8()];
                last.end += width;
            }
            _ => found.push(Token { text: &text[byte..byte + character.len_utf8()], start: unit, end: unit + width }),
        }
        unit += width;
        previous = Some(class);
    }
    found
}

fn kept_tokens(old: &[Token], new: &[Token]) -> (Vec<bool>, Vec<bool>) {
    let mut old_kept = vec![false; old.len()];
    let mut new_kept = vec![false; new.len()];
    let mut prefix = 0;
    while prefix < old.len() && prefix < new.len() && old[prefix].text == new[prefix].text {
        old_kept[prefix] = true;
        new_kept[prefix] = true;
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old.len() - prefix && suffix < new.len() - prefix && old[old.len() - 1 - suffix].text == new[new.len() - 1 - suffix].text {
        old_kept[old.len() - 1 - suffix] = true;
        new_kept[new.len() - 1 - suffix] = true;
        suffix += 1;
    }
    let old_middle = &old[prefix..old.len() - suffix];
    let new_middle = &new[prefix..new.len() - suffix];
    let width = new_middle.len() + 1;
    if old_middle.is_empty() || new_middle.is_empty() || (old_middle.len() + 1) * width > WORD_DIFF_MAX_CELLS {
        return (old_kept, new_kept);
    }
    let mut common = vec![0u32; (old_middle.len() + 1) * width];
    for old_index in (0..old_middle.len()).rev() {
        for new_index in (0..new_middle.len()).rev() {
            common[old_index * width + new_index] = if old_middle[old_index].text == new_middle[new_index].text {
                common[(old_index + 1) * width + new_index + 1] + 1
            } else {
                common[(old_index + 1) * width + new_index].max(common[old_index * width + new_index + 1])
            };
        }
    }
    let (mut old_index, mut new_index) = (0, 0);
    while old_index < old_middle.len() && new_index < new_middle.len() {
        if old_middle[old_index].text == new_middle[new_index].text {
            old_kept[prefix + old_index] = true;
            new_kept[prefix + new_index] = true;
            old_index += 1;
            new_index += 1;
        } else if common[(old_index + 1) * width + new_index] >= common[old_index * width + new_index + 1] {
            old_index += 1;
        } else {
            new_index += 1;
        }
    }
    (old_kept, new_kept)
}

fn changed_ranges(found: &[Token], kept: &[bool]) -> Vec<[u32; 2]> {
    let mut ranges: Vec<[u32; 2]> = Vec::new();
    for (token, token_kept) in found.iter().zip(kept) {
        if *token_kept {
            continue;
        }
        match ranges.last_mut() {
            Some(last) if last[1] == token.start => last[1] = token.end,
            _ => ranges.push([token.start, token.end]),
        }
    }
    ranges
}

fn word_ranges(text: &str, partner_text: &str, is_old_side: bool) -> Vec<[u32; 2]> {
    let own = tokens(text);
    let partner = tokens(partner_text);
    if is_old_side {
        let (own_kept, _) = kept_tokens(&own, &partner);
        changed_ranges(&own, &own_kept)
    } else {
        let (_, own_kept) = kept_tokens(&partner, &own);
        changed_ranges(&own, &own_kept)
    }
}

fn shown_path(file: &DiffFile) -> String {
    file.new_path.as_ref().or(file.old_path.as_ref()).map(|path| path.shown()).unwrap_or_default()
}

fn hunk_header(hunk: &Hunk) -> String {
    let context = display_text(&hunk.context);
    let ranges = format!("@@ -{},{} +{},{} @@", hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count);
    if context.is_empty() { ranges } else { format!("{ranges} {context}") }
}

fn line_count(file: &DiffFile, kind: LineKind) -> u32 {
    file.lines.iter().filter(|line| line.kind == kind).count() as u32
}

fn change_runs(lines: &[Line], layout: &HunkLayout, first_row: u32, first_split_row: u32) -> Vec<ChangeRunDto> {
    let mut runs: Vec<ChangeRunDto> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if line.kind != LineKind::Added && line.kind != LineKind::Deleted {
            continue;
        }
        let row = first_row + index as u32;
        match runs.last_mut() {
            Some(run) if run.kind == line.kind && run.row + run.rows == row => run.rows += 1,
            _ => runs.push(ChangeRunDto { kind: line.kind, row, split_row: first_split_row + layout.split_offset(index), rows: 1 }),
        }
    }
    runs
}

fn outline(view: &DiffView) -> OutlineDto {
    let mut row = 0;
    let mut split_row = 0;
    let files = view
        .files
        .iter()
        .map(|file| {
            let file_row = row;
            let file_split_row = split_row;
            row += 1;
            split_row += 1;
            let hunks = file
                .hunks
                .iter()
                .zip(file_layouts(file))
                .map(|(hunk, layout)| {
                    let rows = 1 + hunk.lines.len() as u32;
                    let split_rows = 1 + layout.split_rows;
                    let outlined = HunkOutlineDto {
                        key: hunk.key,
                        row,
                        rows,
                        old_start: hunk.old_start,
                        old_count: hunk.old_count,
                        new_start: hunk.new_start,
                        new_count: hunk.new_count,
                        context: display_text(&hunk.context),
                        split_row,
                        split_rows,
                        changes: change_runs(hunk_lines(file, hunk), &layout, row + 1, split_row + 1),
                    };
                    row += rows;
                    split_row += split_rows;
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
                split_row: file_split_row,
            }
        })
        .collect();
    OutlineDto { view: view.id, total_rows: row, files, split_total_rows: split_row }
}

struct Window {
    layout: RowLayout,
    from: u32,
    until: u32,
}

impl Window {
    fn place(&self, row: u32, split_row: u32) -> u32 {
        match self.layout {
            RowLayout::Unified => row,
            RowLayout::Split => split_row,
        }
    }

    fn holds(&self, row: u32, split_row: u32) -> bool {
        (self.from..self.until).contains(&self.place(row, split_row))
    }

    fn ends_before(&self, end_row: u32, end_split_row: u32) -> bool {
        self.place(end_row, end_split_row) <= self.from
    }

    fn starts_after(&self, row: u32, split_row: u32) -> bool {
        self.place(row, split_row) >= self.until
    }
}

struct Segment {
    start: usize,
    end: usize,
    first_offset: u32,
}

fn split_segments(layout: &HunkLayout, line_count: usize) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut index = 0;
    let mut offset = 0;
    for block in &layout.blocks {
        segments.push(Segment { start: index, end: block.start, first_offset: offset });
        let new_start = block.start + block.old_lines;
        segments.push(Segment { start: block.start, end: new_start, first_offset: block.split_offset });
        segments.push(Segment { start: new_start, end: block.end(), first_offset: block.split_offset });
        index = block.end();
        offset = block.split_offset + block.split_rows();
    }
    segments.push(Segment { start: index, end: line_count, first_offset: offset });
    segments
}

fn candidate_lines(window: &Window, layout: &HunkLayout, row: u32, split_row: u32, line_count: usize) -> Vec<usize> {
    let (segments, body_start) = match window.layout {
        RowLayout::Unified => (vec![Segment { start: 0, end: line_count, first_offset: 0 }], row + 1),
        RowLayout::Split => (split_segments(layout, line_count), split_row + 1),
    };
    let from = window.from.saturating_sub(body_start) as usize;
    let until = window.until.saturating_sub(body_start) as usize;
    let mut found: Vec<usize> = segments
        .iter()
        .flat_map(|segment| {
            let first = segment.first_offset as usize;
            let start = segment.start + from.saturating_sub(first);
            let end = segment.end.min(segment.start + until.saturating_sub(first));
            start..end.max(start)
        })
        .collect();
    found.sort_unstable();
    found
}

fn line_row(file: &DiffFile, hunk: &Hunk, layout: &HunkLayout, index: usize, row: u32, split_row: u32) -> RowDto {
    let lines = hunk_lines(file, hunk);
    let line = &lines[index];
    let text = line_text(line);
    let word_ranges = match layout.partner(lines, index) {
        Some(partner) => word_ranges(&text, &line_text(&lines[partner]), line.kind == LineKind::Deleted),
        None => Vec::new(),
    };
    RowDto { row, kind: RowKind::Line, file: file.key, hunk: Some(hunk.key), line: Some(line.id), line_kind: Some(line.kind), old_no: line.old_no, new_no: line.new_no, text, word_ranges, split_row }
}

fn rows_in(view: &DiffView, window: &Window) -> Vec<RowDto> {
    let mut rows = Vec::new();
    let mut row = 0;
    let mut split_row = 0;
    for file in &view.files {
        if window.starts_after(row, split_row) {
            break;
        }
        let layouts = file_layouts(file);
        let file_rows = 1 + file.hunks.iter().map(|hunk| 1 + hunk.lines.len() as u32).sum::<u32>();
        let file_split_rows = 1 + layouts.iter().map(|layout| 1 + layout.split_rows).sum::<u32>();
        if window.ends_before(row + file_rows, split_row + file_split_rows) {
            row += file_rows;
            split_row += file_split_rows;
            continue;
        }
        if window.holds(row, split_row) {
            rows.push(RowDto { row, kind: RowKind::FileHeader, file: file.key, hunk: None, line: None, line_kind: None, old_no: None, new_no: None, text: shown_path(file), word_ranges: Vec::new(), split_row });
        }
        row += 1;
        split_row += 1;
        for (hunk, layout) in file.hunks.iter().zip(&layouts) {
            let hunk_rows = 1 + hunk.lines.len() as u32;
            let hunk_split_rows = 1 + layout.split_rows;
            if window.starts_after(row, split_row) {
                break;
            }
            if !window.ends_before(row + hunk_rows, split_row + hunk_split_rows) {
                if window.holds(row, split_row) {
                    rows.push(RowDto { row, kind: RowKind::HunkHeader, file: file.key, hunk: Some(hunk.key), line: None, line_kind: None, old_no: None, new_no: None, text: hunk_header(hunk), word_ranges: Vec::new(), split_row });
                }
                for index in candidate_lines(window, layout, row, split_row, hunk.lines.len()) {
                    let line_unified_row = row + 1 + index as u32;
                    let line_split_row = split_row + 1 + layout.split_offset(index);
                    if window.holds(line_unified_row, line_split_row) {
                        rows.push(line_row(file, hunk, layout, index, line_unified_row, line_split_row));
                    }
                }
            }
            row += hunk_rows;
            split_row += hunk_split_rows;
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
    let window = Window { layout: args.layout, from: args.from, until: args.from.saturating_add(args.count) };
    held_view(state, args.view, |view| rows_in(view, &window))
}
