use indexmap::{IndexMap, IndexSet};

use super::canvas::{Anchor, Canvas, TextAt};
use super::style::status_class;
use super::text::{Weight, esc, rich, rich_width, sans_width, without_backticks};
use crate::sequences::{EdgeStyle, OverviewBox, OverviewEdge, OverviewRow, Sequences, Status};

const OVERVIEW_WIDTH: f64 = 1090.0;
const MIN_BOX_W: f64 = 150.0;
const MAX_BOX_W: f64 = 232.0;
const BOX_PAD: f64 = 12.0;
const FIRST_ROW_Y: f64 = 56.0;
const MIN_ROW_STEP: f64 = 130.0;
const ROW_CLEARANCE: f64 = 58.0;
const STACK_GAP: f64 = 16.0;
const LABEL_PAD: f64 = 8.0;
const ARROWHEAD: f64 = 9.0;
const MIN_COLUMN_GAP: f64 = 40.0;
const TITLE_SIZE: f64 = 12.5;
const SUBTITLE_SIZE: f64 = 11.5;
const LABEL_SIZE: f64 = 11.0;
const KEY_LABEL_SIZE: f64 = 11.5;
const ROW_LABEL_SIZE: f64 = 13.0;
const ROW_LABEL_RISE: f64 = 36.0;
const LANE_RISE: f64 = 16.0;
const LANE_STEP: f64 = 22.0;
const LABEL_OVER_LANES: f64 = 20.0;
const SIDE_STEP: f64 = 12.0;
const CHANNEL_DROP: f64 = 18.0;
const CHANNEL_ROOM: f64 = 30.0;
const DETOUR_PAD: f64 = 10.0;
const LINK_LABEL_DROP: f64 = 16.0;
const RETURN_OFFSET: f64 = 7.0;
const LINK_CLEAR: f64 = 20.0;

pub(super) struct Laid {
    pub(super) canvas: Canvas,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) aria: String,
    pub(super) statuses: Vec<Status>,
}

fn title_width(text: &str) -> f64 {
    sans_width(text, TITLE_SIZE, Weight::SemiBold)
}

fn subtitle_width(text: &str) -> f64 {
    rich_width(text, SUBTITLE_SIZE, Weight::Regular)
}

fn label_font(style: EdgeStyle) -> (f64, Weight) {
    if style == EdgeStyle::Key {
        (KEY_LABEL_SIZE, Weight::SemiBold)
    } else {
        (LABEL_SIZE, Weight::Regular)
    }
}

fn label_width(edge: &OverviewEdge) -> f64 {
    let (size, weight) = label_font(edge.style);
    rich_width(&edge.label, size, weight)
}

fn wrap_subtitle(subtitle: &str, limit: f64) -> Vec<String> {
    if subtitle.is_empty() {
        return Vec::new();
    }
    if subtitle_width(subtitle) <= limit {
        return vec![subtitle.to_string()];
    }
    let is_code =
        subtitle.starts_with('`') && subtitle.ends_with('`') && subtitle.matches('`').count() == 2;
    let inner = if is_code {
        &subtitle[1..subtitle.len() - 1]
    } else {
        subtitle
    };
    if inner.contains('`') {
        return vec![subtitle.to_string()];
    }
    let marked = |piece: &str| {
        if is_code {
            format!("`{piece}`")
        } else {
            piece.to_string()
        }
    };
    let count = inner.chars().count();
    let inside = |index: usize| 0 < index && index + 1 < count;
    let mut splits: Vec<(&str, &str)> = Vec::new();
    for (index, (offset, ch)) in inner.char_indices().enumerate() {
        if ch == '/' && inside(index) {
            splits.push((&inner[..offset + 1], &inner[offset + 1..]));
        }
    }
    for (index, (offset, ch)) in inner.char_indices().enumerate() {
        if ch == ' ' && inside(index) {
            splits.push((&inner[..offset], &inner[offset + 1..]));
        }
    }
    let widest_half = |split: &(&str, &str)| {
        subtitle_width(&marked(split.0)).max(subtitle_width(&marked(split.1)))
    };
    match splits
        .iter()
        .min_by(|a, b| widest_half(a).total_cmp(&widest_half(b)))
    {
        Some((first, second)) => vec![marked(first), marked(second)],
        None => vec![subtitle.to_string()],
    }
}

