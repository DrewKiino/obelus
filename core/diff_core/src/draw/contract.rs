use indexmap::{IndexMap, IndexSet};

use super::canvas::{Anchor, Canvas, TextAt, n};
use super::text::{
    Family, RefText, Weight, esc, plain_width, ref_texts, rich, rich_width, without_backticks,
};
use crate::sequences::{Contract, ContractShape, Sequences};

const GAP: f64 = 8.0;
const PAD: f64 = 10.0;
const RECORD_MIN_PART_W: f64 = 200.0;
const TEXT_MIN_PART_W: f64 = 112.0;
const RECORD_PILL_PAD: f64 = 24.0;
const PART_SIZE: f64 = 12.0;
const CELL_SIZE: f64 = 12.0;
const REF_SIZE: f64 = 11.0;
const LANE_TITLE_SIZE: f64 = 12.5;
const LINE_STEP: f64 = 15.0;

pub(super) struct Laid {
    pub(super) canvas: Canvas,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) aria: String,
}

fn role_colour(role: Option<&str>) -> &'static str {
    match role {
        Some("from_value") => "s1",
        Some("data") => "s4",
        _ => "s3",
    }
}

fn segment_text_width(text: &str) -> f64 {
    plain_width(text, PART_SIZE, Weight::SemiBold, Family::Mono)
}

fn cell_text_width(text: &str) -> f64 {
    rich_width(text, CELL_SIZE, Weight::Regular)
}

fn title_width(text: &str) -> f64 {
    rich_width(text, LANE_TITLE_SIZE, Weight::Bold)
}

fn ref_width(text: &str) -> f64 {
    plain_width(text, REF_SIZE, Weight::Regular, Family::Sans)
}

fn ends_inside_code(line: &str) -> bool {
    line.matches('`').count() % 2 == 1
}

fn break_line(line: &mut String, next: &str) -> String {
    if ends_inside_code(line) {
        line.push('`');
        std::mem::replace(line, format!("`{next}"))
    } else {
        std::mem::replace(line, next.to_string())
    }
}

