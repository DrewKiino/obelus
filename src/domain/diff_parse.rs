use crate::domain::diff::{DiffFile, Hunk, Line, LineKind};
use crate::domain::ids::{FileKey, HunkKey, LineId};
use crate::domain::repo::RepoPath;
use crate::domain::status::ChangeKind;

const SUBMODULE_MODE: u32 = 0o160000;
const PATCH_START: &[u8] = b"diff --git ";
const HUNK_START: &[u8] = b"@@ ";
const BINARY_NOTICE_START: &[u8] = b"Binary files ";
const GIT_BINARY_PATCH: &[u8] = b"GIT binary patch";

#[derive(Debug, PartialEq, Eq)]
pub struct RawRecord {
    pub old_mode: u32,
    pub new_mode: u32,
    pub status: u8,
    pub score: u8,
    pub old_path: RepoPath,
    pub new_path: RepoPath,
}

#[derive(Default)]
pub struct Numbering {
    pub next_file: u32,
    pub next_hunk: u32,
    pub next_line: u32,
}

impl Numbering {
    fn file(&mut self) -> FileKey {
        let key = FileKey(self.next_file);
        self.next_file += 1;
        key
    }

    fn hunk(&mut self) -> HunkKey {
        let key = HunkKey(self.next_hunk);
        self.next_hunk += 1;
        key
    }

    fn line(&mut self) -> LineId {
        let id = LineId(self.next_line);
        self.next_line += 1;
        id
    }
}

fn octal(field: &[u8]) -> u32 {
    std::str::from_utf8(field).ok().and_then(|text| u32::from_str_radix(text, 8).ok()).unwrap_or(0)
}

fn decimal(field: &[u8]) -> Option<u32> {
    std::str::from_utf8(field).ok()?.parse().ok()
}

fn raw_records(section: &[u8]) -> Vec<RawRecord> {
    let mut fields = section.split(|byte| *byte == 0);
    let mut records = Vec::new();
    while let Some(head) = fields.next() {
        let Some(head) = head.strip_prefix(b":") else { break };
        let parts: Vec<&[u8]> = head.split(|byte| *byte == b' ').collect();
        let [old_mode, new_mode, _old_id, _new_id, status] = parts[..] else { break };
        let letter = status.first().copied().unwrap_or(b'M');
        let score = decimal(&status[1.min(status.len())..]).unwrap_or(0).min(100) as u8;
        let first_path = RepoPath(fields.next().unwrap_or_default().to_vec());
        let second_path = if letter == b'R' || letter == b'C' { Some(RepoPath(fields.next().unwrap_or_default().to_vec())) } else { None };
        let (old_path, new_path) = match second_path {
            Some(renamed_to) => (first_path, renamed_to),
            None => (first_path.clone(), first_path),
        };
        records.push(RawRecord { old_mode: octal(old_mode), new_mode: octal(new_mode), status: letter, score, old_path, new_path });
    }
    records
}

fn split_raw_and_patch(output: &[u8]) -> (&[u8], &[u8]) {
    match output.windows(2).position(|pair| pair == b"\0\0") {
        Some(end) if output.starts_with(b":") => (&output[..end + 1], &output[end + 2..]),
        _ if output.starts_with(b":") => (output, &[]),
        _ => (&[], output),
    }
}

fn patch_chunks(patch: &[u8]) -> Vec<&[u8]> {
    let mut starts: Vec<usize> = Vec::new();
    let mut offset = 0;
    for line in patch.split_inclusive(|byte| *byte == b'\n') {
        if line.starts_with(PATCH_START) {
            starts.push(offset);
        }
        offset += line.len();
    }
    starts.iter().enumerate().map(|(index, start)| &patch[*start..starts.get(index + 1).copied().unwrap_or(patch.len())]).collect()
}

