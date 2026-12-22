#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Anchor {
    Start,
    Middle,
}

impl Anchor {
    fn css(self) -> &'static str {
        match self {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Point {
    pub(super) x: f64,
    pub(super) y: f64,
}

impl Point {
    pub(super) fn distance(self, other: Point) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    fn toward(self, other: Point, length: f64) -> Point {
        let share = length / self.distance(other).max(1.0);
        Point {
            x: self.x + (other.x - self.x) * share,
            y: self.y + (other.y - self.y) * share,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Rect {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) width: f64,
    pub(super) height: f64,
}

impl Rect {
    pub(super) fn right(&self) -> f64 {
        self.x + self.width
    }

    pub(super) fn bottom(&self) -> f64 {
        self.y + self.height
    }

    pub(super) fn center(&self) -> Point {
        Point {
            x: self.x + self.width / 2.0,
            y: self.y + self.height / 2.0,
        }
    }

    pub(super) fn grown(&self, by: f64) -> Rect {
        Rect {
            x: self.x - by,
            y: self.y - by,
            width: self.width + 2.0 * by,
            height: self.height + 2.0 * by,
        }
    }

    pub(super) fn shifted(&self, dx: f64, dy: f64) -> Rect {
        Rect {
            x: self.x + dx,
            y: self.y + dy,
            ..*self
        }
    }
}

pub(super) struct Label<'a> {
    pub(super) class: &'a str,
    pub(super) at: Point,
    pub(super) anchor: Anchor,
    pub(super) markup: &'a str,
}

pub(super) struct Arrow<'a> {
    pub(super) status_class: &'a str,
    pub(super) points: &'a [Point],
    pub(super) from: &'a str,
    pub(super) to: &'a str,
}

#[derive(Default)]
pub(super) struct Canvas {
    pub(super) markup: String,
}

const BEND_RADIUS: f64 = 9.0;

impl Canvas {
    pub(super) fn raw(&mut self, markup: &str) {
        self.markup.push_str(markup);
    }

    pub(super) fn open_group(&mut self, class: &str) {
        self.raw(&format!("<g class=\"{class}\">"));
    }

    pub(super) fn open_tagged_group(&mut self, class: &str, folder: &str) {
        self.raw(&format!("<g class=\"{class}\" data-folder=\"{folder}\">"));
    }

    pub(super) fn close_group(&mut self) {
        self.raw("</g>");
    }

    pub(super) fn label(&mut self, label: Label<'_>) {
        let class = if label.class.is_empty() {
            String::new()
        } else {
            format!(" class=\"{}\"", label.class)
        };
        self.raw(&format!(
            "<text{class} x=\"{:.0}\" y=\"{:.0}\" text-anchor=\"{}\">{}</text>",
            label.at.x,
            label.at.y,
            label.anchor.css(),
            label.markup
        ));
    }

    pub(super) fn rect(&mut self, rect: &Rect, radius: f64) {
        self.raw(&format!("<rect {}/>", rect_attributes(rect, radius)));
    }

    pub(super) fn tint(&mut self, rect: &Rect, radius: f64, strength: f64) {
        self.raw(&format!(
            "<rect class=\"tn\" {} style=\"fill-opacity:{strength:.3};stroke:none\"/>",
            rect_attributes(rect, radius)
        ));
    }

    pub(super) fn arrow(&mut self, arrow: &Arrow<'_>) {
        self.raw(&format!(
            "<path class=\"sm {0}\" d=\"{1}\" marker-end=\"url(#{0})\" data-from=\"{2}\" data-to=\"{3}\"/>",
            arrow.status_class,
            path_data(arrow.points),
            arrow.from,
            arrow.to
        ));
    }
}

fn rect_attributes(rect: &Rect, radius: f64) -> String {
    format!(
        "x=\"{:.0}\" y=\"{:.0}\" width=\"{:.0}\" height=\"{:.0}\" rx=\"{radius:.0}\"",
        rect.x, rect.y, rect.width, rect.height
    )
}

fn path_data(points: &[Point]) -> String {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return String::new();
    };
    let mut data = format!("M{:.1} {:.1}", first.x, first.y);
    for corner in points.windows(3) {
        let [before, bend, after] = [corner[0], corner[1], corner[2]];
        let radius = BEND_RADIUS
            .min(before.distance(bend) / 2.0)
            .min(bend.distance(after) / 2.0);
        let entered = bend.toward(before, radius);
        let left = bend.toward(after, radius);
        data.push_str(&format!(
            "L{:.1} {:.1}Q{:.1} {:.1} {:.1} {:.1}",
            entered.x, entered.y, bend.x, bend.y, left.x, left.y
        ));
    }
    data.push_str(&format!("L{:.1} {:.1}", last.x, last.y));
    data
}
