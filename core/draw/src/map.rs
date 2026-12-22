use indexmap::{IndexMap, IndexSet};

use super::canvas::{Anchor, Arrow, Canvas, Label, Point, Rect};
use super::route::routes;
use super::rows::{CallCounts, rows};
use super::style::status_class;
use super::text::{Weight, esc, esc_attr, sans_width};
use uml::{Component, Components, Status, Uses};

const BOX_HEIGHT: f64 = 52.0;
const BOX_PAD: f64 = 18.0;
const BOX_MIN_WIDTH: f64 = 140.0;
const BOX_RADIUS: f64 = 8.0;
const BOX_GAP: f64 = 36.0;
const ROW_GAP: f64 = 56.0;
const WIDEST_ROW: f64 = 760.0;
const NAME_SIZE: f64 = 12.5;
const COUNT_SIZE: f64 = 11.5;
const FRAME_PAD: f64 = 20.0;
const FRAME_LABEL_BAND: f64 = 22.0;
const FRAME_LABEL_SIZE: f64 = 11.5;
const FRAME_RADIUS: f64 = 10.0;
const FRAME_TOP: f64 = FRAME_PAD + FRAME_LABEL_BAND;
const EDGE_ROOM: f64 = 2.0;
const FULL_TINT: f64 = 0.42;
const LEAST_STRENGTH: f64 = 0.4;
const UNCHANGED_STRENGTH: f64 = 0.25;
const NO_CHANGE: &str = "no change";
const RENAMED_ONLY: &str = "renamed";

pub(super) struct Laid {
    pub(super) canvas: Canvas,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) statuses: Vec<Status>,
}

struct Count {
    class: &'static str,
    text: String,
}

fn counts(component: &Component) -> Vec<Count> {
    let added = (component.added > 0).then(|| Count {
        class: "pa",
        text: format!("+{}", component.added),
    });
    let removed = (component.removed > 0).then(|| Count {
        class: "pr",
        text: format!("\u{2212}{}", component.removed),
    });
    added.into_iter().chain(removed).collect()
}

fn uncounted_text(component: &Component) -> &'static str {
    if component.status.is_change() {
        RENAMED_ONLY
    } else {
        NO_CHANGE
    }
}

fn joined_counts(component: &Component, shown: impl Fn(Count) -> String) -> String {
    let counts = counts(component);
    if counts.is_empty() {
        return uncounted_text(component).to_string();
    }
    counts.into_iter().map(shown).collect::<Vec<_>>().join(" ")
}

fn count_text(component: &Component) -> String {
    joined_counts(component, |count| count.text)
}

fn count_markup(component: &Component) -> String {
    joined_counts(component, |count| {
        format!("<tspan class=\"{}\">{}</tspan>", count.class, count.text)
    })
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
            .filter_map(|(name, folder)| folder.item(name))
            .collect()
    }

    fn item(&self, name: &str) -> Option<Item<'a>> {
        let own = self.own.map(|component| Item::Box {
            component,
            label: name.to_string(),
        });
        let mut items: Vec<Item<'a>> = own.into_iter().chain(self.items()).collect();
        if items.len() > 1 {
            return Some(Item::Frame {
                label: name.to_string(),
                items,
            });
        }
        let only = items.pop()?;
        Some(if self.own.is_some() {
            only
        } else {
            only.labelled_inside(name)
        })
    }
}

enum Item<'a> {
    Box {
        component: &'a Component,
        label: String,
    },
    Frame {
        label: String,
        items: Vec<Item<'a>>,
    },
}

impl<'a> Item<'a> {
    fn labelled_inside(self, holder: &str) -> Item<'a> {
        match self {
            Item::Box { component, label } => Item::Box {
                component,
                label: format!("{holder}/{label}"),
            },
            Item::Frame { label, items } => Item::Frame {
                label: format!("{holder}/{label}"),
                items,
            },
        }
    }

    fn folders(&self, into: &mut Vec<&'a str>) {
        match self {
            Item::Box { component, .. } => into.push(component.folder.as_str()),
            Item::Frame { items, .. } => items.iter().for_each(|item| item.folders(into)),
        }
    }
}

