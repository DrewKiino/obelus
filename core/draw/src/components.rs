use std::collections::HashMap;

use indexmap::{IndexMap, IndexSet};

use super::canvas::{Anchor, Canvas, TextAt};
use super::style::status_class;
use super::text::{Weight, esc, esc_attr, sans_width};
use uml::sequences::{Component, Components, Status, Uses};

const BOX_HEIGHT: f64 = 52.0;
const BOX_PAD: f64 = 18.0;
const BOX_MIN_WIDTH: f64 = 140.0;
const BOX_GAP: f64 = 32.0;
const ROW_GAP: f64 = 56.0;
const NAME_SIZE: f64 = 12.5;
const COUNT_SIZE: f64 = 11.5;
const PAIR_OFFSET: f64 = 6.0;
const FRAME_PAD: f64 = 16.0;
const FRAME_LABEL_BAND: f64 = 22.0;
const FRAME_LABEL_SIZE: f64 = 11.5;
const FRAME_RADIUS: f64 = 10.0;
const FRAME_TOP: f64 = FRAME_PAD + FRAME_LABEL_BAND;
const FULL_TINT: f64 = 0.42;
const LEAST_STRENGTH: f64 = 0.4;
const UNCHANGED_STRENGTH: f64 = 0.25;

pub(super) struct Laid {
    pub(super) canvas: Canvas,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) statuses: Vec<Status>,
}

#[derive(Clone, Copy)]
struct Placed {
    x: f64,
    y: f64,
    width: f64,
}

impl Placed {
    fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + BOX_HEIGHT / 2.0)
    }

    fn border_toward(&self, toward: (f64, f64)) -> (f64, f64) {
        let (cx, cy) = self.center();
        let (dx, dy) = (toward.0 - cx, toward.1 - cy);
        if dx == 0.0 && dy == 0.0 {
            return (cx, cy);
        }
        let half_w = self.width / 2.0;
        let half_h = BOX_HEIGHT / 2.0;
        let scale = (half_w / dx.abs()).min(half_h / dy.abs());
        (cx + dx * scale, cy + dy * scale)
    }
}

const NO_CHANGE: &str = "no change";

fn count_parts(component: &Component) -> Vec<(&'static str, String)> {
    let added = (component.added > 0).then(|| ("pa", format!("+{}", component.added)));
    let removed = (component.removed > 0).then(|| ("pr", format!("\u{2212}{}", component.removed)));
    added.into_iter().chain(removed).collect()
}

fn count_text(component: &Component) -> String {
    let parts = count_parts(component);
    if parts.is_empty() {
        return NO_CHANGE.to_string();
    }
    parts
        .into_iter()
        .map(|(_, text)| text)
        .collect::<Vec<_>>()
        .join(" ")
}

fn count_markup(component: &Component) -> String {
    let parts = count_parts(component);
    if parts.is_empty() {
        return esc(NO_CHANGE);
    }
    parts
        .into_iter()
        .map(|(class, text)| format!("<tspan class=\"{class}\">{}</tspan>", esc(&text)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn tint_strength(lines: usize, most_lines: usize) -> f64 {
    if lines == 0 || most_lines == 0 {
        return UNCHANGED_STRENGTH;
    }
    let share = (lines as f64 / most_lines as f64).sqrt();
    LEAST_STRENGTH + (1.0 - LEAST_STRENGTH) * share
}

fn box_width(label: &str, component: &Component) -> f64 {
    let name = sans_width(label, NAME_SIZE, Weight::SemiBold);
    let count = sans_width(&count_text(component), COUNT_SIZE, Weight::Regular);
    (name.max(count) + 2.0 * BOX_PAD).max(BOX_MIN_WIDTH)
}

#[derive(Default)]
struct Folder<'a> {
    own: Option<&'a Component>,
    inside: IndexMap<&'a str, Folder<'a>>,
}

impl<'a> Folder<'a> {
    fn of(components: &'a Components) -> Self {
        let mut root = Folder::default();
        for component in &components.boxes {
            let segments: Vec<&str> = component.folder.split('/').collect();
            root.insert(&segments, component);
        }
        root
    }

    fn insert(&mut self, segments: &[&'a str], component: &'a Component) {
        match segments.split_first() {
            None => self.own = Some(component),
            Some((first, rest)) => self
                .inside
                .entry(*first)
                .or_default()
                .insert(rest, component),
        }
    }

    fn items(&self) -> Vec<Item<'a>> {
        self.inside
            .iter()
            .filter_map(|(&name, folder)| {
                if folder.inside.is_empty() {
                    return folder.own.map(|component| Item::Box {
                        component,
                        label: name,
                    });
                }
                let own = folder.own.map(|component| Item::Box {
                    component,
                    label: name,
                });
                Some(Item::Frame {
                    label: name,
                    items: own.into_iter().chain(folder.items()).collect(),
                })
            })
            .collect()
    }
}

enum Item<'a> {
    Box {
        component: &'a Component,
        label: &'a str,
    },
    Frame {
        label: &'a str,
        items: Vec<Item<'a>>,
    },
}

impl<'a> Item<'a> {
    fn folders(&self, into: &mut Vec<&'a str>) {
        match self {
            Item::Box { component, .. } => into.push(component.folder.as_str()),
            Item::Frame { items, .. } => items.iter().for_each(|item| item.folders(into)),
        }
    }
}

struct FrameAt<'a> {
    label: &'a str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Default)]
struct Block<'a> {
    width: f64,
    height: f64,
    boxes: Vec<(&'a Component, &'a str, Placed)>,
    frames: Vec<FrameAt<'a>>,
}

