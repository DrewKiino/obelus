use indexmap::{IndexMap, IndexSet};

use super::canvas::{Anchor, Canvas, TextAt};
use super::style::status_class;
use super::text::{Weight, esc, sans_width};
use crate::sequences::{Components, Status};

const BOX_HEIGHT: f64 = 52.0;
const BOX_PAD: f64 = 18.0;
const BOX_MIN_WIDTH: f64 = 140.0;
const BOX_GAP: f64 = 48.0;
const ROW_GAP: f64 = 72.0;
const NAME_SIZE: f64 = 12.5;
const COUNT_SIZE: f64 = 11.5;
const PAIR_OFFSET: f64 = 6.0;

pub(super) struct Laid {
    pub(super) canvas: Canvas,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) statuses: Vec<Status>,
}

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

fn count_line(changed: usize) -> String {
    match changed {
        0 => "no change".to_string(),
        1 => "1 changed function".to_string(),
        many => format!("{many} changed functions"),
    }
}

fn ranks(components: &Components) -> IndexMap<&str, usize> {
    let callees: IndexMap<&str, Vec<&str>> = components
        .boxes
        .iter()
        .map(|component| {
            let to = components
                .uses
                .iter()
                .filter(|uses| uses.from == component.folder)
                .map(|uses| uses.to.as_str())
                .collect();
            (component.folder.as_str(), to)
        })
        .collect();
    let mut forward: Vec<(&str, &str)> = Vec::new();
    let mut done: IndexSet<&str> = IndexSet::new();
    let mut open: IndexSet<&str> = IndexSet::new();
    fn visit<'a>(
        folder: &'a str,
        callees: &IndexMap<&'a str, Vec<&'a str>>,
        done: &mut IndexSet<&'a str>,
        open: &mut IndexSet<&'a str>,
        forward: &mut Vec<(&'a str, &'a str)>,
    ) {
        open.insert(folder);
        for &to in callees.get(folder).into_iter().flatten() {
            if open.contains(to) {
                continue;
            }
            forward.push((folder, to));
            if !done.contains(to) {
                visit(to, callees, done, open, forward);
            }
        }
        open.shift_remove(folder);
        done.insert(folder);
    }
    let called: IndexSet<&str> = components.uses.iter().map(|u| u.to.as_str()).collect();
    let starts = callees
        .keys()
        .filter(|folder| !called.contains(*folder))
        .chain(callees.keys());
    for &folder in starts {
        if !done.contains(folder) {
            visit(folder, &callees, &mut done, &mut open, &mut forward);
        }
    }
    let mut rank: IndexMap<&str, usize> = callees.keys().map(|folder| (*folder, 0)).collect();
    for _ in 0..callees.len() {
        let mut moved = false;
        for &(from, to) in &forward {
            let next = rank[from] + 1;
            if rank[to] < next {
                rank.insert(to, next);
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
    let rank = ranks(components);
    let rows = rank.values().max().map_or(0, |deepest| deepest + 1);
    let mut placed: IndexMap<&str, Placed> = IndexMap::new();
    let mut row_widths = vec![0.0_f64; rows];
    let width_of = |folder: &str, changed: usize| {
        let name = sans_width(folder, NAME_SIZE, Weight::SemiBold);
        let count = sans_width(&count_line(changed), COUNT_SIZE, Weight::Regular);
        (name.max(count) + 2.0 * BOX_PAD).max(BOX_MIN_WIDTH)
    };
    for component in &components.boxes {
        let row = rank[component.folder.as_str()];
        let width = width_of(&component.folder, component.changed);
        if row_widths[row] > 0.0 {
            row_widths[row] += BOX_GAP;
        }
        placed.insert(
            component.folder.as_str(),
            Placed {
                x: row_widths[row],
                y: row as f64 * (BOX_HEIGHT + ROW_GAP),
                width,
            },
        );
        row_widths[row] += width;
    }
    let width = row_widths.iter().copied().fold(0.0, f64::max);
    for (folder, place) in placed.iter_mut() {
        place.x += (width - row_widths[rank[folder]]) / 2.0;
    }
    let height = rows as f64 * (BOX_HEIGHT + ROW_GAP) - ROW_GAP;

    let mut canvas = Canvas::default();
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
        canvas.path(&format!("sm {class}"), &[start, end], class);
    }
    for component in &components.boxes {
        let place = &placed[component.folder.as_str()];
        statuses.insert(component.status);
        canvas.open_group(&format!("bx {}", status_class(component.status)));
        canvas.rect("", place.x, place.y, place.width, BOX_HEIGHT, 8.0);
        let (cx, cy) = place.center();
        canvas.text(TextAt {
            class: "",
            x: cx,
            y: cy - 3.0,
            anchor: Anchor::Middle,
            markup: &esc(&component.folder),
        });
        canvas.text(TextAt {
            class: "m",
            x: cx,
            y: cy + 13.0,
            anchor: Anchor::Middle,
            markup: &esc(&count_line(component.changed)),
        });
        canvas.close_group();
    }
    Some(Laid {
        canvas,
        width,
        height,
        statuses: statuses.into_iter().collect(),
    })
}
