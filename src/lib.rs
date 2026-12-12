//! Sail is a multi-tab desktop viewer for Kubernetes clusters.

pub mod assets;
pub mod diff;
pub mod k8s;
pub mod settings;
#[cfg(unix)]
pub mod shell_env;
pub mod ui;
pub mod update;
