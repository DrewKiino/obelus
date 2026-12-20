mod canvas;
mod components;
mod overview;
mod palette;
mod sequence;
mod style;
mod text;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use indexmap::IndexSet;

use canvas::{Anchor, Canvas, TextAt, n};
pub use palette::palette_css;
use style::{LEGEND_ORDER, NOTE_BACKGROUND, status_class, status_word};
use text::{Weight, esc, esc_attr, rich, rich_width, sans_width};

use uml::sequences::{Components, Sequence, Sequences, Status};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fonts {
    Embedded,
    Named,
}

const LEGEND_LEFT: f64 = 10.0;
const LEGEND_TOP: f64 = 8.0;
const CHIP_HEIGHT: f64 = 22.0;
const CHIP_TEXT_PAD: f64 = 9.0;
const CHIP_GAP: f64 = 6.0;
const CHIP_TEXT_SIZE: f64 = 12.0;
const LEGEND_BELOW_GAP: f64 = 8.0;
const LEGEND_BAND: f64 = LEGEND_TOP + CHIP_HEIGHT + LEGEND_BELOW_GAP;
const LEGEND_RIGHT_MARGIN: f64 = 10.0;
const PRIMARY_STEP_WORD: &str = "primary step";
const SEQUENCE_ALT: &str = "Sequence diagram";
const OVERVIEW_TITLE: &str = "Overview";
const CHANGE_MAP_TITLE: &str = "Change map";
const CHANGE_MAP_ALT: &str = "Change map";
const NOTHING_DRAWN: &str = "This change has no sequence.";
const PAGE_PAD: f64 = 16.0;
const PART_GAP: f64 = 40.0;
const TITLE_SIZE: f64 = 15.0;
const TITLE_BAND: f64 = TITLE_SIZE + 12.0;
const PAGE_TITLE_CSS: &str = ".pt{font-size:15px;font-weight:700;fill:#11171D}";

struct Chip {
    class: &'static str,
    word: &'static str,
}

fn status_chips(present: &[Status]) -> Vec<Chip> {
    LEGEND_ORDER
        .iter()
        .filter(|status| present.contains(status))
        .map(|&status| Chip {
            class: status_class(status),
            word: status_word(status),
        })
        .collect()
}

fn draw_legend(chips: &[Chip]) -> (Canvas, f64) {
    let mut legend = Canvas::default();
    let mut x = LEGEND_LEFT;
    let baseline = LEGEND_TOP + CHIP_HEIGHT / 2.0 + 4.0;
    for chip in chips {
        let word_w = sans_width(chip.word, CHIP_TEXT_SIZE, Weight::Regular);
        let chip_w = word_w + 2.0 * CHIP_TEXT_PAD;
        legend.open_group(&format!("cp {}", chip.class));
        legend.rect("", x, LEGEND_TOP, chip_w, CHIP_HEIGHT, CHIP_HEIGHT / 2.0);
        legend.text(TextAt {
            class: "",
            x: x + chip_w / 2.0,
            y: baseline,
            anchor: Anchor::Middle,
            markup: &esc(chip.word),
        });
        if chip.class == status_class(Status::Removed) {
            let left = x + chip_w / 2.0 - word_w / 2.0;
            legend.raw(&format!(
                "<line class=\"strike\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
                n(left),
                n(baseline - 4.0),
                n(left + word_w),
                n(baseline - 4.0)
            ));
        }
        legend.close_group();
        x += chip_w + CHIP_GAP;
    }
    (legend, x - CHIP_GAP)
}

struct Drawn {
    markup: String,
    width: f64,
    height: f64,
    alt: String,
}

struct Body<'a> {
    canvas: Canvas,
    width: f64,
    height: f64,
    chips: Option<Vec<Chip>>,
    alt: &'a str,
}

fn compose(body: Body<'_>) -> Drawn {
    let (legend, band, legend_right) = match &body.chips {
        Some(chips) => {
            let (legend, right) = draw_legend(chips);
            (Some(legend), LEGEND_BAND, right + LEGEND_RIGHT_MARGIN)
        }
        None => (None, 0.0, 0.0),
    };
    let width = body
        .width
        .round_ties_even()
        .max(legend_right.ceil())
        .max(1.0);
    let height = (body.height.round_ties_even() + band).max(1.0);
    let mut markup = String::new();
    if let Some(legend) = &legend {
        markup.push_str("<g class=\"legend\">");
        markup.push_str(&legend.markup);
        markup.push_str("</g>");
    }
    if band > 0.0 {
        markup.push_str(&format!("<g transform=\"translate(0 {})\">", n(band)));
        markup.push_str(&body.canvas.markup);
        markup.push_str("</g>");
    } else {
        markup.push_str(&body.canvas.markup);
    }
    Drawn {
        markup,
        width,
        height,
        alt: body.alt.to_string(),
    }
}

fn draw_overview(facts: &Sequences) -> Option<Drawn> {
    let laid = overview::layout(facts)?;
    let mut chips = status_chips(&laid.statuses);
    chips.push(Chip {
        class: "key",
        word: PRIMARY_STEP_WORD,
    });
    Some(compose(Body {
        canvas: laid.canvas,
        width: laid.width,
        height: laid.height,
        chips: Some(chips),
        alt: &laid.aria,
    }))
}

fn draw_sequence(sequence: &Sequence) -> Drawn {
    let laid = sequence::layout(sequence);
    compose(Body {
        canvas: laid.canvas,
        width: laid.width,
        height: laid.height,
        chips: Some(status_chips(&laid.statuses)),
        alt: SEQUENCE_ALT,
    })
}

