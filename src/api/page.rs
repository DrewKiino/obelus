use std::borrow::Cow;

const INDEX: &str = include_str!("../../page/index.html");
const STYLE: &str = include_str!("../../page/obelus.css");
const SCRIPT: &str = include_str!("../../page/obelus.js");
const HISTORY_SCRIPT: &str = include_str!("../../page/history.js");
const REMOTE_SCRIPT: &str = include_str!("../../page/remote.js");
const PANES_SCRIPT: &str = include_str!("../../page/panes.js");
const ENGINE_SCRIPT: &str = include_str!("../../page/engine.js");
const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JAVASCRIPT: &str = "text/javascript; charset=utf-8";

pub fn file(path: &str) -> Option<(&'static str, Cow<'static, str>)> {
    let found = match path {
        "/" | "/index.html" => (HTML, Cow::Borrowed(INDEX)),
        "/obelus.css" => (CSS, Cow::Borrowed(STYLE)),
        "/obelus.js" => (JAVASCRIPT, Cow::Borrowed(SCRIPT)),
        "/history.js" => (JAVASCRIPT, Cow::Borrowed(HISTORY_SCRIPT)),
        "/remote.js" => (JAVASCRIPT, Cow::Borrowed(REMOTE_SCRIPT)),
        "/panes.js" => (JAVASCRIPT, Cow::Borrowed(PANES_SCRIPT)),
        "/engine.js" => (JAVASCRIPT, Cow::Borrowed(ENGINE_SCRIPT)),
        "/fonts.css" => (CSS, Cow::Owned(draw::font_faces_css())),
        "/palette.css" => (CSS, Cow::Owned(draw::palette_css())),
        _ => return None,
    };
    Some(found)
}
