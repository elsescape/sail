//! The GPUI interface.

mod commands;
mod components;
mod detail;
mod resource_style;
mod session;
mod theme;
mod workspace;

pub use commands::{Quit, bind_keys};
pub use workspace::Workspace;