struct BoxAt<'a> {
    component: &'a Component,
    label: String,
    rect: Rect,
}

struct FrameAt {
    label: String,
    rect: Rect,
}

#[derive(Default)]
struct Block<'a> {
    width: f64,
    height: f64,
    boxes: Vec<BoxAt<'a>>,
    frames: Vec<FrameAt>,
}

impl<'a> Block<'a> {
    fn absorb(&mut self, inner: Block<'a>, dx: f64, dy: f64) {
        self.boxes.extend(inner.boxes.into_iter().map(|placed| {
            let rect = placed.rect.shifted(dx, dy);
            BoxAt { rect, ..placed }
        }));
        self.frames.extend(inner.frames.into_iter().map(|frame| {
            let rect = frame.rect.shifted(dx, dy);
            FrameAt { rect, ..frame }
        }));
    }
}

fn block<'a>(item: Item<'a>, uses: &[Uses]) -> Block<'a> {
    match item {
        Item::Box { component, label } => {
            let width = box_width(&label, component);
            let rect = Rect {
                width,
                height: BOX_HEIGHT,
                ..Rect::default()
            };
            Block {
                width,
                height: BOX_HEIGHT,
                boxes: vec![BoxAt {
                    component,
                    label,
                    rect,
                }],
                frames: Vec::new(),
            }
        }
        Item::Frame { label, items } => {
            let inner = arranged(items, uses);
            let content = inner
                .width
                .max(sans_width(&label, FRAME_LABEL_SIZE, Weight::Bold));
            let rect = Rect {
                width: content + 2.0 * FRAME_PAD,
                height: FRAME_TOP + inner.height + FRAME_PAD,
                ..Rect::default()
            };
            let mut framed = Block {
                width: rect.width,
                height: rect.height,
                boxes: Vec::new(),
                frames: vec![FrameAt { label, rect }],
            };
            let dx = FRAME_PAD + (content - inner.width) / 2.0;
            framed.absorb(inner, dx, FRAME_TOP);
            framed
        }
    }
}

fn calls_between(items: &[Item<'_>], uses: &[Uses]) -> CallCounts {
    let mut holder: IndexMap<&str, usize> = IndexMap::new();
    for (index, item) in items.iter().enumerate() {
        let mut folders = Vec::new();
        item.folders(&mut folders);
        holder.extend(folders.into_iter().map(|folder| (folder, index)));
    }
    let mut calls = CallCounts::new();
    for uses in uses {
        let (Some(&from), Some(&to)) =
            (holder.get(uses.from.as_str()), holder.get(uses.to.as_str()))
        else {
            continue;
        };
        if from != to {
            *calls.entry((from, to)).or_default() += uses.calls;
        }
    }
    calls
}

fn wrapped(row: Vec<usize>, blocks: &[Option<Block<'_>>]) -> Vec<Vec<usize>> {
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut width = f64::INFINITY;
    for index in row {
        let own = blocks[index].as_ref().map_or(0.0, |block| block.width);
        width += BOX_GAP + own;
        if width > WIDEST_ROW {
            lines.push(Vec::new());
            width = own;
        }
        if let Some(line) = lines.last_mut() {
            line.push(index);
        }
    }
    lines
}

fn arranged<'a>(items: Vec<Item<'a>>, uses: &[Uses]) -> Block<'a> {
    let calls = calls_between(&items, uses);
    let count = items.len();
    let mut blocks: Vec<Option<Block<'a>>> = items
        .into_iter()
        .map(|item| Some(block(item, uses)))
        .collect();
    let lines: Vec<Vec<Block<'a>>> = rows(count, &calls)
        .into_iter()
        .flat_map(|row| wrapped(row, &blocks))
        .collect::<Vec<_>>()
        .into_iter()
        .map(|line| {
            line.into_iter()
                .filter_map(|index| blocks[index].take())
                .collect()
        })
        .collect();
    let width_of = |line: &[Block<'a>]| {
        let boxes: f64 = line.iter().map(|block| block.width).sum();
        boxes + BOX_GAP * line.len().saturating_sub(1) as f64
    };
    let mut whole = Block {
        width: lines.iter().map(|line| width_of(line)).fold(0.0, f64::max),
        ..Block::default()
    };
    let mut y = 0.0;
    for line in lines {
        let mut x = (whole.width - width_of(&line)) / 2.0;
        let tallest = line.iter().map(|block| block.height).fold(0.0, f64::max);
        for placed in line {
            let width = placed.width;
            whole.absorb(placed, x, y);
            x += width + BOX_GAP;
        }
        y += tallest + ROW_GAP;
    }
    whole.height = (y - ROW_GAP).max(0.0);
    whole
}

