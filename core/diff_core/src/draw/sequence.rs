use indexmap::{IndexMap, IndexSet};

use super::canvas::{Anchor, Canvas, TextAt, n};
use super::style::status_class;
use super::text::{
    RefText, Weight, esc, file_lines_joined, ref_texts, rich, rich_width, sans_width,
    without_backticks,
};
use crate::sequences::{Event, Sequence, Status};

const BOX_PAD: f64 = 12.0;
const BOX_GAP: f64 = 12.0;
const LABEL_PAD: f64 = 10.0;
const FRAME_PAD: f64 = 8.0;
const NOTE_PAD: f64 = 11.0;
const DESIGN_WIDTH: f64 = 1000.0;
const MARGIN: f64 = 90.0;
const WIDEST_HEAD: f64 = 158.0;
const LABEL_SIZE: f64 = 12.0;
const REF_SIZE: f64 = 11.0;
const NOTE_SIZE: f64 = 12.0;
const GUARD_SIZE: f64 = 11.5;
const HEAD_TITLE_SIZE: f64 = 12.5;
const HEAD_SUBTITLE_SIZE: f64 = 11.5;

static CLOSING_END: Event = Event::End;

pub(super) struct Laid {
    pub(super) canvas: Canvas,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) statuses: Vec<Status>,
}

fn step_label_width(text: &str, key: bool) -> f64 {
    let weight = if key { Weight::Bold } else { Weight::Regular };
    rich_width(text, LABEL_SIZE, weight)
}

fn ref_line_width(refs: &[RefText], via: Option<&str>) -> f64 {
    let refs_width = if refs.is_empty() {
        0.0
    } else {
        sans_width(&file_lines_joined(refs), REF_SIZE, Weight::Regular)
    };
    refs_width
        + via.map_or(0.0, |via| {
            rich_width(&format!(" {via}"), REF_SIZE, Weight::Regular)
        })
}

fn head_width(title: &str, subtitle: &str) -> f64 {
    let subtitle_width = if subtitle.is_empty() {
        0.0
    } else {
        sans_width(subtitle, HEAD_SUBTITLE_SIZE, Weight::Regular)
    };
    sans_width(title, HEAD_TITLE_SIZE, Weight::SemiBold).max(subtitle_width) + 2.0 * BOX_PAD
}

fn event_names(event: &Event) -> Vec<&str> {
    match event {
        Event::Found { to, .. } => vec![to],
        Event::Call { from, to, .. } | Event::Return { from, to, .. } => vec![from, to],
        Event::SelfCall { on, .. } | Event::Note { on, .. } => vec![on],
        Event::Frame { from, to, .. } => vec![from, to],
        Event::Else { .. } | Event::End => Vec::new(),
    }
}

fn event_kind(event: &Event) -> &'static str {
    match event {
        Event::Found { .. } => "found",
        Event::Call { .. } => "call",
        Event::Return { .. } => "return",
        Event::SelfCall { .. } => "self",
        Event::Note { .. } => "note",
        Event::Frame { .. } => "frame",
        Event::Else { .. } => "else",
        Event::End => "end",
    }
}

