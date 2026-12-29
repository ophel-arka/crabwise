//! Both views and their canvas painters use the same semantic colors.
//! The accent is independent of merge origins and diff classifications.
use crate::settings::{CURRENT, Settings};
mod gaps;
mod picker;
pub(crate) use gaps::GapStyle;
pub use gaps::gap_surface;
pub use picker::{PICKER_ITEMS, PICKER_WIDTH, appearance, apply_picker, picker};

pub struct Palette {
    pub paper: u32,
    pub ink: u32,
    pub muted: u32,
    pub border: u32,
    pub divider: u32,
    pub panel: u32,
    pub gutter: u32,
    pub gap: u32,
    pub track: u32,
    pub thumb: u32,
    pub overlay: u32,
    pub scroll: u32,
    pub line_number: u32,
    pub disabled: u32,
    pub active_gutter: u32,
    pub hover_gutter: u32,
    pub plus: u32,
    pub minus: u32,
    pub change: u32,
    pub added: u32,
    pub added_rail: u32,
    pub inserted: u32,
    pub inserted_rail: u32,
    pub removed: u32,
    pub removed_rail: u32,
    pub deleted: u32,
    pub deleted_rail: u32,
    pub minor: u32,
    pub minor_rail: u32,
    pub inline_add: u32,
    pub inline_remove: u32,
    pub inline_change: u32,
    pub keyword: u32,
    pub comment: u32,
    pub string: u32,
    pub number: u32,
    pub operator: u32,
    pub variable: u32,
    pub left: u32,
    pub base: u32,
    pub right: u32,
    pub manual: u32,
    pub auto: u32,
    pub warn: u32,
    pub left_bg: u32,
    pub base_bg: u32,
    pub right_bg: u32,
    pub manual_bg: u32,
    pub auto_bg: u32,
    pub auto_border: u32,
    pub warn_bg: u32,
    pub left_text: u32,
    pub base_text: u32,
    pub right_text: u32,
    pub mix: u32,
    pub mix_bg: u32,
}

const LIGHT: Palette = Palette {
    paper: 0xFFFFFF,
    ink: 0x20283B,
    muted: 0x59687F,
    border: 0xDFE4EE,
    divider: 0xCDD3E1,
    panel: 0xF7F9FD,
    gutter: 0xF8F9FC,
    gap: 0xF2F4F8,
    track: 0xF4F5FA,
    thumb: 0xB5B9CF,
    overlay: 0x161B3466,
    scroll: 0x35397538,
    line_number: 0x75839C,
    disabled: 0x9CA6B7,
    active_gutter: 0xE5E8F0,
    hover_gutter: 0xDCE0EB,
    plus: 0x087552,
    minus: 0xB42942,
    change: 0x985A07,
    added: 0xE2F8EC,
    added_rail: 0xCCF1DD,
    inserted: 0xEBFBF3,
    inserted_rail: 0xD6F5E5,
    removed: 0xFFE9EA,
    removed_rail: 0xFCD5DA,
    deleted: 0xFFF1F1,
    deleted_rail: 0xFFE0E2,
    minor: 0xFFF9E8,
    minor_rail: 0xFFF1CA,
    inline_add: 0xA6EAC6,
    inline_remove: 0xFFBEC5,
    inline_change: 0xFFE4A9,
    keyword: 0x6542C4,
    comment: 0x32723F,
    string: 0x07675B,
    number: 0xA13C68,
    operator: 0x41567B,
    variable: 0x116AAB,
    left: 0x1165AB,
    base: 0x53647D,
    right: 0x087654,
    manual: 0xA72D69,
    auto: 0x8041AC,
    warn: 0xA55309,
    left_bg: 0xE7F3FF,
    base_bg: 0xE9EDF3,
    right_bg: 0xDEF6EC,
    manual_bg: 0xFCECF4,
    auto_bg: 0xF4EBFF,
    auto_border: 0xCDB1F4,
    warn_bg: 0xFFF3DE,
    left_text: 0x153D79,
    base_text: 0x465269,
    right_text: 0x0B5841,
    mix: 0x40516C,
    mix_bg: 0xEEF1F7,
};

const DARK: Palette = Palette {
    paper: 0x141922,
    ink: 0xE2E8F4,
    muted: 0xA4B2C7,
    border: 0x313C4D,
    divider: 0x424E63,
    panel: 0x1B2230,
    gutter: 0x191F2B,
    gap: 0x10151E,
    track: 0x1F2836,
    thumb: 0x566884,
    overlay: 0x040911A0,
    scroll: 0xB3C5E33B,
    line_number: 0x91A1BB,
    disabled: 0x72829A,
    active_gutter: 0x334056,
    hover_gutter: 0x3D4D65,
    plus: 0x6FE2B1,
    minus: 0xFF94A0,
    change: 0xFFCD7D,
    added: 0x11352C,
    added_rail: 0x194438,
    inserted: 0x122E27,
    inserted_rail: 0x153C31,
    removed: 0x401F2D,
    removed_rail: 0x512736,
    deleted: 0x351F2B,
    deleted_rail: 0x452331,
    minor: 0x382E1C,
    minor_rail: 0x45361B,
    inline_add: 0x1B5844,
    inline_remove: 0x692C40,
    inline_change: 0x5C451D,
    keyword: 0xC7AAFF,
    comment: 0x92C980,
    string: 0x84DDCE,
    number: 0xF9A9D1,
    operator: 0xC1CEED,
    variable: 0x86C9FF,
    left: 0x7DC1FF,
    base: 0xBBC9DD,
    right: 0x67E3AF,
    manual: 0xFFA1CE,
    auto: 0xCBA4FF,
    warn: 0xFFB96D,
    left_bg: 0x172F4B,
    base_bg: 0x293344,
    right_bg: 0x10372D,
    manual_bg: 0x402238,
    auto_bg: 0x34264A,
    auto_border: 0x68528A,
    warn_bg: 0x402D1B,
    left_text: 0xC0DEFF,
    base_text: 0xD2DCEA,
    right_text: 0xB3F3D4,
    mix: 0xCDD8EE,
    mix_bg: 0x293446,
};