fn box_height(lines: &[String]) -> f64 {
    38.0 + 12.0 * lines.len() as f64 + if lines.len() > 1 { 2.0 } else { 0.0 }
}

struct RowGeometry<'a> {
    slots: Vec<usize>,
    column_of: IndexMap<&'a str, usize>,
    lines: IndexMap<String, Vec<String>>,
    box_width: f64,
    xs: Vec<f64>,
}

fn row_geometry(row: &OverviewRow) -> RowGeometry<'_> {
    let mut slots: Vec<usize> = row
        .boxes
        .iter()
        .enumerate()
        .map(|(index, b)| b.slot_at(index))
        .collect::<IndexSet<_>>()
        .into_iter()
        .collect();
    slots.sort_unstable();
    let column_of: IndexMap<&str, usize> = row
        .boxes
        .iter()
        .enumerate()
        .map(|(index, b)| {
            (
                b.id.as_str(),
                slots
                    .iter()
                    .position(|slot| *slot == b.slot_at(index))
                    .unwrap_or(0),
            )
        })
        .collect();
    let lines: IndexMap<String, Vec<String>> = row
        .boxes
        .iter()
        .map(|b| {
            (
                b.id.clone(),
                wrap_subtitle(&b.subtitle, MAX_BOX_W - 2.0 * BOX_PAD),
            )
        })
        .collect();
    let widest = row
        .boxes
        .iter()
        .map(|b| {
            lines[b.id.as_str()]
                .iter()
                .map(|line| subtitle_width(line))
                .fold(title_width(&b.title), f64::max)
        })
        .fold(0.0, f64::max);
    let box_width = MIN_BOX_W.max((widest + 2.0 * BOX_PAD).round_ties_even());
    let mut needed = vec![MIN_COLUMN_GAP; slots.len().saturating_sub(1)];
    for edge in &row.edges {
        let (Some(&a), Some(&b)) = (
            column_of.get(edge.from.as_str()),
            column_of.get(edge.to.as_str()),
        ) else {
            continue;
        };
        if a.abs_diff(b) != 1 || edge.style == EdgeStyle::Fallback {
            continue;
        }
        let left = a.min(b);
        needed[left] = needed[left].max(label_width(edge) + 2.0 * LABEL_PAD + ARROWHEAD);
    }
    let columns = slots.len() as f64;
    let spaces = (slots.len().max(2) - 1) as f64;
    let even_gap = (OVERVIEW_WIDTH - 20.0 - columns * box_width) / spaces;
    let gaps: Vec<f64> = if needed.iter().all(|gap| *gap <= even_gap) {
        vec![even_gap; needed.len()]
    } else {
        let spare = ((OVERVIEW_WIDTH - 20.0 - columns * box_width - needed.iter().sum::<f64>())
            / spaces)
            .max(0.0);
        needed.iter().map(|gap| gap + spare).collect()
    };
    let mut xs = vec![10.0];
    for gap in gaps {
        let last = xs[xs.len() - 1];
        xs.push(last + box_width + gap);
    }
    RowGeometry {
        slots,
        column_of,
        lines,
        box_width,
        xs,
    }
}

fn row_label_offset(boxes_top: f64, lanes: usize) -> f64 {
    if lanes == 0 {
        return -ROW_LABEL_RISE;
    }
    let top_lane = boxes_top - LANE_RISE - (lanes - 1) as f64 * LANE_STEP;
    (-ROW_LABEL_RISE).min(top_lane - LABEL_OVER_LANES)
}

