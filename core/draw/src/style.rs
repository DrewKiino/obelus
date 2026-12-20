use std::sync::LazyLock;

use super::palette::{CHANGED, NEW, REMOVED, on_white};
use uml::sequences::Status;

pub(super) const NOTE_BACKGROUND: &str = "#FFFFFF";
const MUTE: &str = "#5D646C";
const BRAND: &str = "#E3722D";
const MOVED: &str = "#48687D";
const BOX_FILL_SHARE: f64 = 0.05;

pub(super) static LIGHT_THEME_CSS: LazyLock<String> = LazyLock::new(|| {
    LIGHT_THEME_TEMPLATE
        .replace("@new-fill", &on_white(NEW, BOX_FILL_SHARE))
        .replace("@chg-fill", &on_white(CHANGED, BOX_FILL_SHARE))
        .replace("@new", NEW)
        .replace("@chg", CHANGED)
        .replace("@del", REMOVED)
});

const LIGHT_THEME_TEMPLATE: &str = concat!(
    "svg{font-family:Geist,system-ui,sans-serif}",
    ".lane text{font-size:13px;font-weight:700;fill:#11171D}",
    ".cf rect{fill:#11171D;fill-opacity:0.03;stroke:#C9CDD2;stroke-width:1;stroke-dasharray:5 4}",
    ".cf text{font-size:11.5px;font-weight:700;fill:#5D646C;paint-order:stroke;stroke:#FFFFFF;stroke-width:4px;stroke-linejoin:round}",
    ".bx rect{stroke-width:1.2}",
    ".bx text{font-size:12.5px;font-weight:600;fill:#11171D;text-anchor:middle}",
    ".bx text.m{font-size:11.5px;font-weight:400;fill:#5D646C}",
    ".bx text.m .pa{font-weight:600;fill:@new}.bx text.m .pr{font-weight:600;fill:@del}",
    ".bx.new rect{fill:@new-fill;stroke:@new}",
    ".bx.chg rect{fill:@chg-fill;stroke:@chg}",
    ".bx.mov rect{fill:#DFECF4;stroke:#48687D}",
    ".bx.del rect{fill:none;stroke:@del}",
    ".bx.same rect{fill:#EEF0F3;stroke:#E1E3E6}",
    ".bx.out rect{fill:none;stroke:#5D646C;stroke-dasharray:4 3}",
    ".bx.key rect{stroke:#11171D;stroke-width:2.4}",
    ".bx.new rect.tn{fill:@new}.bx.chg rect.tn{fill:@chg}.bx.mov rect.tn{fill:#48687D}",
    ".bx.del rect.tn{fill:@del}.bx.same rect.tn{fill:#5D646C}.bx.out rect.tn{fill:none}",
    ".ar{stroke:#5D646C;stroke-width:1.3;fill:none}",
    ".ar.dash{stroke-dasharray:5 4}",
    ".ak{stroke:#E3722D;stroke-width:2;fill:none}",
    ".al{font-size:11px;fill:#5D646C}",
    ".alk{font-size:11.5px;font-weight:600;fill:#A34D16}",
    ".ut{font-family:'Geist Mono',ui-monospace,monospace;font-size:12px;font-weight:600}",
    ".ut.s1,.oh.s1{fill:#A34D16}.ut.s3{fill:#5D646C}.ut.s4{fill:#3B424A}.ut.s5{fill:#3B424A}",
    ".oh{font-size:12px;font-weight:600}",
    ".br{fill:none;stroke-width:1.6}",
    ".br.s1{stroke:#E3722D}.br.s3{stroke:#5D646C}.br.s4{stroke:#3B424A}.br.s5{stroke:#3B424A}",
    ".lt{font-size:12.5px;font-weight:700;fill:#11171D}",
    ".bl{font-size:12px;fill:#11171D}",
    ".sm{stroke-width:1.6;fill:none}",
    ".sm.new{stroke:@new}.sm.chg{stroke:@chg}.sm.mov{stroke:#48687D}",
    ".sm.del{stroke:@del;stroke-dasharray:2 3}.sm.same,.sm.out{stroke:#5D646C}",
    ".sm.ret{stroke-dasharray:6 4}",
    ".sl{font-size:12px;paint-order:stroke;stroke:#FFFFFF;stroke-width:5px;stroke-linejoin:round}",
    ".sl.new{fill:@new}.sl.chg{fill:@chg}.sl.mov{fill:#48687D}.sl.del{fill:@del}",
    ".strike{stroke:@del;stroke-width:1.4}.sl.same,.sl.out{fill:#11171D}",
    ".sl.key{font-weight:700}",
    ".sr{font-size:11px;fill:#4371C8;paint-order:stroke;stroke:#FFFFFF;stroke-width:5px;stroke-linejoin:round}",
    ".sr .via{fill:#5D646C}",
    ".dot{fill:#5D646C}.dot.new{fill:@new}",
    ".ll{stroke:#E1E3E6;stroke-dasharray:4 4}",
    ".frm rect,.frm path{fill:none;stroke:#5D646C;stroke-width:1}",
    ".els{stroke:#5D646C;stroke-dasharray:4 3}",
    ".ft{font-size:11px;font-weight:700;fill:#11171D}",
    ".fgd{font-size:11.5px;fill:#3B424A}",
    ".nt rect{fill:#EEF0F3;stroke:#E1E3E6}.nt text{font-size:12px;fill:#11171D}",
    ".nt.new rect{stroke:@new}.nt.mov rect{stroke:#48687D}",
    ".nt text.sr{font-size:11px;fill:#4371C8}",
    ".lit{font-family:'Geist Mono',ui-monospace,monospace;font-size:0.94em}",
    ".fc{fill:#EEF0F3;stroke:#E1E3E6;stroke-width:1.2}.fc.s1{fill:#FFF6F2;stroke:#E3722D}.fc.s4{stroke:#3B424A}",
    ".cp rect{stroke-width:1}.cp text{font-size:12px}",
    ".cp.new rect{fill:@new-fill;stroke:@new}.cp.new text{fill:@new}",
    ".cp.chg rect{fill:@chg-fill;stroke:@chg}.cp.chg text{fill:@chg}",
    ".cp.mov rect{fill:#DFECF4;stroke:#48687D}.cp.mov text{fill:#48687D}",
    ".cp.del rect{fill:none;stroke:@del}.cp.del text{fill:@del}",
    ".cp.same rect{fill:#EEF0F3;stroke:#E1E3E6}.cp.same text{fill:#5D646C}",
    ".cp.out rect{fill:none;stroke:#5D646C;stroke-dasharray:3 2}.cp.out text{fill:#5D646C}",
    ".cp.key rect{fill:none;stroke:#11171D;stroke-width:2}.cp.key text{fill:#11171D}",
);

