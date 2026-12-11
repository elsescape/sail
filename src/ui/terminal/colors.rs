//! The colors that programs can choose from.

use alacritty_terminal::{
    term::color::Colors,
    vte::ansi::{Color, NamedColor, Rgb},
};

use crate::ui::theme;

const ANSI: [u32; 16] = [
    0x3b3f49,
    theme::RED,
    theme::GREEN,
    theme::YELLOW,
    theme::ACCENT,
    theme::PURPLE,
    theme::TEAL,
    theme::TEXT,
    0x646b79,
    0xff8f94,
    0xa8e39b,
    0xf7dc8c,
    0x93c7fb,
    0xcdb4fb,
    0x86dfd7,
    0xffffff,
];

/// The color to draw `color` in, where programs can have `changed` some.
pub fn resolve(color: Color, changed: &Colors) -> u32 {
    match color {
        Color::Spec(rgb) => pack(rgb),
        Color::Indexed(ix) => changed[usize::from(ix)].map_or_else(|| indexed(ix), pack),
        Color::Named(name) => changed[name].map_or_else(|| named(name), pack),
    }
}

/// A fainter version of `color`.
pub fn dim(color: u32) -> u32 {
    let part = |shift: u32| (((color >> shift) & 0xff) * 2 / 3) << shift;
    part(16) | part(8) | part(0)
}

fn named(name: NamedColor) -> u32 {
    match name {
        NamedColor::Background => theme::PANEL,
        NamedColor::BrightForeground => 0xffffff,
        name => match name as usize {
            ix @ 0..16 => ANSI[ix],
            // The dim variants, from black to white.
            ix if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&ix) => {
                dim(ANSI[ix - NamedColor::DimBlack as usize])
            }
            _ => theme::TEXT,
        },
    }
}

fn indexed(ix: u8) -> u32 {
    match ix {
        0..16 => ANSI[usize::from(ix)],
        // A cube of 6 × 6 × 6 colors.
        16..232 => {
            let part = |step: u8| match u32::from((ix - 16) / step % 6) {
                0 => 0,
                level => 55 + 40 * level,
            };
            part(36) << 16 | part(6) << 8 | part(1)
        }
        232.. => (8 + 10 * u32::from(ix - 232)) * 0x01_0101,
    }
}

fn pack(Rgb { r, g, b }: Rgb) -> u32 {
    u32::from_be_bytes([0, r, g, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_colors() {
        let colors = Colors::default();
        let resolve = |color| resolve(color, &colors);
        assert_eq!(resolve(Color::Named(NamedColor::Red)), theme::RED);
        assert_eq!(resolve(Color::Named(NamedColor::Foreground)), theme::TEXT);
        assert_eq!(resolve(Color::Named(NamedColor::DimRed)), dim(theme::RED));
        assert_eq!(resolve(Color::Indexed(1)), theme::RED);
        assert_eq!(resolve(Color::Indexed(16)), 0x000000);
        assert_eq!(resolve(Color::Indexed(208)), 0xff8700);
        assert_eq!(resolve(Color::Indexed(255)), 0xeeeeee);
        assert_eq!(resolve(Color::Spec(Rgb { r: 1, g: 2, b: 3 })), 0x010203);
    }
}