fn wrap_to_width(text: &str, limit: f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = format!("{line} {word}").trim().to_string();
        if !line.is_empty() && cell_text_width(&candidate) > limit {
            lines.push(break_line(&mut line, word));
        } else {
            line = candidate;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn given_lines(text: &str) -> Vec<String> {
    let mut given = text.split('\n');
    let mut line = given.next().unwrap_or_default().to_string();
    let mut lines = Vec::new();
    for next in given {
        lines.push(break_line(&mut line, next));
    }
    lines.push(line);
    lines
}

fn cell_lines(label: &str, refs: &[RefText], span_width: f64) -> (Vec<String>, Vec<Vec<String>>) {
    let label_lines = if label.contains('\n') {
        given_lines(label)
    } else {
        wrap_to_width(label, span_width)
    };
    if refs.is_empty() {
        return (label_lines, Vec::new());
    }
    let tokens: Vec<String> = refs.iter().map(|r| r.type_line.clone()).collect();
    let ref_lines = if ref_width(&tokens.join(" ")) <= span_width {
        vec![tokens]
    } else {
        tokens.into_iter().map(|token| vec![token]).collect()
    };
    (label_lines, ref_lines)
}

fn cell_min_width(label: &str, refs: &[RefText]) -> f64 {
    let one_word_a_line = wrap_to_width(label, 0.0);
    let widest_word = one_word_a_line
        .iter()
        .map(|word| cell_text_width(word))
        .fold(0.0, f64::max);
    let widest_ref = refs
        .iter()
        .map(|r| ref_width(&r.type_line))
        .fold(0.0, f64::max);
    widest_word.max(widest_ref) + 6.0
}

struct LaneCell<'a> {
    first: usize,
    last: usize,
    action: &'a str,
    refs: Vec<RefText>,
    colour: &'static str,
    anchor: Anchor,
}

fn cell_anchor(align: Option<&str>) -> Anchor {
    match align {
        Some("start") => Anchor::Start,
        Some("end") => Anchor::End,
        _ => Anchor::Middle,
    }
}

pub(super) fn layout(facts: &Sequences, contract: &Contract) -> Laid {
    let record = contract.shape == ContractShape::Record;
    let min_part_w = if record {
        RECORD_MIN_PART_W
    } else {
        TEXT_MIN_PART_W
    };
    let pill_pad = if record { RECORD_PILL_PAD } else { 0.0 };
    let index_of: IndexMap<&str, usize> = contract
        .parts
        .iter()
        .enumerate()
        .map(|(index, part)| (part.id.as_str(), index))
        .collect();
    let colours: Vec<&'static str> = contract
        .parts
        .iter()
        .map(|part| role_colour(part.role.as_deref()))
        .collect();
    let lanes: Vec<(String, Vec<Vec<LaneCell<'_>>>)> = contract
        .lanes
        .iter()
        .map(|lane| {
            let rows = lane
                .rows
                .iter()
                .map(|row| {
                    row.iter()
                        .filter_map(|cell| {
                            let a = *index_of.get(cell.from.as_str())?;
                            let b = *index_of.get(cell.to.as_str())?;
                            let (first, last) = (a.min(b), a.max(b));
                            let span_colours: IndexSet<&str> =
                                colours[first..=last].iter().copied().collect();
                            let colour = if span_colours.len() == 1 {
                                span_colours[0]
                            } else {
                                "s3"
                            };
                            Some(LaneCell {
                                first,
                                last,
                                action: &cell.action,
                                refs: ref_texts(&cell.refs),
                                colour,
                                anchor: cell_anchor(cell.align.as_deref()),
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .filter(|cells| !cells.is_empty())
                .collect();
            let title = match facts.lane_sequence(lane) {
                Some(name) => format!("{name}: {}", lane.title),
                None => lane.title.clone(),
            };
            (title, rows)
        })
        .collect();

    let mut part_w: Vec<f64> = contract
        .parts
        .iter()
        .map(|part| (segment_text_width(&part.text) + pill_pad).max(min_part_w))
        .collect();
    for (_, rows) in &lanes {
        for row in rows {
            for cell in row {
                let span = cell.first..=cell.last;
                let have = part_w[span.clone()].iter().sum::<f64>()
                    + GAP * (cell.last - cell.first) as f64
                    - 6.0;
                let shortfall = cell_min_width(cell.action, &cell.refs) - have;
                if shortfall > 0.0 {
                    part_w[cell.last] += shortfall;
                }
            }
        }
    }
    let widest_title = lanes
        .iter()
        .map(|(title, _)| title_width(title))
        .fold(0.0, f64::max);
    let parts_width = part_w.iter().sum::<f64>() + GAP * part_w.len().saturating_sub(1) as f64;
    let title_shortfall = widest_title - parts_width;
    if title_shortfall > 0.0 {
        let share = title_shortfall / part_w.len().max(1) as f64;
        part_w.iter_mut().for_each(|w| *w += share);
    }
    let mut columns: Vec<(f64, f64)> = Vec::new();
    let mut x = PAD;
    for w in &part_w {
        columns.push((x, x + w));
        x += w + GAP;
    }
    let width = x - GAP + PAD;

    let mut out = Canvas::default();
    if let Some(over) = &contract.overhead
        && let (Some(&a), Some(&b)) = (
            index_of.get(over.from.as_str()),
            index_of.get(over.to.as_str()),
        )
    {
        let colour = colours[a];
        let (ox0, ox1) = (columns[a.min(b)].0, columns[a.max(b)].1);
        out.raw(&format!(
            "<path class=\"br {colour}\" d=\"M{} 28V22H{}V28\"/>",
            n(ox0),
            n(ox1)
        ));
        out.text(TextAt {
            class: &format!("oh {colour}"),
            x: (ox0 + ox1) / 2.0,
            y: 16.0,
            anchor: Anchor::Middle,
            markup: &rich(&over.name),
        });
    }
    for ((part, &(x0, x1)), colour) in contract.parts.iter().zip(&columns).zip(&colours) {
        if record {
            out.rect(
                &format!("fc {colour}"),
                x0 + 3.0,
                30.0,
                x1 - x0 - 6.0,
                26.0,
                13.0,
            );
        }
        out.text(TextAt {
            class: &format!("ut {colour}"),
            x: (x0 + x1) / 2.0,
            y: 48.0,
            anchor: Anchor::Middle,
            markup: &esc(&part.text),
        });
    }
    let mut y = 66.0;
    for (title, rows) in &lanes {
        y += 22.0;
        out.text(TextAt {
            class: "lt",
            x: PAD,
            y,
            anchor: Anchor::Start,
            markup: &rich(title),
        });
        for row in rows {
            y += 18.0;
            let mut tallest = 0usize;
            for cell in row {
                let x0 = columns[cell.first].0 + 3.0;
                let x1 = columns[cell.last].1 - 3.0;
                let lx = match cell.anchor {
                    Anchor::Start => x0,
                    Anchor::Middle => (x0 + x1) / 2.0,
                    Anchor::End => x1,
                };
                out.raw(&format!(
                    "<path class=\"br {}\" d=\"M{} {}V{}H{}V{}\"/>",
                    cell.colour,
                    n(x0),
                    n(y - 6.0),
                    n(y),
                    n(x1),
                    n(y - 6.0)
                ));
                let (lines, ref_lines) = cell_lines(cell.action, &cell.refs, x1 - x0);
                for (index, line) in lines.iter().enumerate() {
                    out.text(TextAt {
                        class: "bl",
                        x: lx,
                        y: y + 16.0 + index as f64 * LINE_STEP,
                        anchor: cell.anchor,
                        markup: &rich(line),
                    });
                }
                for (index, tokens) in ref_lines.iter().enumerate() {
                    let joined = tokens.join(" ");
                    out.text(TextAt {
                        class: "sr",
                        x: lx,
                        y: y + 16.0 + (lines.len() + index) as f64 * LINE_STEP,
                        anchor: cell.anchor,
                        markup: &esc(&joined),
                    });
                }
                tallest = tallest.max(lines.len() + ref_lines.len().saturating_sub(1));
            }
            y += 22.0 + tallest as f64 * LINE_STEP;
        }
    }
    Laid {
        canvas: out,
        width,
        height: y + 8.0,
        aria: contract_aria(facts, contract),
    }
}

fn contract_aria(facts: &Sequences, contract: &Contract) -> String {
    let mut by: Vec<&str> = Vec::new();
    for lane in &contract.lanes {
        if let Some(name) = facts.lane_sequence(lane)
            && !by.contains(&name)
        {
            by.push(name);
        }
    }
    let who = match by.as_slice() {
        [] => String::new(),
        [only] => (*only).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    let head = without_backticks(&contract.heading());
    match by.len() {
        0 => head,
        1 => format!("{head}, with what {who} does with each part"),
        _ => format!("{head}, with what {who} do with each part"),
    }
}

pub(super) fn unlisted_parts(contract: &Contract) -> Vec<String> {
    let known: IndexSet<&str> = contract.parts.iter().map(|p| p.id.as_str()).collect();
    let mut problems = Vec::new();
    if let Some(over) = &contract.overhead {
        for id in [&over.from, &over.to] {
            if !known.contains(id.as_str()) {
                problems.push(format!(
                    "contract {}: the overhead names a part that is not listed: {id}",
                    contract.name
                ));
            }
        }
    }
    for lane in &contract.lanes {
        for cell in lane.rows.iter().flatten() {
            for id in [&cell.from, &cell.to] {
                if !known.contains(id.as_str()) {
                    problems.push(format!(
                        "contract {}: a cell names a part that is not listed: {id}",
                        contract.name
                    ));
                }
            }
        }
    }
    problems
}