pub(super) fn status_class(status: Status) -> &'static str {
    match status {
        Status::New => "new",
        Status::Changed => "chg",
        Status::Moved => "mov",
        Status::Removed => "del",
        Status::Same => "same",
        Status::External => "out",
    }
}

pub(super) fn status_word(status: Status) -> &'static str {
    match status {
        Status::New => "new",
        Status::Changed => "changed",
        Status::Moved => "moved",
        Status::Removed => "removed",
        Status::Same => "no change",
        Status::External => "external",
    }
}

pub(super) const LEGEND_ORDER: [Status; 6] = [
    Status::New,
    Status::Changed,
    Status::Moved,
    Status::Removed,
    Status::Same,
    Status::External,
];

fn arrow_colour(status: Status) -> &'static str {
    match status {
        Status::New => NEW,
        Status::Changed => CHANGED,
        Status::Moved => MOVED,
        Status::Removed => REMOVED,
        Status::Same | Status::External => MUTE,
    }
}

pub(super) fn sequence_markers() -> String {
    LEGEND_ORDER
        .iter()
        .map(|&status| {
            let id = status_class(status);
            let colour = arrow_colour(status);
            format!(
                "<marker id=\"{id}\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"8\" markerHeight=\"8\" orient=\"auto-start-reverse\"><path d=\"M0 0L10 5L0 10z\" fill=\"{colour}\"/></marker>\
                 <marker id=\"{id}-o\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"8\" markerHeight=\"8\" orient=\"auto-start-reverse\"><path d=\"M0 0L10 5L0 10\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"1.6\"/></marker>"
            )
        })
        .collect()
}

pub(super) fn overview_markers() -> String {
    format!(
        "<marker id=\"ah\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M0 0L10 5L0 10z\" fill=\"{MUTE}\"/></marker>\
         <marker id=\"ahk\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M0 0L10 5L0 10z\" fill=\"{BRAND}\"/></marker>"
    )
}