fn hunk_ranges(header: &[u8]) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
    let rest = header.strip_prefix(HUNK_START)?;
    let close = rest.windows(3).position(|window| window == b" @@")?;
    let ranges = std::str::from_utf8(&rest[..close]).ok()?;
    let mut sides = ranges.split(' ');
    let side = |text: &str, sign: char| -> Option<(u32, u32)> {
        let body = text.strip_prefix(sign)?;
        match body.split_once(',') {
            Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
            None => Some((body.parse().ok()?, 1)),
        }
    };
    let (old_start, old_count) = side(sides.next()?, '-')?;
    let (new_start, new_count) = side(sides.next()?, '+')?;
    let after = &rest[close + 3..];
    let context = after.strip_prefix(b" ").unwrap_or(after).to_vec();
    Some((old_start, old_count, new_start, new_count, context))
}

fn without_newline(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\n").unwrap_or(line)
}

fn change_kind(record: &RawRecord, has_hunks: bool, binary: bool) -> ChangeKind {
    if record.old_mode == SUBMODULE_MODE || record.new_mode == SUBMODULE_MODE {
        return ChangeKind::Submodule;
    }
    match record.status {
        b'A' => ChangeKind::Added,
        b'D' => ChangeKind::Deleted,
        b'R' => ChangeKind::Renamed { similarity: record.score },
        b'C' => ChangeKind::Copied { similarity: record.score },
        b'T' => ChangeKind::TypeChanged,
        b'U' => ChangeKind::Conflicted,
        _ if record.old_mode != record.new_mode && !has_hunks && !binary => ChangeKind::ModeOnly,
        _ => ChangeKind::Modified,
    }
}

fn parsed_file(record: &RawRecord, chunk: &[u8], numbering: &mut Numbering) -> DiffFile {
    let mut header = Vec::new();
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    let mut binary = false;
    let mut old_no = 0;
    let mut new_no = 0;
    for raw_line in chunk.split_inclusive(|byte| *byte == b'\n') {
        let line = without_newline(raw_line);
        if let Some((old_start, old_count, new_start, new_count, context)) = hunk_ranges(line) {
            hunks.push(Hunk { key: numbering.hunk(), old_start, old_count, new_start, new_count, context, lines: lines.len()..lines.len() });
            old_no = old_start;
            new_no = new_start;
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            if line.starts_with(BINARY_NOTICE_START) || line == GIT_BINARY_PATCH {
                binary = true;
            }
            header.extend_from_slice(raw_line);
            continue;
        };
        let (kind, numbers) = match line.first() {
            Some(b' ') => (LineKind::Context, (Some(old_no), Some(new_no))),
            Some(b'-') => (LineKind::Deleted, (Some(old_no), None)),
            Some(b'+') => (LineKind::Added, (None, Some(new_no))),
            Some(b'\\') => (LineKind::NoNewline, (None, None)),
            _ => continue,
        };
        match kind {
            LineKind::Context => {
                old_no += 1;
                new_no += 1;
            }
            LineKind::Deleted => old_no += 1,
            LineKind::Added => new_no += 1,
            LineKind::NoNewline => {}
        }
        let bytes = if kind == LineKind::NoNewline { line.to_vec() } else { line[1..].to_vec() };
        lines.push(Line { id: numbering.line(), kind, old_no: numbers.0, new_no: numbers.1, bytes });
        hunk.lines.end = lines.len();
    }
    let change = change_kind(record, !hunks.is_empty(), binary);
    let old_path = (record.status != b'A').then(|| record.old_path.clone());
    let new_path = (record.status != b'D').then(|| record.new_path.clone());
    let mode = |value: u32| (value != 0).then_some(value);
    DiffFile { key: numbering.file(), old_path, new_path, change, old_mode: mode(record.old_mode), new_mode: mode(record.new_mode), binary, header, hunks, lines }
}

pub fn parse_raw_patch(output: &[u8], numbering: &mut Numbering) -> Vec<DiffFile> {
    let (raw, patch) = split_raw_and_patch(output);
    let records: Vec<RawRecord> = raw_records(raw).into_iter().filter(|record| record.status != b'U').collect();
    let chunks = patch_chunks(patch);
    records.iter().zip(chunks.iter().chain(std::iter::repeat(&&b""[..]))).map(|(record, chunk)| parsed_file(record, chunk, numbering)).collect()
}