struct Stack<'a> {
    boxes: Vec<&'a OverviewBox>,
    heights: Vec<f64>,
    top_offset: f64,
}

fn stack_layout<'a>(
    row: &'a OverviewRow,
    lines: &IndexMap<String, Vec<String>>,
) -> (IndexMap<usize, Stack<'a>>, f64, f64) {
    let mut stacks: IndexMap<usize, Vec<&OverviewBox>> = IndexMap::new();
    for (index, b) in row.boxes.iter().enumerate() {
        stacks.entry(b.slot_at(index)).or_default().push(b);
    }
    let mut spans = IndexMap::new();
    let mut above = f64::INFINITY;
    let mut below = f64::NEG_INFINITY;
    for (slot, boxes) in stacks {
        let heights: Vec<f64> = boxes
            .iter()
            .map(|b| box_height(&lines[b.id.as_str()]))
            .collect();
        let total = heights.iter().sum::<f64>() + STACK_GAP * (boxes.len() as f64 - 1.0);
        above = above.min(25.0 - total / 2.0);
        below = below.max(25.0 + total / 2.0);
        spans.insert(
            slot,
            Stack {
                boxes,
                heights,
                top_offset: 25.0 - total / 2.0,
            },
        );
    }
    if spans.is_empty() {
        above = 0.0;
        below = 50.0;
    }
    if row.edges.iter().any(|e| e.style == EdgeStyle::Fallback) {
        below += 26.0;
    }
    (spans, above, below)
}

#[derive(Clone, Copy)]
struct Place {
    x: f64,
    y: f64,
    h: f64,
    w: f64,
    cy: f64,
    row: usize,
    col: usize,
    stack: usize,
    level: usize,
    lanes_on_top: bool,
}

struct EdgeLook {
    line_class: &'static str,
    marker: &'static str,
    label_class: &'static str,
    label_size: f64,
    label_weight: Weight,
}

fn edge_look(style: EdgeStyle) -> EdgeLook {
    let (label_size, label_weight) = label_font(style);
    let (line_class, marker, label_class) = match style {
        EdgeStyle::Key => ("ak", "ahk", "alk"),
        EdgeStyle::Fallback => ("ar dash", "ah", "al"),
        EdgeStyle::Plain => ("ar", "ah", "al"),
    };
    EdgeLook {
        line_class,
        marker,
        label_class,
        label_size,
        label_weight,
    }
}