#[derive(Clone, Copy)]
pub struct Accent {
    pub color: u32,
    pub hover: u32,
    pub tint: u32,
    pub border: u32,
    pub selection: u32,
}

const fn tone(color: u32, hover: u32, tint: u32, border: u32, selection: u32) -> Accent {
    Accent {
        color,
        hover,
        tint,
        border,
        selection,
    }
}

pub(crate) const ACCENTS: [(&str, Accent, Accent); 6] = [
    (
        "Indigo",
        tone(0x5246CE, 0x4136AE, 0xF0EFFF, 0xBCB6ED, 0xC6CEFF),
        tone(0xABA4FF, 0xC5BFFF, 0x302E52, 0x655E9C, 0x48467C),
    ),
    (
        "Blue",
        tone(0x175FC3, 0x104FA2, 0xE9F2FF, 0xA8C6F9, 0xB9D9FF),
        tone(0x80B9FF, 0xABD3FF, 0x1C3555, 0x3D6995, 0x265480),
    ),
    (
        "Teal",
        tone(0x006D68, 0x005652, 0xE0F7F2, 0x9CCFC6, 0xAEE5DB),
        tone(0x5DD9C8, 0x89ECDE, 0x183936, 0x3A746F, 0x225C56),
    ),
    (
        "Amber",
        tone(0x9A5506, 0x783C00, 0xFFF3DC, 0xEBBF84, 0xFFDDA4),
        tone(0xF6B865, 0xFFD597, 0x412F1B, 0x946735, 0x715028),
    ),
    (
        "Rose",
        tone(0xBB315D, 0x942246, 0xFFEBF3, 0xEEB5CC, 0xFAC2DB),
        tone(0xF493B5, 0xFFB6CE, 0x402337, 0x81445F, 0x71354F),
    ),
    (
        "Slate",
        tone(0x4C5F77, 0x35485F, 0xECF0F6, 0xB2BFD1, 0xC6D5E9),
        tone(0xBECDE4, 0xD6E3F8, 0x2C394D, 0x5B6E89, 0x42546E),
    ),
];

impl Settings {
    fn palette(self) -> &'static Palette {
        if self.dark { &DARK } else { &LIGHT }
    }
    fn accent(self) -> &'static Accent {
        let entry = &ACCENTS[self.accent];
        if self.dark { &entry.2 } else { &entry.1 }
    }
}

pub fn palette() -> &'static Palette {
    CURRENT.get().palette()
}
pub fn accent() -> &'static Accent {
    CURRENT.get().accent()
}
pub fn toggle() {
    let a = CURRENT.get();
    CURRENT.set(Settings { dark: !a.dark, ..a });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(x: u32, y: u32) -> f64 {
        fn luminance(c: u32) -> f64 {
            let channel = |shift: usize| {
                let v = ((c >> shift) & 255) as f64 / 255.;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        }
        let (a, b) = (luminance(x), luminance(y));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_remains_legible_in_both_modes_with_every_accent() {
        for dark in [true, false] {
            for accent in 0..ACCENTS.len() {
                let prefs = Settings {
                    dark,
                    accent,
                    ..Default::default()
                };
                let p = prefs.palette();
                let a = prefs.accent();
                for fg in [p.keyword, p.comment, p.variable, p.string] {
                    for bg in [p.paper, p.added, p.removed, p.minor] {
                        assert!(contrast(fg, bg) >= 4.5, "{prefs:?}: {fg:06x} on {bg:06x}");
                    }
                }
                for (fg, bg) in [
                    (a.color, p.paper),
                    (a.color, a.tint),
                    (p.paper, a.hover),
                    (p.ink, a.selection),
                    (p.ink, p.paper),
                    (p.muted, p.panel),
                    (p.left, p.left_bg),
                    (p.right, p.right_bg),
                    (p.base, p.base_bg),
                    (p.manual, p.manual_bg),
                    (p.warn, p.warn_bg),
                    (p.auto, p.auto_bg),
                    (p.minus, p.removed_rail),
                    (p.plus, p.added_rail),
                    (p.change, p.minor_rail),
                ] {
                    assert!(contrast(fg, bg) >= 4.5, "{prefs:?}: {fg:06x} on {bg:06x}");
                }
            }
        }
    }
}
