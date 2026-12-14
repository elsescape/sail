//! The GPUI interface.

mod commands;
mod components;
mod detail;
mod logs;
mod manifest;
pub(crate) mod menus;
mod resource_style;
mod session;
mod terminal;
mod text_view;
mod theme;
mod workspace;

pub use commands::{Quit, bind_keys};
pub use menus::set_menus;
pub use theme::{apply as apply_theme, apply_mono, load_fonts};
pub use workspace::{Workspace, ask_before_quitting, open_window, restore_windows, titlebar};