impl<'a> Block<'a> {
    fn absorb(&mut self, inner: Block<'a>, dx: f64, dy: f64) {
        self.boxes
            .extend(inner.boxes.into_iter().map(|(component, label, place)| {
                let moved = Placed {
                    x: place.x + dx,
                    y: place.y + dy,
                    width: place.width,
                };
                (component, label, moved)
            }));
        self.frames
            .extend(inner.frames.into_iter().map(|frame| FrameAt {
                x: frame.x + dx,
                y: frame.y + dy,
                ..frame
            }));
    }
}

fn block<'a>(item: &Item<'a>, uses: &[Uses]) -> Block<'a> {
    match item {
        Item::Box { component, label } => {
            let width = box_width(label, component);
            Block {
                width,
                height: BOX_HEIGHT,
                boxes: vec![(
                    component,
                    label,
                    Placed {
                        x: 0.0,
                        y: 0.0,
                        width,
                    },
                )],
                frames: Vec::new(),
            }
        }
        Item::Frame { label, items } => {
            let inner = arranged(items, uses);
            let content = inner
                .width
                .max(sans_width(label, FRAME_LABEL_SIZE, Weight::Bold));
            let width = content + 2.0 * FRAME_PAD;
            let height = FRAME_TOP + inner.height + FRAME_PAD;
            let mut framed = Block {
                width,
                height,
                boxes: Vec::new(),
                frames: vec![FrameAt {
                    label,
                    x: 0.0,
                    y: 0.0,
                    width,
                    height,
                }],
            };
            let dx = FRAME_PAD + (content - inner.width) / 2.0;
            framed.absorb(inner, dx, FRAME_TOP);
            framed
        }
    }
}

fn arranged<'a>(items: &[Item<'a>], uses: &[Uses]) -> Block<'a> {
    let blocks: Vec<Block<'a>> = items.iter().map(|item| block(item, uses)).collect();
    let mut holder: HashMap<&str, usize> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        let mut folders = Vec::new();
        item.folders(&mut folders);
        holder.extend(folders.into_iter().map(|folder| (folder, index)));
    }
    let edges: IndexSet<(usize, usize)> = uses
        .iter()
        .filter_map(|uses| {
            let from = *holder.get(uses.from.as_str())?;
            let to = *holder.get(uses.to.as_str())?;
            (from != to).then_some((from, to))
        })
        .collect();
    let rank = ranks(blocks.len(), &edges);
    let rows = rank.iter().max().map_or(0, |deepest| deepest + 1);
    let mut row_widths = vec![0.0_f64; rows];
    let mut row_heights = vec![0.0_f64; rows];
    let mut row_x: Vec<f64> = Vec::with_capacity(blocks.len());
    for (index, placed) in blocks.iter().enumerate() {
        let row = rank[index];
        if row_widths[row] > 0.0 {
            row_widths[row] += BOX_GAP;
        }
        row_x.push(row_widths[row]);
        row_widths[row] += placed.width;
        row_heights[row] = row_heights[row].max(placed.height);
    }
    let width = row_widths.iter().copied().fold(0.0, f64::max);
    let mut row_y = Vec::with_capacity(rows);
    let mut height = 0.0_f64;
    for (row, row_height) in row_heights.iter().enumerate() {
        if row > 0 {
            height += ROW_GAP;
        }
        row_y.push(height);
        height += row_height;
    }
    let mut whole = Block {
        width,
        height,
        ..Block::default()
    };
    for (index, placed) in blocks.into_iter().enumerate() {
        let row = rank[index];
        let dx = row_x[index] + (width - row_widths[row]) / 2.0;
        whole.absorb(placed, dx, row_y[row]);
    }
    whole
}

