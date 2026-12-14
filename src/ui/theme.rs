//! Colors, fonts and sizes.

use std::{
    ops::RangeInclusive,
    sync::{
        PoisonError, RwLock, RwLockReadGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui::{App, Rems, SharedString, WindowAppearance, px, rems};

use crate::settings::{self, ThemeChoice};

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

/// Every color of the interface, for one theme.
#[derive(Debug, PartialEq, Eq)]
pub struct Palette {
    /// Behind the window, its bars and what is typed in.
    pub background: u32,
    /// Behind the panes.
    pub panel: u32,
    /// Behind what is drawn over the panes, such as popups and menus.
    pub elevated: u32,
    pub border: u32,
    pub hover: u32,
    pub selected: u32,
    /// Behind the selection of a pane that is not focused.
    pub selected_inactive: u32,
    /// Behind rows that are marked.
    pub marked: u32,
    /// Behind text that was searched for.
    pub search_match: u32,
    /// Over the window, behind a popup, with its opacity: `0xRRGGBBAA`.
    pub scrim: u32,

    pub text: u32,
    pub muted: u32,
    /// Less than muted, for what is only there to separate.
    pub faint: u32,
    pub line_number: u32,

    pub accent: u32,
    pub teal: u32,
    pub orange: u32,
    pub purple: u32,
    pub pink: u32,
    pub green: u32,
    pub yellow: u32,
    pub red: u32,

    /// The 16 colors that programs in a shell name, from black to bright white.
    pub ansi: [u32; 16],
    /// The brightest text of a shell.
    pub bright_foreground: u32,
}

pub const DARK: Palette = Palette {
    background: 0x0e0f11,
    panel: 0x141518,
    elevated: 0x1c1e22,
    border: 0x2a2c32,
    hover: 0x202227,
    selected: 0x21364f,
    selected_inactive: 0x26292f,
    marked: 0x221d30,
    search_match: 0x57491c,
    scrim: 0x0000_0066,

    text: 0xd6dae2,
    muted: 0x838b9a,
    faint: 0x4a4f59,
    line_number: 0x515762,

    accent: 0x6cb0f5,
    teal: 0x5fc9c0,
    orange: 0xe8a26a,
    purple: 0xb794f6,
    pink: 0xe58fb8,
    green: 0x8ccf7e,
    yellow: 0xe5c76b,
    red: 0xef7177,

    ansi: [
        0x3b3f49, 0xef7177, 0x8ccf7e, 0xe5c76b, 0x6cb0f5, 0xb794f6, 0x5fc9c0, 0xd6dae2, //
        0x646b79, 0xff8f94, 0xa8e39b, 0xf7dc8c, 0x93c7fb, 0xcdb4fb, 0x86dfd7, 0xffffff,
    ],
    bright_foreground: 0xffffff,
};

pub const LIGHT: Palette = Palette {
    background: 0xf2f3f5,
    panel: 0xfbfbfc,
    elevated: 0xffffff,
    border: 0xd9dce1,
    hover: 0xe8eaee,
    selected: 0xd4e5fa,
    selected_inactive: 0xe2e5ea,
    marked: 0xebe3f9,
    search_match: 0xf8e08e,
    scrim: 0x0000_0033,

    text: 0x1f2328,
    muted: 0x5f6773,
    faint: 0xb3b8c1,
    line_number: 0xa2a8b2,

    accent: 0x2b74c9,
    teal: 0x13857b,
    orange: 0xb35c14,
    purple: 0x7a4bc8,
    pink: 0xbb3d7c,
    green: 0x2d8a3b,
    yellow: 0x946800,
    red: 0xcd3341,

    ansi: [
        0x24292f, 0xcd3341, 0x2d8a3b, 0x946800, 0x2b74c9, 0x7a4bc8, 0x13857b, 0x6e7781, //
        0x57606a, 0xe0525e, 0x3c9e4b, 0xb08400, 0x4a90e0, 0x9466dd, 0x23a194, 0x8c959f,
    ],
    bright_foreground: 0x000000,
};

/// Whether the light theme is the one in use.
static LIGHT_IN_USE: AtomicBool = AtomicBool::new(false);

/// The colors of the theme in use.
pub fn colors() -> &'static Palette {
    if LIGHT_IN_USE.load(Ordering::Relaxed) {
        &LIGHT
    } else {
        &DARK
    }
}

/// Uses the theme that the settings, and the system for them, now call for, in every window.
pub fn apply(cx: &mut App) {
    let light = is_light(settings::theme(cx), cx.window_appearance());
    if LIGHT_IN_USE.swap(light, Ordering::Relaxed) != light {
        cx.refresh_windows();
    }
}

fn is_light(choice: ThemeChoice, system: WindowAppearance) -> bool {
    match choice {
        ThemeChoice::System => matches!(
            system,
            WindowAppearance::Light | WindowAppearance::VibrantLight
        ),
        ThemeChoice::Light => true,
        ThemeChoice::Dark => false,
    }
}

/// `color` halfway into the background, for what is of the past.
pub fn fade(color: u32) -> u32 {
    let background = colors().background;
    let part = |shift: u32| {
        let (from, to) = ((color >> shift) & 0xff, (background >> shift) & 0xff);
        (from + to).div_ceil(2) << shift
    };
    part(16) | part(8) | part(0)
}

/// The color of what uses `used` out of `limit`, once that is near the whole: yellow from 70%,
/// red from 90%.
pub fn load_color(used: f64, limit: f64) -> Option<u32> {
    match used / limit {
        share if share >= 0.9 => Some(colors().red),
        share if share >= 0.7 => Some(colors().yellow),
        _ => None,
    }
}

/// The usual size of the font of data, at a zoom of 1.
pub const MONO_SIZE: f32 = 12.0;
/// The sizes it may have.
pub const MONO_SIZES: RangeInclusive<f32> = 10.0..=18.0;

/// A font of data to choose from.
pub struct MonoFont {
    /// As people know it.
    pub label: &'static str,
    /// As its files name it.
    pub family: &'static str,
}

/// The fonts of data: those that come with Sail, the same everywhere, then the one of the system.
pub const MONO_FONTS: &[MonoFont] = &[
    MonoFont {
        // Without ligatures, which would join characters of names and values.
        label: "JetBrains Mono",
        family: "JetBrains Mono NL",
    },
    MonoFont {
        label: "Source Code Pro",
        family: "Source Code Pro",
    },
    #[cfg(target_os = "macos")]
    MonoFont {
        label: "Menlo",
        family: "Menlo",
    },
    #[cfg(target_os = "windows")]
    MonoFont {
        label: "Consolas",
        family: "Consolas",
    },
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    MonoFont {
        label: "DejaVu Sans Mono",
        family: "DejaVu Sans Mono",
    },
];

/// The usual font of data.
pub const MONO: &str = MONO_FONTS[0].family;

/// Makes the fonts that come with Sail available.
pub fn load_fonts(cx: &mut App) {
    if let Err(error) = cx.text_system().add_fonts(crate::assets::fonts()) {
        eprintln!("cannot load the fonts of Sail: {error}");
    }
}

/// The font of data in use, its size and the advance of one of its characters.
struct Mono {
    font: SharedString,
    size: f32,
    advance: f32,
}

static MONO_IN_USE: RwLock<Mono> = RwLock::new(Mono {
    font: SharedString::new_static(MONO),
    size: MONO_SIZE,
    advance: 7.25,
});

fn mono_in_use() -> RwLockReadGuard<'static, Mono> {
    MONO_IN_USE.read().unwrap_or_else(PoisonError::into_inner)
}

