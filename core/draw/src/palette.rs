pub const NEW: &str = "#3E7D3A";
pub const CHANGED: &str = "#D9A21B";
pub const REMOVED: &str = "#B03A22";

pub fn palette_css() -> String {
    format!(":root{{--new:{NEW};--changed:{CHANGED};--removed:{REMOVED}}}")
}

fn channels(hex: &str) -> [u8; 3] {
    let value = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    [(value >> 16) as u8, (value >> 8) as u8, value as u8]
}

pub(super) fn on_white(hex: &str, share: f64) -> String {
    let [red, green, blue] =
        channels(hex).map(|channel| (255.0 - (255.0 - f64::from(channel)) * share).round() as u8);
    format!("#{red:02X}{green:02X}{blue:02X}")
}
