//! Sail is a multi-tab desktop viewer for Kubernetes clusters.

pub mod assets;
pub mod k8s;
#[cfg(unix)]
pub mod shell_env;
pub mod ui;
