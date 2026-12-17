#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Anchor {
    Start,
    Middle,
    End,
}

impl Anchor {
    fn css(self) -> &'static str {
        match self {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        }
    }

    pub(super) fn span(self, x: f64, width: f64) -> (f64, f64) {
        let left = match self {
            Anchor::Start => x,
            Anchor::Middle => x - width / 2.0,
            Anchor::End => x - width,
        };
        (left, left + width)
    }
}

pub(super) fn n(value: f64) -> String {
    format!("{value:.0}")
}

#[derive(Default)]
pub(super) struct Canvas {
    pub(super) markup: String,
}

pub(super) struct TextAt<'a> {
    pub(super) class: &'a str,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) anchor: Anchor,
    pub(super) markup: &'a str,
}

impl Canvas {
    pub(super) fn raw(&mut self, markup: &str) {
        self.markup.push_str(markup);
    }

    pub(super) fn open_group(&mut self, class: &str) {
        self.markup.push_str(&format!("<g class=\"{class}\">"));
    }

    pub(super) fn open_tagged_group(&mut self, class: &str, folder: &str) {
        self.markup
            .push_str(&format!("<g class=\"{class}\" data-folder=\"{folder}\">"));
    }

    pub(super) fn close_group(&mut self) {
        self.markup.push_str("</g>");
    }

    pub(super) fn text(&mut self, text: TextAt<'_>) {
        let class = if text.class.is_empty() {
            String::new()
        } else {
            format!(" class=\"{}\"", text.class)
        };
        self.markup.push_str(&format!(
            "<text{class} x=\"{}\" y=\"{}\" text-anchor=\"{}\">{}</text>",
            n(text.x),
            n(text.y),
            text.anchor.css(),
            text.markup
        ));
    }

    pub(super) fn rect(&mut self, class: &str, x: f64, y: f64, width: f64, height: f64, rx: f64) {
        let class = if class.is_empty() {
            String::new()
        } else {
            format!(" class=\"{class}\"")
        };
        self.markup.push_str(&format!(
            "<rect{class} x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\"/>",
            n(x),
            n(y),
            n(width),
            n(height),
            n(rx)
        ));
    }

    pub(super) fn tint(
        &mut self,
        x: f64,
        y: f64,
        (width, height, rx): (f64, f64, f64),
        strength: f64,
    ) {
        self.markup.push_str(&format!(
            "<rect class=\"tn\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" style=\"fill-opacity:{:.3};stroke:none\"/>",
            n(x),
            n(y),
            n(width),
            n(height),
            n(rx),
            strength
        ));
    }

    pub(super) fn path(&mut self, class: &str, points: &[(f64, f64)], marker: &str) {
        let Some(d) = path_data(points) else {
            return;
        };
        self.markup.push_str(&format!(
            "<path class=\"{class}\" d=\"{d}\" marker-end=\"url(#{marker})\"/>"
        ));
    }

    pub(super) fn tagged_path(
        &mut self,
        class: &str,
        points: &[(f64, f64)],
        marker: &str,
        (from, to): (&str, &str),
    ) {
        let Some(d) = path_data(points) else {
            return;
        };
        self.markup.push_str(&format!(
            "<path class=\"{class}\" d=\"{d}\" marker-end=\"url(#{marker})\" data-from=\"{from}\" data-to=\"{to}\"/>"
        ));
    }

    pub(super) fn prepend(&mut self, under: Canvas) {
        self.markup.insert_str(0, &under.markup);
    }
}

fn path_data(points: &[(f64, f64)]) -> Option<String> {
    let &(x0, y0) = points.first()?;
    let mut d = format!("M{} {}", n(x0), n(y0));
    for pair in points.windows(2) {
        let ((x1, y1), (x2, y2)) = (pair[0], pair[1]);
        if n(x1) == n(x2) {
            d.push_str(&format!("V{}", n(y2)));
        } else if n(y1) == n(y2) {
            d.push_str(&format!("H{}", n(x2)));
        } else {
            d.push_str(&format!("L{} {}", n(x2), n(y2)));
        }
    }
    Some(d)
}
