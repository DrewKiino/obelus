mod canvas;
mod map;
mod palette;
mod route;
mod rows;
mod style;
mod text;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use canvas::{Anchor, Canvas, Label, Point, Rect};
pub use palette::palette_css;
use style::{BACKGROUND, LEGEND_ORDER, status_class, status_word};
pub use text::{FONT_FILES, FontFile};
use text::{SANS_FONT_FILES, Weight, esc, sans_width};

use uml::{Components, Status};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fonts {
    Embedded,
    Named,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawing {
    pub svg: String,
    pub width: u32,
    pub height: u32,
}

const TITLE: &str = "Change map";
const NOTHING_TO_SHOW: &str = "No changed code to show.";
const TITLE_SIZE: f64 = 15.0;
const TITLE_BAND: f64 = TITLE_SIZE + 12.0;
const PAGE_PAD: f64 = 16.0;
const LEGEND_LEFT: f64 = 10.0;
const LEGEND_TOP: f64 = 8.0;
const LEGEND_BELOW_GAP: f64 = 8.0;
const CHIP_HEIGHT: f64 = 22.0;
const CHIP_TEXT_PAD: f64 = 9.0;
const CHIP_GAP: f64 = 6.0;
const CHIP_TEXT_SIZE: f64 = 12.0;
const LEGEND_BAND: f64 = LEGEND_TOP + CHIP_HEIGHT + LEGEND_BELOW_GAP;

fn legend(present: &[Status]) -> (String, f64) {
    let mut legend = Canvas::default();
    let mut x = LEGEND_LEFT;
    let baseline = LEGEND_TOP + CHIP_HEIGHT / 2.0 + 4.0;
    for status in LEGEND_ORDER
        .iter()
        .filter(|status| present.contains(status))
    {
        let word = status_word(*status);
        let word_width = sans_width(word, CHIP_TEXT_SIZE, Weight::Regular);
        let chip = Rect {
            x,
            y: LEGEND_TOP,
            width: word_width + 2.0 * CHIP_TEXT_PAD,
            height: CHIP_HEIGHT,
        };
        legend.open_group(&format!("cp {}", status_class(*status)));
        legend.rect(&chip, CHIP_HEIGHT / 2.0);
        legend.label(Label {
            class: "",
            at: Point {
                x: chip.center().x,
                y: baseline,
            },
            anchor: Anchor::Middle,
            markup: word,
        });
        if *status == Status::Removed {
            let left = chip.x + CHIP_TEXT_PAD;
            let strike = baseline - 4.0;
            legend.raw(&format!(
                "<line class=\"strike\" x1=\"{left:.0}\" y1=\"{strike:.0}\" x2=\"{:.0}\" y2=\"{strike:.0}\"/>",
                left + word_width
            ));
        }
        legend.close_group();
        x = chip.right() + CHIP_GAP;
    }
    (legend.markup, x - CHIP_GAP + LEGEND_LEFT)
}

fn font_faces(files: &[FontFile]) -> String {
    files
        .iter()
        .map(|file| {
            format!(
                "@font-face{{font-family:'{}';font-weight:{};src:url(data:font/ttf;base64,{}) format('truetype')}}",
                file.family,
                file.css_weight,
                STANDARD.encode(file.bytes)
            )
        })
        .collect()
}

pub fn font_faces_css() -> String {
    font_faces(&FONT_FILES)
}

pub fn change_map(components: &Components, fonts: Fonts) -> Drawing {
    let Some(laid) = map::layout(components) else {
        let width = sans_width(NOTHING_TO_SHOW, TITLE_SIZE, Weight::Bold);
        return page(NOTHING_TO_SHOW, "", width, 0.0, fonts);
    };
    let (chips, legend_width) = legend(&laid.statuses);
    let body = format!(
        "<g transform=\"translate({PAGE_PAD} {})\" role=\"img\" aria-label=\"{TITLE}\"><g class=\"legend\">{chips}</g><g transform=\"translate(0 {LEGEND_BAND})\">{}</g></g>",
        PAGE_PAD + TITLE_BAND,
        laid.canvas.markup
    );
    page(
        TITLE,
        &body,
        laid.width.max(legend_width),
        laid.height + LEGEND_BAND,
        fonts,
    )
}

fn page(title: &str, body: &str, width: f64, height: f64, fonts: Fonts) -> Drawing {
    let faces = match fonts {
        Fonts::Embedded => font_faces(&FONT_FILES[..SANS_FONT_FILES]),
        Fonts::Named => String::new(),
    };
    let width = (width + 2.0 * PAGE_PAD).ceil() as u32;
    let height = (height + TITLE_BAND + 2.0 * PAGE_PAD).ceil() as u32;
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">\
         <style>{faces}{}</style><rect width=\"{width}\" height=\"{height}\" fill=\"{BACKGROUND}\"/>\
         <defs>{}</defs><text class=\"pt\" x=\"{PAGE_PAD}\" y=\"{}\">{}</text>{body}</svg>",
        *style::LIGHT_THEME_CSS,
        style::arrow_heads(),
        PAGE_PAD + TITLE_SIZE,
        esc(title)
    );
    Drawing { svg, width, height }
}
