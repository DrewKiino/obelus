use std::sync::LazyLock;

use super::palette::{CHANGED, NEW, REMOVED, on_white};
use uml::Status;

pub(super) const BACKGROUND: &str = "#FFFFFF";
const MUTE: &str = "#5D646C";
const MOVED: &str = "#48687D";
const BOX_FILL_SHARE: f64 = 0.05;

pub(super) static LIGHT_THEME_CSS: LazyLock<String> = LazyLock::new(|| {
    LIGHT_THEME_TEMPLATE
        .replace("@new-fill", &on_white(NEW, BOX_FILL_SHARE))
        .replace("@chg-fill", &on_white(CHANGED, BOX_FILL_SHARE))
        .replace("@new", NEW)
        .replace("@chg", CHANGED)
        .replace("@del", REMOVED)
        .replace("@mov", MOVED)
        .replace("@mute", MUTE)
});

const LIGHT_THEME_TEMPLATE: &str = concat!(
    "svg{font-family:Geist,system-ui,sans-serif}",
    ".pt{font-size:15px;font-weight:700;fill:#11171D}",
    ".cf rect{fill:#11171D;fill-opacity:0.03;stroke:#C9CDD2;stroke-width:1;stroke-dasharray:5 4}",
    ".cf text{font-size:11.5px;font-weight:700;fill:@mute;paint-order:stroke;stroke:#FFFFFF;stroke-width:4px;stroke-linejoin:round}",
    ".bx rect{stroke-width:1.2}",
    ".bx text{font-size:12.5px;font-weight:600;fill:#11171D;text-anchor:middle}",
    ".bx text.m{font-size:11.5px;font-weight:400;fill:@mute}",
    ".bx text.m .pa{font-weight:600;fill:@new}.bx text.m .pr{font-weight:600;fill:@del}",
    ".bx.new rect{fill:@new-fill;stroke:@new}",
    ".bx.chg rect{fill:@chg-fill;stroke:@chg}",
    ".bx.mov rect{fill:#DFECF4;stroke:@mov}",
    ".bx.del rect{fill:#FFFFFF;stroke:@del}",
    ".bx.same rect{fill:#EEF0F3;stroke:#E1E3E6}",
    ".bx.new rect.tn{fill:@new}.bx.chg rect.tn{fill:@chg}.bx.mov rect.tn{fill:@mov}",
    ".bx.del rect.tn{fill:@del}.bx.same rect.tn{fill:@mute}",
    ".sm{stroke-width:1.6;fill:none}",
    ".sm.new{stroke:@new}.sm.chg{stroke:@chg}.sm.mov{stroke:@mov}",
    ".sm.del{stroke:@del;stroke-dasharray:2 3}.sm.same{stroke:@mute}",
    ".strike{stroke:@del;stroke-width:1.4}",
    ".cp rect{stroke-width:1}.cp text{font-size:12px}",
    ".cp.new rect{fill:@new-fill;stroke:@new}.cp.new text{fill:@new}",
    ".cp.chg rect{fill:@chg-fill;stroke:@chg}.cp.chg text{fill:@chg}",
    ".cp.mov rect{fill:#DFECF4;stroke:@mov}.cp.mov text{fill:@mov}",
    ".cp.del rect{fill:none;stroke:@del}.cp.del text{fill:@del}",
    ".cp.same rect{fill:#EEF0F3;stroke:#E1E3E6}.cp.same text{fill:@mute}",
);

pub(super) fn status_class(status: Status) -> &'static str {
    match status {
        Status::New => "new",
        Status::Changed => "chg",
        Status::Moved => "mov",
        Status::Removed => "del",
        Status::Same => "same",
    }
}

pub(super) fn status_word(status: Status) -> &'static str {
    match status {
        Status::New => "new",
        Status::Changed => "changed",
        Status::Moved => "moved",
        Status::Removed => "removed",
        Status::Same => "no change",
    }
}

pub(super) const LEGEND_ORDER: [Status; 5] = [
    Status::New,
    Status::Changed,
    Status::Moved,
    Status::Removed,
    Status::Same,
];

fn arrow_colour(status: Status) -> &'static str {
    match status {
        Status::New => NEW,
        Status::Changed => CHANGED,
        Status::Moved => MOVED,
        Status::Removed => REMOVED,
        Status::Same => MUTE,
    }
}

pub(super) fn arrow_heads() -> String {
    LEGEND_ORDER
        .iter()
        .map(|&status| {
            format!(
                "<marker id=\"{}\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"8\" markerHeight=\"8\" orient=\"auto-start-reverse\"><path d=\"M0 0L10 5L0 10z\" fill=\"{}\"/></marker>",
                status_class(status),
                arrow_colour(status)
            )
        })
        .collect()
}