struct RoutedUse<'a> {
    uses: &'a Uses,
    points: Vec<Point>,
}

fn routed_uses<'a>(boxes: &[BoxAt<'_>], uses: &'a [Uses]) -> Vec<RoutedUse<'a>> {
    let place: IndexMap<&str, usize> = boxes
        .iter()
        .enumerate()
        .map(|(index, placed)| (placed.component.folder.as_str(), index))
        .collect();
    let drawn: Vec<(&Uses, (usize, usize))> = uses
        .iter()
        .filter_map(|uses| {
            let from = *place.get(uses.from.as_str())?;
            let to = *place.get(uses.to.as_str())?;
            (from != to).then_some((uses, (from, to)))
        })
        .collect();
    let rects: Vec<Rect> = boxes.iter().map(|placed| placed.rect).collect();
    let ends: Vec<(usize, usize)> = drawn.iter().map(|(_, ends)| *ends).collect();
    drawn
        .into_iter()
        .zip(routes(&rects, &ends))
        .map(|((uses, _), points)| RoutedUse { uses, points })
        .collect()
}

fn shifted_inside<'a>(laid: Block<'a>, routed: &mut [RoutedUse<'_>]) -> Block<'a> {
    let points = || routed.iter().flat_map(|routed| &routed.points);
    let left = points()
        .map(|point| point.x - EDGE_ROOM)
        .fold(0.0, f64::min);
    let top = points()
        .map(|point| point.y - EDGE_ROOM)
        .fold(0.0, f64::min);
    let right = points()
        .map(|point| point.x + EDGE_ROOM)
        .fold(laid.width, f64::max);
    let bottom = points()
        .map(|point| point.y + EDGE_ROOM)
        .fold(laid.height, f64::max);
    let mut whole = Block {
        width: right - left,
        height: bottom - top,
        ..Block::default()
    };
    whole.absorb(laid, -left, -top);
    for point in routed.iter_mut().flat_map(|routed| &mut routed.points) {
        point.x -= left;
        point.y -= top;
    }
    whole
}

fn draw_box(canvas: &mut Canvas, placed: &BoxAt<'_>, most_lines: usize) {
    let component = placed.component;
    canvas.open_tagged_group(
        &format!("bx {}", status_class(component.status)),
        &esc_attr(&component.folder),
    );
    canvas.rect(&placed.rect, BOX_RADIUS);
    canvas.tint(
        &placed.rect,
        BOX_RADIUS,
        FULL_TINT * tint_strength(component.lines, most_lines),
    );
    let Point { x, y } = placed.rect.center();
    canvas.label(Label {
        class: "",
        at: Point { x, y: y - 3.0 },
        anchor: Anchor::Middle,
        markup: &esc(&placed.label),
    });
    canvas.label(Label {
        class: "m",
        at: Point { x, y: y + 13.0 },
        anchor: Anchor::Middle,
        markup: &count_markup(component),
    });
    canvas.close_group();
}

pub(super) fn layout(components: &Components) -> Option<Laid> {
    if components.boxes.is_empty() {
        return None;
    }
    let laid = arranged(Folder::of(components).items(), &components.uses);
    let mut routed = routed_uses(&laid.boxes, &components.uses);
    let laid = shifted_inside(laid, &mut routed);

    let mut canvas = Canvas::default();
    canvas.open_group("cf");
    for frame in &laid.frames {
        canvas.rect(&frame.rect, FRAME_RADIUS);
    }
    canvas.close_group();
    for RoutedUse { uses, points } in &routed {
        canvas.arrow(&Arrow {
            status_class: status_class(uses.status),
            points,
            from: &esc_attr(&uses.from),
            to: &esc_attr(&uses.to),
        });
    }
    canvas.open_group("cf");
    for frame in &laid.frames {
        canvas.label(Label {
            class: "",
            at: Point {
                x: frame.rect.x + FRAME_PAD,
                y: frame.rect.y + FRAME_PAD + 2.0,
            },
            anchor: Anchor::Start,
            markup: &esc(&frame.label),
        });
    }
    canvas.close_group();
    let most_lines = laid
        .boxes
        .iter()
        .map(|placed| placed.component.lines)
        .max()
        .unwrap_or(0);
    for placed in &laid.boxes {
        draw_box(&mut canvas, placed, most_lines);
    }
    let statuses: IndexSet<Status> = routed
        .iter()
        .map(|routed| routed.uses.status)
        .chain(laid.boxes.iter().map(|placed| placed.component.status))
        .collect();
    Some(Laid {
        canvas,
        width: laid.width,
        height: laid.height,
        statuses: statuses.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::{Folder, arranged};
    use uml::{Component, Components, Status, Uses};

    fn components(folders: &[&str], calls: &[(&str, &str)]) -> Components {
        Components {
            boxes: folders
                .iter()
                .map(|folder| Component {
                    folder: folder.to_string(),
                    status: Status::Changed,
                    ..Component::default()
                })
                .collect(),
            uses: calls
                .iter()
                .map(|(from, to)| Uses {
                    from: from.to_string(),
                    to: to.to_string(),
                    status: Status::New,
                    calls: 1,
                })
                .collect(),
        }
    }

    #[test]
    fn a_frame_around_one_folder_becomes_part_of_its_label() {
        let components = components(&["App/Core/Data", "App/Feature/Home/View"], &[]);
        let laid = arranged(Folder::of(&components).items(), &components.uses);
        let labels: Vec<&str> = laid
            .boxes
            .iter()
            .map(|placed| placed.label.as_str())
            .collect();
        assert_eq!(labels, ["Core/Data", "Feature/Home/View"]);
        assert_eq!(laid.frames.len(), 1);
        assert_eq!(laid.frames[0].label, "App");
    }

    #[test]
    fn a_folder_with_its_own_code_and_a_folder_inside_keeps_its_frame() {
        let components = components(&["App/Home", "App/Home/View"], &[]);
        let laid = arranged(Folder::of(&components).items(), &components.uses);
        let labels: Vec<&str> = laid
            .boxes
            .iter()
            .map(|placed| placed.label.as_str())
            .collect();
        assert_eq!(labels, ["Home", "View"]);
        assert_eq!(laid.frames[0].label, "App/Home");
    }

    #[test]
    fn boxes_do_not_overlap() {
        let folders: Vec<String> = (0..24)
            .map(|at| format!("App/{}/Folder{at}", ["Core", "Feature", "Service"][at % 3]))
            .collect();
        let folders: Vec<&str> = folders.iter().map(String::as_str).collect();
        let calls: Vec<(&str, &str)> = (0..24)
            .map(|at| (folders[at], folders[(at * 5 + 7) % 24]))
            .collect();
        let components = components(&folders, &calls);
        let laid = arranged(Folder::of(&components).items(), &components.uses);
        for (at, a) in laid.boxes.iter().enumerate() {
            for b in &laid.boxes[at + 1..] {
                let apart = a.rect.right() <= b.rect.x
                    || b.rect.right() <= a.rect.x
                    || a.rect.bottom() <= b.rect.y
                    || b.rect.bottom() <= a.rect.y;
                assert!(apart, "{} and {} overlap", a.label, b.label);
            }
        }
    }
}
