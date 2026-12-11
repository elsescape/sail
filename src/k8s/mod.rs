//! Kubernetes access: contexts, discovery, tables and `kubectl` text output.
//!
//! Everything here is independent of the UI, and read-only except for [`Change`] and [`ShellCommand`].

mod change;
mod cluster;
mod container;
mod context;
mod kubectl;
mod query;
mod resource;
mod runtime;
mod secret;
mod selector;
mod shell;
mod table;

pub use change::Change;
pub use cluster::Cluster;
pub use context::{ContextEntry, load_contexts};
pub use query::{ListQuery, ObjectRef};
pub use resource::{CATALOG, CatalogEntry, Resource};
pub use runtime::spawn;
pub use shell::ShellCommand;
pub use table::{Row, SortOrder, Table};