/// The font of everything but the chrome of the interface: names, values, YAML, logs and shells.
pub fn mono() -> SharedString {
    mono_in_use().font.clone()
}

/// The size of [`mono`], at a zoom of 1.
pub fn mono_size() -> f32 {
    mono_in_use().size
}

/// The advance of one character of [`mono`], at a zoom of 1.
pub fn mono_advance() -> f32 {
    mono_in_use().advance
}

/// How much bigger lines of [`mono`] are than at its usual size.
pub fn mono_scale() -> f32 {
    mono_size() / MONO_SIZE
}

/// Uses the font of data that the settings say.
pub fn apply_mono(cx: &mut App) {
    let size = settings::mono_size(cx)
        .unwrap_or(MONO_SIZE)
        .clamp(*MONO_SIZES.start(), *MONO_SIZES.end());
    let chosen = settings::mono_font(cx);
    let known = MONO_FONTS
        .iter()
        .find(|it| chosen.as_deref() == Some(it.family));
    let font = SharedString::new_static(known.map_or(MONO, |it| it.family));
    let text = cx.text_system();
    let id = text.resolve_font(&gpui::font(font.clone()));
    let advance = text.ch_advance(id, px(size)).map_or(size * 0.6, f32::from);
    let mono = Mono {
        font,
        size,
        advance,
    };
    *MONO_IN_USE.write().unwrap_or_else(PoisonError::into_inner) = mono;
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_system_unless_told_otherwise() {
        use WindowAppearance::*;
        assert!(is_light(ThemeChoice::System, VibrantLight));
        assert!(!is_light(ThemeChoice::System, Dark));
        assert!(is_light(ThemeChoice::Light, Dark));
        assert!(!is_light(ThemeChoice::Dark, Light));
    }

    #[test]
    fn shells_name_the_colors_of_the_theme() {
        for palette in [&DARK, &LIGHT] {
            let named = [palette.red, palette.green, palette.yellow, palette.accent];
            assert_eq!(palette.ansi[1..5], named);
            assert_eq!(palette.ansi[5..7], [palette.purple, palette.teal]);
        }
    }
}
