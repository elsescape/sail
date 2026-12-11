//! Reusable building blocks that know nothing about Kubernetes.

pub mod dialog;
mod fuzzy;
mod icon;
mod icon_button;
pub mod menu;
pub mod picker;
mod tab;
pub mod text_input;
mod tooltip;

pub use icon::icon;
pub use icon_button::icon_button;
pub use tab::tab;
pub use tooltip::tooltip;
