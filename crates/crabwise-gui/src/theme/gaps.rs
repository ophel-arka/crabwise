//! Only alignment placeholders use these backgrounds. An empty source
//! line still has a line number and its normal diff or merge classification.
use super::{CURRENT, palette};
use gpui::{prelude::*, *};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GapStyle {
    #[default]
    Diagonals,
    Checks,
    Plain,
}

impl GapStyle {
    pub(crate) const ALL: [Self; 3] = [Self::Diagonals, Self::Checks, Self::Plain];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Diagonals => "Diagonals",
            Self::Checks => "Checks",
            Self::Plain => "Plain",
        }
    }

    pub(super) fn surface(self) -> Div {
        let surface = div().flex_1().min_w_0().h_full();
        if self == Self::Plain {
            return surface;
        }
        let texture = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                // GPUI measures patterns in device pixels. Fit whole repeats
                // in one row so adjacent gaps join even when zooming.
                let height = f32::from(bounds.size.height) * window.scale_factor();
                let tone = |alpha| rgba((palette().muted << 8) | alpha);
                let pattern = match self {
                    Self::Diagonals => {
                        let pitch = height / 3.;
                        let stroke = pitch * 0.18;
                        pattern_slash(tone(0x32), stroke, pitch - stroke)
                    }
                    Self::Checks => checkerboard(tone(0x19), height / 4.),
                    Self::Plain => return,
                };
                window.paint_quad(fill(bounds, pattern));
            },
        );
        surface.child(texture.size_full())
    }
}

pub fn gap_surface() -> Div {
    CURRENT.get().gaps.surface()
}
