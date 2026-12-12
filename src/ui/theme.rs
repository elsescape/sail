//! Colors, fonts and sizes.

use gpui::{Rems, rems};

/// The size of a rem, in pixels, at a zoom of 1.
pub const REM: f32 = 16.0;

/// A length in pixels that grows with the zoom of the interface.
pub fn scaled(pixels: f32) -> Rems {
    rems(pixels / REM)
}

/// How far what is in a pane or bar is from its sides.
pub const GUTTER: f32 = 12.0;
/// The padding of a bar of tabs and buttons, which have [`TAB_PADDING`] of their own, so
/// that their icons line up with everything else.
pub const TAB_GUTTER: f32 = GUTTER - TAB_PADDING;
pub const TAB_PADDING: f32 = 8.0;
/// The height of the title or tabs of a pane.
pub const BAR_HEIGHT: f32 = 30.0;

pub const BACKGROUND: u32 = 0x0e0f11;
pub const PANEL: u32 = 0x141518;
pub const ELEVATED: u32 = 0x1c1e22;
pub const BORDER: u32 = 0x2a2c32;
pub const HOVER: u32 = 0x202227;
pub const SELECTED: u32 = 0x21364f;
/// Behind rows that are marked.
pub const MARKED: u32 = 0x221d30;
/// Behind text that was searched for.
pub const MATCH: u32 = 0x57491c;
pub const SELECTED_INACTIVE: u32 = 0x26292f;

pub const TEXT: u32 = 0xd6dae2;
pub const MUTED: u32 = 0x838b9a;
/// Less than muted, for what is only there to separate.
pub const FAINT: u32 = 0x4a4f59;

/// `color` halfway into the background, for what is of the past.
pub fn fade(color: u32) -> u32 {
    let part = |shift: u32| {
        let (from, to) = ((color >> shift) & 0xff, (BACKGROUND >> shift) & 0xff);
        (from + to).div_ceil(2) << shift
    };
    part(16) | part(8) | part(0)
}

/// The color of what uses `used` out of `limit`, once that is near the whole: yellow from 70%,
/// red from 90%.
pub fn load_color(used: f64, limit: f64) -> Option<u32> {
    match used / limit {
        share if share >= 0.9 => Some(RED),
        share if share >= 0.7 => Some(YELLOW),
        _ => None,
    }
}
pub const LINE_NUMBER: u32 = 0x515762;
pub const ACCENT: u32 = 0x6cb0f5;
pub const TEAL: u32 = 0x5fc9c0;
pub const ORANGE: u32 = 0xe8a26a;
pub const PURPLE: u32 = 0xb794f6;
pub const PINK: u32 = 0xe58fb8;
pub const GREEN: u32 = 0x8ccf7e;
pub const YELLOW: u32 = 0xe5c76b;
pub const RED: u32 = 0xef7177;

pub const MONO_SIZE: f32 = 12.0;
/// The advance of one character of the monospace font at [`MONO_SIZE`].
pub const MONO_ADVANCE: f32 = 7.25;

#[cfg(target_os = "macos")]
pub const MONO: &str = "Menlo";
#[cfg(target_os = "windows")]
pub const MONO: &str = "Consolas";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub const MONO: &str = "DejaVu Sans Mono";