fn sequence_heading(sequence: &Sequence) -> String {
    format!("`{}` at {}", sequence.name, sequence.entry)
}

fn titled_parts(facts: &Sequences) -> Vec<(String, Drawn)> {
    let mut parts = Vec::new();
    if let Some(drawn) = draw_overview(facts) {
        parts.push((OVERVIEW_TITLE.to_string(), drawn));
    }
    let added_first = facts
        .sequences
        .iter()
        .filter(|sequence| sequence.added)
        .chain(facts.sequences.iter().filter(|sequence| !sequence.added));
    for sequence in added_first.filter(|sequence| !sequence.events.is_empty()) {
        parts.push((sequence_heading(sequence), draw_sequence(sequence)));
    }
    parts
}

fn font_faces(used: &[(text::Family, Weight)]) -> String {
    used.iter()
        .map(|&(family, weight)| {
            let name = match family {
                text::Family::Sans => "Geist",
                text::Family::Mono => "Geist Mono",
            };
            let css_weight = match weight {
                Weight::Regular => 400,
                Weight::SemiBold => 600,
                Weight::Bold => 700,
            };
            format!(
                "@font-face{{font-family:'{name}';font-weight:{css_weight};src:url(data:font/ttf;base64,{}) format('truetype')}}",
                STANDARD.encode(text::font_file(family, weight))
            )
        })
        .collect()
}

pub fn font_faces_css() -> String {
    font_faces(&text::FACE_ORDER)
}

pub fn svg(facts: &Sequences, fonts: Fonts) -> String {
    text::forget_used_faces();
    page(&titled_parts(facts), fonts)
}

pub fn change_map_svg(change_map: &Components, fonts: Fonts) -> String {
    text::forget_used_faces();
    let parts: Vec<(String, Drawn)> = components::layout(change_map)
        .map(|laid| {
            let drawn = compose(Body {
                canvas: laid.canvas,
                width: laid.width,
                height: laid.height,
                chips: Some(status_chips(&laid.statuses)),
                alt: CHANGE_MAP_ALT,
            });
            (CHANGE_MAP_TITLE.to_string(), drawn)
        })
        .into_iter()
        .collect();
    page(&parts, fonts)
}

fn page(parts: &[(String, Drawn)], fonts: Fonts) -> String {
    let mut body = String::new();
    let mut y = PAGE_PAD;
    let mut width: f64 = 0.0;
    if parts.is_empty() {
        let line_width = sans_width(NOTHING_DRAWN, TITLE_SIZE, Weight::Bold);
        body.push_str(&format!(
            "<text class=\"pt\" x=\"{}\" y=\"{}\">{}</text>",
            n(PAGE_PAD),
            n(y + TITLE_SIZE),
            esc(NOTHING_DRAWN)
        ));
        width = line_width;
        y += TITLE_BAND;
    }
    for (title, drawn) in parts {
        width = width
            .max(rich_width(title, TITLE_SIZE, Weight::Bold))
            .max(drawn.width);
        body.push_str(&format!(
            "<text class=\"pt\" x=\"{}\" y=\"{}\">{}</text>",
            n(PAGE_PAD),
            n(y + TITLE_SIZE),
            rich(title)
        ));
        y += TITLE_BAND;
        body.push_str(&format!(
            "<g transform=\"translate({} {})\" role=\"img\" aria-label=\"{}\">{}</g>",
            n(PAGE_PAD),
            n(y),
            esc_attr(&drawn.alt),
            drawn.markup
        ));
        y += drawn.height + PART_GAP;
    }
    let w = (width + 2.0 * PAGE_PAD).ceil();
    let h = (y - PART_GAP + PAGE_PAD).ceil().max(1.0);
    let faces = match fonts {
        Fonts::Embedded => font_faces(&text::used_faces()),
        Fonts::Named => String::new(),
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\
         <style>{faces}{}{PAGE_TITLE_CSS}</style><rect width=\"{w}\" height=\"{h}\" fill=\"{NOTE_BACKGROUND}\"/>\
         <defs>{}{}</defs>{body}</svg>",
        *style::LIGHT_THEME_CSS,
        style::overview_markers(),
        style::sequence_markers()
    )
}

pub fn problems(facts: &Sequences) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    for sequence in &facts.sequences {
        problems.extend(sequence::unlisted_lifelines(sequence));
    }
    let sequence_ids: IndexSet<&str> = facts.sequences.iter().map(|s| s.id.as_str()).collect();
    for row in &facts.overview.rows {
        if !sequence_ids.contains(row.sequence.as_str()) {
            problems.push(format!(
                "overview {}: the row names a sequence that is not listed: {}",
                row.label, row.sequence
            ));
        }
        let boxes: IndexSet<&str> = row.boxes.iter().map(|b| b.id.as_str()).collect();
        for edge in &row.edges {
            for id in [&edge.from, &edge.to] {
                if !boxes.contains(id.as_str()) {
                    problems.push(format!(
                        "overview {}: an arrow names a box that is not listed: {id}",
                        row.label
                    ));
                }
            }
        }
    }
    for link in &facts.overview.links {
        for end in [&link.from, &link.to] {
            let resolves =
                match end.as_slice() {
                    [sequence, id] => facts.overview.rows.iter().any(|row| {
                        row.sequence == *sequence && row.boxes.iter().any(|b| b.id == *id)
                    }),
                    _ => false,
                };
            if !resolves {
                problems.push(format!(
                    "overview link {}: it names a box that is not listed: {}",
                    link.label,
                    end.join("/")
                ));
            }
        }
    }
    problems
}
