mod generated {
    include!(concat!(env!("OUT_DIR"), "/generated.rs"));
}
pub use generated::*;

use rune::{Color, Family, TextStyle};

pub fn color(rgb: u32) -> Color {
    let decode = |byte: u32| rune::color::srgb_decode((byte & 255) as f32 / 255.0);
    Color {
        r: decode(rgb >> 16),
        g: decode(rgb >> 8),
        b: decode(rgb),
        a: 1.0,
    }
}

pub const BODY: TextStyle = TextStyle::new(typography::body::SIZE, typography::body::WEIGHT)
    .tracking(typography::body::TRACKING)
    .family(Family::Named("Inter"));
pub const LABEL: TextStyle = TextStyle::new(typography::label::SIZE, typography::label::WEIGHT)
    .tracking(typography::label::TRACKING)
    .family(BODY.family);
pub const CAPTION: TextStyle =
    TextStyle::new(typography::caption::SIZE, typography::caption::WEIGHT)
        .tracking(typography::caption::TRACKING)
        .family(BODY.family);
pub const MONO_CAPTION: TextStyle = CAPTION.family(Family::Named(terminal::font::FAMILY_LINUX));

pub const GRAPH_LANE_COLORS: [u32; 8] = [
    0xFF6B35, // Flotilla orange
    0x3B82F6, // Ocean blue
    0x10B981, // Emerald
    0xA855F7, // Purple
    0xF59E0B, // Amber
    0xEC4899, // Pink
    0x06B6D4, // Cyan
    0x84CC16, // Lime
];

pub const FONTS: &[&[u8]] = &[
    include_bytes!("../../assets/Inter.ttf"),
    include_bytes!("../../assets/JetBrainsMono.ttf"),
];
