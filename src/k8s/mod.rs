//! Kubernetes access: contexts, discovery, tables and `kubectl` text output.
//!
//! Everything here is read-only and independent of the UI.

mod cluster;
mod context;
mod query;
mod resource;
mod runtime;
mod secret;
mod selector;
mod table;

pub use cluster::Cluster;
pub use context::{ContextEntry, load_contexts};
pub use query::{ListQuery, ObjectRef};
pub use resource::{CATALOG, CatalogEntry, Resource};
pub use runtime::spawn;
pub use table::{Row, SortOrder, Table};