fn ranks(count: usize, edges: &IndexSet<(usize, usize)>) -> Vec<usize> {
    let mut callees: Vec<Vec<usize>> = vec![Vec::new(); count];
    for &(from, to) in edges {
        callees[from].push(to);
    }
    fn visit(
        node: usize,
        callees: &[Vec<usize>],
        done: &mut [bool],
        open: &mut [bool],
        forward: &mut Vec<(usize, usize)>,
    ) {
        open[node] = true;
        for &to in &callees[node] {
            if open[to] {
                continue;
            }
            forward.push((node, to));
            if !done[to] {
                visit(to, callees, done, open, forward);
            }
        }
        open[node] = false;
        done[node] = true;
    }
    let mut called = vec![false; count];
    for &(_, to) in edges {
        called[to] = true;
    }
    let mut forward: Vec<(usize, usize)> = Vec::new();
    let mut done = vec![false; count];
    let mut open = vec![false; count];
    let starts = (0..count).filter(|&node| !called[node]).chain(0..count);
    for node in starts {
        if !done[node] {
            visit(node, &callees, &mut done, &mut open, &mut forward);
        }
    }
    let mut rank = vec![0; count];
    for _ in 0..count {
        let mut moved = false;
        for &(from, to) in &forward {
            if rank[to] < rank[from] + 1 {
                rank[to] = rank[from] + 1;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    rank
}

pub(super) fn layout(components: &Components) -> Option<Laid> {
    if components.boxes.is_empty() {
        return None;
    }
    let root = Folder::of(components);
    let laid = arranged(&root.items(), &components.uses);
    let placed: IndexMap<&str, Placed> = laid
        .boxes
        .iter()
        .map(|(component, _, place)| (component.folder.as_str(), *place))
        .collect();

    let mut canvas = Canvas::default();
    for frame in &laid.frames {
        canvas.open_group("cf");
        canvas.rect(
            "",
            frame.x,
            frame.y,
            frame.width,
            frame.height,
            FRAME_RADIUS,
        );
        canvas.close_group();
    }
    let mut statuses: IndexSet<Status> = IndexSet::new();
    let pairs: IndexSet<(&str, &str)> = components
        .uses
        .iter()
        .map(|uses| (uses.from.as_str(), uses.to.as_str()))
        .collect();
    for uses in &components.uses {
        let (Some(from), Some(to)) = (placed.get(uses.from.as_str()), placed.get(uses.to.as_str()))
        else {
            continue;
        };
        statuses.insert(uses.status);
        let (fx, fy) = from.center();
        let (tx, ty) = to.center();
        let (ox, oy) = if pairs.contains(&(uses.to.as_str(), uses.from.as_str())) {
            let length = ((tx - fx).powi(2) + (ty - fy).powi(2)).sqrt().max(1.0);
            (
                -(ty - fy) / length * PAIR_OFFSET,
                (tx - fx) / length * PAIR_OFFSET,
            )
        } else {
            (0.0, 0.0)
        };
        let start = from.border_toward((tx + ox, ty + oy));
        let end = to.border_toward((fx + ox, fy + oy));
        let start = (start.0 + ox, start.1 + oy);
        let end = (end.0 + ox, end.1 + oy);
        let class = status_class(uses.status);
        canvas.tagged_path(
            &format!("sm {class}"),
            &[start, end],
            class,
            (&esc_attr(&uses.from), &esc_attr(&uses.to)),
        );
    }
    canvas.open_group("cf");
    for frame in &laid.frames {
        canvas.text(TextAt {
            class: "",
            x: frame.x + FRAME_PAD,
            y: frame.y + FRAME_PAD + 2.0,
            anchor: Anchor::Start,
            markup: &esc(frame.label),
        });
    }
    canvas.close_group();
    let most_lines = laid
        .boxes
        .iter()
        .map(|(component, _, _)| component.lines)
        .max()
        .unwrap_or(0);
    for (component, label, place) in &laid.boxes {
        statuses.insert(component.status);
        canvas.open_tagged_group(
            &format!("bx {}", status_class(component.status)),
            &esc_attr(&component.folder),
        );
        canvas.rect("", place.x, place.y, place.width, BOX_HEIGHT, 8.0);
        canvas.tint(
            place.x,
            place.y,
            (place.width, BOX_HEIGHT, 8.0),
            FULL_TINT * tint_strength(component.lines, most_lines),
        );
        let (cx, cy) = place.center();
        canvas.text(TextAt {
            class: "",
            x: cx,
            y: cy - 3.0,
            anchor: Anchor::Middle,
            markup: &esc(label),
        });
        canvas.text(TextAt {
            class: "m",
            x: cx,
            y: cy + 13.0,
            anchor: Anchor::Middle,
            markup: &count_markup(component),
        });
        canvas.close_group();
    }
    Some(Laid {
        canvas,
        width: laid.width,
        height: laid.height,
        statuses: statuses.into_iter().collect(),
    })
}