pub(super) fn layout(facts: &Sequences) -> Option<Laid> {
    let rows = facts.overview_rows();
    if rows.is_empty() {
        return None;
    }
    let mut width = OVERVIEW_WIDTH;
    let mut labels = Canvas::default();
    let mut out = Canvas::default();
    let mut place: IndexMap<(String, String), Place> = IndexMap::new();
    let mut statuses: IndexSet<Status> = IndexSet::new();
    let row_of: IndexMap<&str, usize> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| (row.sequence.as_str(), index))
        .collect();
    let channels = channel_gaps(&link_rows(facts, &row_of));
    let mut bottoms = Vec::with_capacity(rows.len());
    let mut blocked = Vec::with_capacity(rows.len());
    let mut y = FIRST_ROW_Y;
    let mut last_below = 0.0;
    for (index, row) in rows.iter().enumerate() {
        let geometry = row_geometry(row);
        let (spans, above, below) = stack_layout(row, &geometry.lines);
        let shapes = edge_shapes(row, &geometry.column_of);
        let topped: IndexSet<&str> = row
            .edges
            .iter()
            .zip(&shapes)
            .filter(|(_, shape)| matches!(shape, Some(Shape::Over(_))))
            .flat_map(|(edge, _)| [edge.from.as_str(), edge.to.as_str()])
            .collect();
        let label_offset = row_label_offset(above, lane_count(&shapes));
        let raised = -ROW_LABEL_RISE - label_offset;
        if index == 0 {
            y += raised;
        } else {
            let channel = if channels.contains(&(index - 1)) {
                CHANNEL_ROOM
            } else {
                0.0
            };
            y += MIN_ROW_STEP.max(last_below - above + ROW_CLEARANCE + channel) + raised;
        }
        last_below = below;
        let bw = geometry.box_width;
        width = width.max(geometry.xs[geometry.xs.len() - 1] + bw + 10.0);
        let label_width = rich_width(&row.label, ROW_LABEL_SIZE, Weight::Bold);
        labels.text(TextAt {
            class: "",
            x: 10.0,
            y: y + label_offset,
            anchor: Anchor::Start,
            markup: &rich(&row.label),
        });
        let mut row_blocked = vec![(10.0, 10.0 + label_width)];
        for (slot, stack) in &spans {
            let col = geometry.slots.iter().position(|s| s == slot).unwrap_or(0);
            let x = geometry.xs[col];
            row_blocked.push((x, x + bw));
            let mut by = y + stack.top_offset;
            for (level, (b, &h)) in stack.boxes.iter().zip(&stack.heights).enumerate() {
                statuses.insert(b.status);
                let key = if b.key { " key" } else { "" };
                let sub_lines = &geometry.lines[b.id.as_str()];
                let ty = by + if sub_lines.is_empty() { 24.0 } else { 21.0 };
                out.open_group(&format!("bx {}{key}", status_class(b.status)));
                out.rect("", x, by, bw, h, 6.0);
                out.text(TextAt {
                    class: "",
                    x: x + bw / 2.0,
                    y: ty,
                    anchor: Anchor::Middle,
                    markup: &esc(&b.title),
                });
                for (line_index, line) in sub_lines.iter().enumerate() {
                    out.text(TextAt {
                        class: "m",
                        x: x + bw / 2.0,
                        y: ty + 17.0 + 13.0 * line_index as f64,
                        anchor: Anchor::Middle,
                        markup: &rich(line),
                    });
                }
                out.close_group();
                place.insert(
                    (row.sequence.clone(), b.id.clone()),
                    Place {
                        x,
                        y: by,
                        h,
                        w: bw,
                        cy: by + h / 2.0,
                        row: index,
                        col,
                        stack: stack.boxes.len(),
                        level,
                        lanes_on_top: level == 0 && topped.contains(b.id.as_str()),
                    },
                );
                by += h + STACK_GAP;
            }
        }
        row_blocked.extend(draw_edges(&mut out, row, &shapes, &place, y + above));
        blocked.push(row_blocked);
        bottoms.push(y + below);
    }
    let bands = RowBands {
        bottoms,
        blocked,
        width,
    };
    draw_links(&mut out, facts, &place, &bands);
    let height = (y + last_below + 20.0).round_ties_even();
    let order: Vec<&str> = rows.iter().map(|r| r.sequence.as_str()).collect();
    let mut canvas = Canvas::default();
    canvas.open_group("lane");
    canvas.raw(&labels.markup);
    canvas.close_group();
    canvas.raw(&out.markup);
    Some(Laid {
        canvas,
        width,
        height,
        aria: overview_aria(facts, &order),
        statuses: statuses.into_iter().collect(),
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Right,
    Left,
    Over(usize),
    Under,
}

fn edge_shapes(row: &OverviewRow, column_of: &IndexMap<&str, usize>) -> Vec<Option<Shape>> {
    let mut over: Vec<(usize, usize)> = Vec::new();
    let mut shapes: Vec<Option<Shape>> = row
        .edges
        .iter()
        .enumerate()
        .map(|(index, edge)| {
            let a = *column_of.get(edge.from.as_str())?;
            let b = *column_of.get(edge.to.as_str())?;
            Some(if edge.style == EdgeStyle::Fallback {
                Shape::Under
            } else if b == a + 1 {
                Shape::Right
            } else if b + 1 == a {
                Shape::Left
            } else {
                over.push((a.abs_diff(b), index));
                Shape::Over(0)
            })
        })
        .collect();
    over.sort_unstable();
    for (lane, (_, index)) in over.into_iter().enumerate() {
        shapes[index] = Some(Shape::Over(lane));
    }
    shapes
}

fn lane_count(shapes: &[Option<Shape>]) -> usize {
    shapes
        .iter()
        .filter(|shape| matches!(shape, Some(Shape::Over(_))))
        .count()
}

struct Routed {
    points: Vec<(f64, f64)>,
    label: (f64, f64, Anchor),
}

fn centre_x(place: &Place) -> f64 {
    place.x + place.w / 2.0
}

fn route_edge(shape: Shape, a: &Place, b: &Place, both: bool, boxes_top: f64) -> Routed {
    match shape {
        Shape::Right if b.stack > 1 => {
            let (x1, y1, x2, y2) = (a.x + a.w, a.cy, b.x - 2.0, b.cy);
            let label_y = if y2 <= y1 { y2 - 6.0 } else { y2 + 14.0 };
            Routed {
                points: vec![(x1, y1), (x2, y2)],
                label: (x2 - ARROWHEAD, label_y, Anchor::End),
            }
        }
        Shape::Right => {
            let yy = if both { a.cy - RETURN_OFFSET } else { a.cy };
            Routed {
                points: vec![(a.x + a.w, yy), (b.x - 2.0, yy)],
                label: ((a.x + a.w + b.x) / 2.0, yy - 6.0, Anchor::Middle),
            }
        }
        Shape::Left => {
            let yy = a.cy + 9.0;
            Routed {
                points: vec![(a.x, yy), (b.x + b.w + 2.0, yy)],
                label: ((a.x + b.x + b.w) / 2.0, yy + 14.0, Anchor::Middle),
            }
        }
        Shape::Under => {
            let (ax, bx) = (centre_x(a), centre_x(b));
            let low = (a.y + a.h).max(b.y + b.h) + 20.0;
            Routed {
                points: vec![(ax, a.y + a.h), (ax, low), (bx, low), (bx, b.y + b.h + 2.0)],
                label: ((ax + bx) / 2.0, low - 6.0, Anchor::Middle),
            }
        }
        Shape::Over(lane) => {
            let high = boxes_top - LANE_RISE - lane as f64 * LANE_STEP;
            let rightward = b.col >= a.col;
            let apart = match (both, rightward) {
                (false, _) => 0.0,
                (true, true) => -RETURN_OFFSET,
                (true, false) => RETURN_OFFSET,
            };
            let mut points = if a.level == 0 {
                vec![(centre_x(a) + apart, a.y), (centre_x(a) + apart, high)]
            } else if rightward {
                let side = a.x + a.w + SIDE_STEP;
                vec![(a.x + a.w, a.cy), (side, a.cy), (side, high)]
            } else {
                let side = a.x - SIDE_STEP;
                vec![(a.x, a.cy), (side, a.cy), (side, high)]
            };
            let start_x = points[points.len() - 1].0;
            let end_x = if b.level == 0 {
                centre_x(b) + apart
            } else if rightward {
                b.x - SIDE_STEP
            } else {
                b.x + b.w + SIDE_STEP
            };
            points.push((end_x, high));
            if b.level == 0 {
                points.push((end_x, b.y - 2.0));
            } else {
                let edge = if rightward {
                    b.x - 2.0
                } else {
                    b.x + b.w + 2.0
                };
                points.extend([(end_x, b.cy), (edge, b.cy)]);
            }
            Routed {
                points,
                label: ((start_x + end_x) / 2.0, high - 6.0, Anchor::Middle),
            }
        }
    }
}

fn draw_edges(
    out: &mut Canvas,
    row: &OverviewRow,
    shapes: &[Option<Shape>],
    place: &IndexMap<(String, String), Place>,
    boxes_top: f64,
) -> Vec<(f64, f64)> {
    let pairs: IndexSet<(&str, &str)> = row
        .edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
    let mut label_spans = Vec::new();
    for (edge, shape) in row.edges.iter().zip(shapes) {
        let (Some(shape), Some(a), Some(b)) = (
            shape,
            place.get(&(row.sequence.clone(), edge.from.clone())),
            place.get(&(row.sequence.clone(), edge.to.clone())),
        ) else {
            continue;
        };
        let look = edge_look(edge.style);
        let both = pairs.contains(&(edge.to.as_str(), edge.from.as_str()));
        let routed = route_edge(*shape, a, b, both, boxes_top);
        let (x, y, anchor) = routed.label;
        let width = rich_width(&edge.label, look.label_size, look.label_weight);
        out.path(look.line_class, &routed.points, look.marker);
        out.text(TextAt {
            class: look.label_class,
            x,
            y,
            anchor,
            markup: &rich(&edge.label),
        });
        label_spans.push(anchor.span(x, width));
    }
    label_spans
}

fn link_end(names: &[String]) -> Option<(String, String)> {
    match names {
        [sequence, id] => Some((sequence.clone(), id.clone())),
        _ => None,
    }
}

fn link_rows(facts: &Sequences, row_of: &IndexMap<&str, usize>) -> Vec<(usize, usize)> {
    facts
        .overview
        .links
        .iter()
        .filter_map(|link| {
            let from = row_of.get(link.from.first()?.as_str())?;
            let to = row_of.get(link.to.first()?.as_str())?;
            Some((*from, *to))
        })
        .collect()
}

fn channel_gaps(links: &[(usize, usize)]) -> IndexSet<usize> {
    let mut gaps = IndexSet::new();
    for &(from, to) in links {
        if from.abs_diff(to) < 2 {
            continue;
        }
        if from < to {
            gaps.extend([from, to - 1]);
        } else {
            gaps.extend([from - 1, to]);
        }
    }
    gaps
}

struct RowBands {
    bottoms: Vec<f64>,
    blocked: Vec<Vec<(f64, f64)>>,
    width: f64,
}

impl RowBands {
    fn channel(&self, gap: usize) -> f64 {
        self.bottoms[gap] + CHANNEL_DROP
    }

    fn free_x_between(&self, from: usize, to: usize, wanted: f64) -> f64 {
        let blocked: Vec<(f64, f64)> = self.blocked[from.min(to) + 1..from.max(to)]
            .iter()
            .flatten()
            .map(|(left, right)| (left - DETOUR_PAD, right + DETOUR_PAD))
            .collect();
        let free = |x: f64| !blocked.iter().any(|(left, right)| *left < x && x < *right);
        std::iter::once(wanted)
            .chain(blocked.iter().flat_map(|(left, right)| [*left, *right]))
            .filter(|x| free(*x) && (DETOUR_PAD..=self.width - DETOUR_PAD).contains(x))
            .min_by(|p, q| (p - wanted).abs().total_cmp(&(q - wanted).abs()))
            .unwrap_or(wanted)
    }
}

fn route_link(a: &Place, b: &Place, bands: &RowBands) -> Routed {
    let (y1, y2) = if b.y < a.y {
        (a.y, b.y + b.h + 2.0)
    } else {
        (a.y + a.h, b.y - 2.0)
    };
    let a_is_lower = b.y < a.y;
    let (upper, lower) = if a_is_lower { (b, a) } else { (a, b) };
    let beside_lanes = |place: &Place, touched_on_top: bool| {
        if touched_on_top && place.lanes_on_top {
            centre_x(place) - LINK_CLEAR
        } else {
            centre_x(place)
        }
    };
    let (ax, bx) = (beside_lanes(a, a_is_lower), beside_lanes(b, !a_is_lower));
    let under_upper = |x: f64| (x + 8.0, upper.y + upper.h + LINK_LABEL_DROP, Anchor::Start);
    let upper_x = centre_x(upper);
    if a.row.abs_diff(b.row) < 2 {
        let mid = (y1 + y2) / 2.0;
        let shared_left = a.x.max(b.x);
        let shared_right = (a.x + a.w).min(b.x + b.w);
        let wanted = (shared_left + shared_right) / 2.0;
        let inside = |x: &f64| shared_left + 12.0 <= *x && *x <= shared_right - 12.0;
        let straight = if !lower.lanes_on_top || (wanted - centre_x(lower)).abs() >= LINK_CLEAR {
            Some(wanted).filter(|_| shared_right - shared_left >= 24.0)
        } else {
            [centre_x(lower) - LINK_CLEAR, centre_x(lower) + LINK_CLEAR]
                .into_iter()
                .filter(inside)
                .min_by(|p, q| (p - wanted).abs().total_cmp(&(q - wanted).abs()))
        };
        if let Some(x) = straight {
            return Routed {
                points: vec![(x, y1), (x, y2)],
                label: under_upper(x),
            };
        }
        return Routed {
            points: vec![(ax, y1), (ax, mid), (bx, mid), (bx, y2)],
            label: under_upper(upper_x),
        };
    }
    let x = bands.free_x_between(a.row, b.row, ax);
    let (leave, arrive) = if a.row < b.row {
        (bands.channel(a.row), bands.channel(b.row - 1))
    } else {
        (bands.channel(a.row - 1), bands.channel(b.row))
    };
    Routed {
        points: vec![
            (ax, y1),
            (ax, leave),
            (x, leave),
            (x, arrive),
            (bx, arrive),
            (bx, y2),
        ],
        label: under_upper(upper_x),
    }
}

fn draw_links(
    out: &mut Canvas,
    facts: &Sequences,
    place: &IndexMap<(String, String), Place>,
    bands: &RowBands,
) {
    for link in &facts.overview.links {
        let (Some(a), Some(b)) = (
            link_end(&link.from).and_then(|k| place.get(&k)),
            link_end(&link.to).and_then(|k| place.get(&k)),
        ) else {
            continue;
        };
        let routed = route_link(a, b, bands);
        let (x, y, anchor) = routed.label;
        out.path("ak", &routed.points, "ahk");
        out.text(TextAt {
            class: "alk",
            x,
            y,
            anchor,
            markup: &rich(&link.label),
        });
    }
}

fn number_word(count: usize) -> String {
    match count {
        1 => "One".into(),
        2 => "Two".into(),
        3 => "Three".into(),
        4 => "Four".into(),
        5 => "Five".into(),
        other => other.to_string(),
    }
}

fn overview_aria(facts: &Sequences, order: &[&str]) -> String {
    let plural = if order.len() == 1 { "" } else { "s" };
    let head = format!("{} sequence{plural}.", number_word(order.len()));
    let [top, middle, bottom] = order else {
        return head;
    };
    let named = |id: &str| facts.sequences.iter().find(|s| s.id == id);
    for value in &facts.shared_values {
        let readers: IndexSet<&str> = value.read_by.iter().map(String::as_str).collect();
        let expected: IndexSet<&str> = [*top, *bottom].into_iter().collect();
        if value.written_by != *middle
            || readers.len() != expected.len()
            || !readers.iter().all(|r| expected.contains(r))
        {
            continue;
        }
        let (Some(writer), Some(first), Some(last)) = (named(middle), named(top), named(bottom))
        else {
            return head;
        };
        return format!(
            "{head} {} at the top and {} at the bottom read the {} that {} keeps in the middle row.",
            first.name,
            last.name,
            without_backticks(&value.name),
            writer.trigger
        );
    }
    head
}