pub(super) fn unlisted_lifelines(sequence: &Sequence) -> Vec<String> {
    let known: IndexSet<&str> = sequence.lifelines.iter().map(|l| l.id.as_str()).collect();
    sequence
        .events
        .iter()
        .flat_map(|event| {
            event_names(event)
                .into_iter()
                .filter(|name| !known.contains(name))
                .map(|name| {
                    format!(
                        "{}: {} names a lifeline that is not listed: {name}",
                        sequence.id,
                        event_kind(event)
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn drawable_events(sequence: &Sequence) -> Vec<&Event> {
    let known: IndexSet<&str> = sequence.lifelines.iter().map(|l| l.id.as_str()).collect();
    let resolves = |event: &Event| event_names(event).iter().all(|name| known.contains(name));
    let mut frame_drawn: Vec<bool> = Vec::new();
    let mut kept = Vec::new();
    for event in &sequence.events {
        match event {
            Event::Frame { .. } => {
                let drawn = resolves(event);
                frame_drawn.push(drawn);
                if drawn {
                    kept.push(event);
                }
            }
            Event::Else { .. } => {
                if frame_drawn.last() == Some(&true) {
                    kept.push(event);
                }
            }
            Event::End => {
                if frame_drawn.pop() == Some(true) {
                    kept.push(event);
                }
            }
            _ => {
                if resolves(event) {
                    kept.push(event);
                }
            }
        }
    }
    kept.extend(
        frame_drawn
            .into_iter()
            .filter(|drawn| *drawn)
            .map(|_| &CLOSING_END),
    );
    kept
}

struct Head<'a> {
    id: &'a str,
    title: &'a str,
    subtitle: String,
    status: Status,
}

fn lifeline_positions(
    heads: &[Head<'_>],
    events: &[&Event],
) -> (IndexMap<String, f64>, IndexMap<String, f64>) {
    let column: IndexMap<&str, usize> = heads
        .iter()
        .enumerate()
        .map(|(index, head)| (head.id, index))
        .collect();
    let even = (DESIGN_WIDTH - 2.0 * MARGIN) / (heads.len().max(2) - 1) as f64;
    let boxes: IndexMap<String, f64> = heads
        .iter()
        .map(|head| {
            (
                head.id.to_string(),
                WIDEST_HEAD
                    .min(even - 8.0)
                    .max(head_width(head.title, &head.subtitle)),
            )
        })
        .collect();
    let box_of = |index: usize| boxes[heads[index].id];
    let mut gaps: Vec<f64> = (0..heads.len().saturating_sub(1))
        .map(|i| even.max((box_of(i) + box_of(i + 1)) / 2.0 + BOX_GAP))
        .collect();
    for event in events {
        let (from, to, label, refs, key, via) = match event {
            Event::Call {
                from,
                to,
                label,
                refs,
                key,
                via,
                ..
            } => (from, to, label, refs, *key, via.as_deref()),
            Event::Return {
                from,
                to,
                label,
                refs,
                ..
            } => (from, to, label, refs, false, None),
            _ => continue,
        };
        let (a, b) = (column[from.as_str()], column[to.as_str()]);
        let (lo, hi) = (a.min(b), a.max(b));
        if lo == hi {
            continue;
        }
        let needed = step_label_width(label, key).max(ref_line_width(&ref_texts(refs), via))
            + 2.0 * LABEL_PAD;
        let have: f64 = gaps[lo..hi].iter().sum();
        if have < needed {
            let share = (needed - have) / (hi - lo) as f64;
            for gap in &mut gaps[lo..hi] {
                *gap += share;
            }
        }
    }
    let mut xs: IndexMap<String, f64> = IndexMap::new();
    let mut x = MARGIN.max(box_of(0) / 2.0 + 6.0);
    for (index, head) in heads.iter().enumerate() {
        if index > 0 {
            x += gaps[index - 1];
        }
        xs.insert(head.id.to_string(), x);
    }
    (xs, boxes)
}

struct Frame<'a> {
    operator: &'a str,
    guard: &'a str,
    from: &'a str,
    to: &'a str,
    top: f64,
    elses: Vec<(f64, &'a str)>,
    lo: f64,
    hi: f64,
}

struct Drawer<'a> {
    body: Canvas,
    frames: Vec<Frame<'a>>,
    right_edge: f64,
    limit: f64,
}

impl Drawer<'_> {
    fn cover(&mut self, x0: f64, x1: f64) {
        for frame in &mut self.frames {
            frame.lo = frame.lo.min(x0);
            frame.hi = frame.hi.max(x1);
        }
        self.right_edge = self.right_edge.max(x1 + 6.0);
    }

    fn ref_text(
        &mut self,
        x: f64,
        y: f64,
        refs: &[RefText],
        anchor: Anchor,
        via: Option<&str>,
    ) -> bool {
        if refs.is_empty() && via.is_none() {
            return false;
        }
        let width = ref_line_width(refs, via);
        let (x0, x1) = anchor.span(x, width);
        self.cover(x0, x1);
        let links = esc(&file_lines_joined(refs));
        let space_before_via = if refs.is_empty() { "" } else { " " };
        let extra = via.map_or(String::new(), |via| {
            format!(
                "{space_before_via}<tspan class=\"via\">{}</tspan>",
                rich(via)
            )
        });
        self.body.text(TextAt {
            class: "sr",
            x,
            y,
            anchor,
            markup: &format!("{links}{extra}"),
        });
        true
    }

    fn label(&mut self, x: f64, y: f64, text: &str, status: Status, anchor: Anchor, key: bool) {
        let width = step_label_width(text, key);
        let (x0, x1) = anchor.span(x, width);
        self.cover(x0, x1);
        let class = format!(
            "sl {}{}",
            status_class(status),
            if key { " key" } else { "" }
        );
        self.body.text(TextAt {
            class: &class,
            x,
            y,
            anchor,
            markup: &rich(text),
        });
        if status == Status::Removed {
            self.body.raw(&format!(
                "<line class=\"strike\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
                n(x0),
                n(y - 4.0),
                n(x1),
                n(y - 4.0)
            ));
        }
    }
}

fn marker(status: Status, open_head: bool) -> String {
    format!(
        "url(#{}{})",
        status_class(status),
        if open_head { "-o" } else { "" }
    )
}

pub(super) fn layout(sequence: &Sequence) -> Laid {
    let heads: Vec<Head<'_>> = sequence
        .lifelines
        .iter()
        .map(|l| Head {
            id: &l.id,
            title: &l.title,
            subtitle: without_backticks(&l.subtitle),
            status: l.status,
        })
        .collect();
    if heads.is_empty() {
        return Laid {
            canvas: Canvas::default(),
            width: DESIGN_WIDTH,
            height: 100.0,
            statuses: Vec::new(),
        };
    }
    let events = drawable_events(sequence);
    let (xs, boxes) = lifeline_positions(&heads, &events);
    let last = heads[heads.len() - 1].id;
    let limit = DESIGN_WIDTH.max(xs[last] + MARGIN.max(boxes[last] / 2.0 + 6.0));
    let mut drawer = Drawer {
        body: Canvas::default(),
        frames: Vec::new(),
        right_edge: limit,
        limit,
    };
    let mut used: IndexSet<Status> = IndexSet::new();
    let mut y: f64 = 100.0;
    for event in &events {
        match event {
            Event::Found {
                to,
                label,
                refs,
                status,
            } => {
                let x2 = xs[to.as_str()];
                let x1 = x2 - MARGIN + 8.0;
                drawer.body.raw(&format!(
                    "<circle class=\"dot {}\" cx=\"{}\" cy=\"{}\" r=\"4\"/>",
                    status_class(*status),
                    n(x1),
                    n(y)
                ));
                y = arrow(
                    &mut drawer,
                    &mut used,
                    ArrowAt {
                        x1,
                        x2,
                        y,
                        kind: ArrowKind::Found,
                        label,
                        refs,
                        status: *status,
                        key: false,
                        via: None,
                    },
                );
            }
            Event::Call {
                from,
                to,
                label,
                refs,
                status,
                key,
                via,
            } => {
                let (x1, x2) = (xs[from.as_str()], xs[to.as_str()]);
                y = arrow(
                    &mut drawer,
                    &mut used,
                    ArrowAt {
                        x1,
                        x2,
                        y,
                        kind: ArrowKind::Call,
                        label,
                        refs,
                        status: *status,
                        key: *key,
                        via: via.as_deref(),
                    },
                );
            }
            Event::Return {
                from,
                to,
                label,
                refs,
                status,
            } => {
                let (x1, x2) = (xs[from.as_str()], xs[to.as_str()]);
                y = arrow(
                    &mut drawer,
                    &mut used,
                    ArrowAt {
                        x1,
                        x2,
                        y,
                        kind: ArrowKind::Return,
                        label,
                        refs,
                        status: *status,
                        key: false,
                        via: None,
                    },
                );
            }
            Event::SelfCall {
                on,
                label,
                refs,
                status,
                key,
            } => {
                used.insert(*status);
                let refs = ref_texts(refs);
                let x = xs[on.as_str()];
                let widest = step_label_width(label, *key).max(ref_line_width(&refs, None));
                let flip_left = x + 40.0 + widest > drawer.limit - 4.0 && x - 10.0 - widest >= 4.0;
                let (lx, anchor) = if flip_left {
                    (x - 10.0, Anchor::End)
                } else {
                    (x + 40.0, Anchor::Start)
                };
                drawer.body.raw(&format!(
                    "<path class=\"sm {}\" d=\"M{} {}h30v20h-24\" marker-end=\"{}\"/>",
                    status_class(*status),
                    n(x),
                    n(y),
                    marker(*status, false)
                ));
                drawer.cover(x, x + 30.0);
                drawer.label(lx, y + 9.0, label, *status, anchor, *key);
                drawer.ref_text(lx, y + 25.0, &refs, anchor, None);
                y += 54.0;
            }
            Event::Note {
                on,
                text,
                refs,
                status,
            } => {
                used.insert(*status);
                let refs = ref_texts(refs);
                let at = xs[on.as_str()];
                let w = rich_width(text, NOTE_SIZE, Weight::Regular)
                    .max(ref_line_width(&refs, None))
                    + 2.0 * NOTE_PAD;
                let x = if at + 12.0 + w <= drawer.limit - 4.0 || at - 12.0 - w < 4.0 {
                    at + 12.0
                } else {
                    at - 12.0 - w
                };
                drawer.cover(x, x + w);
                drawer
                    .body
                    .open_group(&format!("nt {}", status_class(*status)));
                drawer.body.rect(
                    "",
                    x,
                    y - 15.0,
                    w,
                    if refs.is_empty() { 26.0 } else { 40.0 },
                    4.0,
                );
                drawer.body.text(TextAt {
                    class: "",
                    x: x + NOTE_PAD,
                    y: y + 2.0,
                    anchor: Anchor::Start,
                    markup: &rich(text),
                });
                drawer.ref_text(x + NOTE_PAD, y + 18.0, &refs, Anchor::Start, None);
                drawer.body.close_group();
                y += if refs.is_empty() { 38.0 } else { 50.0 };
            }
            Event::Frame {
                operator,
                guard,
                from,
                to,
            } => {
                drawer.frames.push(Frame {
                    operator,
                    guard,
                    from,
                    to,
                    top: y - 24.0,
                    elses: Vec::new(),
                    lo: f64::INFINITY,
                    hi: f64::NEG_INFINITY,
                });
                y += 30.0;
            }
            Event::Else { guard } => {
                if let Some(frame) = drawer.frames.last_mut() {
                    frame.elses.push((y - 22.0, guard));
                }
                y += 26.0;
            }
            Event::End => {
                if let Some(frame) = drawer.frames.pop() {
                    close_frame(&mut drawer, frame, &xs, y);
                }
                y += 26.0;
            }
        }
    }
    let height = y;
    let mut heads_canvas = Canvas::default();
    for head in &heads {
        used.insert(head.status);
        let x = xs[head.id];
        heads_canvas.raw(&format!(
            "<line class=\"ll\" x1=\"{}\" y1=\"58\" x2=\"{}\" y2=\"{}\"/>",
            n(x),
            n(x),
            n(height - 6.0)
        ));
        let box_w = boxes[head.id];
        let has_subtitle = !head.subtitle.is_empty();
        heads_canvas.open_group(&format!("bx {}", status_class(head.status)));
        heads_canvas.rect(
            "",
            x - box_w / 2.0,
            8.0,
            box_w,
            if has_subtitle { 50.0 } else { 40.0 },
            6.0,
        );
        heads_canvas.text(TextAt {
            class: "",
            x,
            y: if has_subtitle { 29.0 } else { 33.0 },
            anchor: Anchor::Middle,
            markup: &esc(head.title),
        });
        if has_subtitle {
            heads_canvas.text(TextAt {
                class: "m",
                x,
                y: 46.0,
                anchor: Anchor::Middle,
                markup: &esc(&head.subtitle),
            });
        }
        heads_canvas.close_group();
    }
    let mut canvas = drawer.body;
    canvas.prepend(heads_canvas);
    Laid {
        canvas,
        width: drawer.right_edge,
        height,
        statuses: used.into_iter().collect(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArrowKind {
    Found,
    Call,
    Return,
}

struct ArrowAt<'a> {
    x1: f64,
    x2: f64,
    y: f64,
    kind: ArrowKind,
    label: &'a str,
    refs: &'a [String],
    status: Status,
    key: bool,
    via: Option<&'a str>,
}

fn arrow(drawer: &mut Drawer<'_>, used: &mut IndexSet<Status>, at: ArrowAt<'_>) -> f64 {
    let ArrowAt {
        x1,
        x2,
        y,
        kind,
        label,
        refs,
        status,
        key,
        via,
    } = at;
    used.insert(status);
    let refs = ref_texts(refs);
    let mid = (x1 + x2) / 2.0;
    let end = if x2 > x1 { x2 - 6.0 } else { x2 + 6.0 };
    let returning = kind == ArrowKind::Return;
    let class = format!(
        "sm {}{}",
        status_class(status),
        if returning { " ret" } else { "" }
    );
    let (lx, anchor) = if kind == ArrowKind::Found {
        (x1 - 4.0, Anchor::Start)
    } else {
        (mid, Anchor::Middle)
    };
    drawer.label(lx, y - 8.0, label, status, anchor, key);
    drawer.body.raw(&format!(
        "<line class=\"{class}\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" marker-end=\"{}\"/>",
        n(x1),
        n(y),
        n(end),
        n(y),
        marker(status, returning)
    ));
    drawer.cover(x1.min(x2), x1.max(x2));
    let has_refs = drawer.ref_text(lx, y + 16.0, &refs, anchor, via);
    y + if has_refs { 54.0 } else { 42.0 }
}

fn close_frame(drawer: &mut Drawer<'_>, frame: Frame<'_>, xs: &IndexMap<String, f64>, y: f64) {
    let x0 = 2.0_f64.max((xs[frame.from] - MARGIN + 10.0).min(frame.lo - FRAME_PAD));
    let guard_w = rich_width(frame.guard, GUARD_SIZE, Weight::Regular);
    let x1 = frame
        .elses
        .iter()
        .map(|(_, guard)| x0 + 8.0 + rich_width(guard, GUARD_SIZE, Weight::Regular) + FRAME_PAD)
        .fold(
            (xs[frame.to] + MARGIN - 10.0)
                .max(frame.hi + FRAME_PAD)
                .max(x0 + 52.0 + guard_w + FRAME_PAD),
            f64::max,
        );
    drawer.cover(x0, x1);
    let bottom = y - 10.0;
    let mut under = Canvas::default();
    under.open_group("frm");
    under.rect("", x0, frame.top, x1 - x0, bottom - frame.top, 0.0);
    under.raw(&format!(
        "<path d=\"M{} {}h36l6-6v-13\"/>",
        n(x0),
        n(frame.top + 19.0)
    ));
    under.text(TextAt {
        class: "ft",
        x: x0 + 7.0,
        y: frame.top + 14.0,
        anchor: Anchor::Start,
        markup: &esc(frame.operator),
    });
    under.text(TextAt {
        class: "fgd",
        x: x0 + 52.0,
        y: frame.top + 14.0,
        anchor: Anchor::Start,
        markup: &rich(frame.guard),
    });
    for (else_y, guard) in &frame.elses {
        under.raw(&format!(
            "<line class=\"els\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
            n(x0),
            n(*else_y),
            n(x1),
            n(*else_y)
        ));
        under.text(TextAt {
            class: "fgd",
            x: x0 + 8.0,
            y: else_y + 15.0,
            anchor: Anchor::Start,
            markup: &rich(guard),
        });
    }
    under.close_group();
    drawer.body.prepend(under);
}
