//! Kubernetes access: contexts, discovery, tables and `kubectl` text output.
//!
//! Everything here is read-only and independent of the UI.

mod cluster;
mod resource;
mod runtime;
mod table;

pub use cluster::{Cluster, ContextEntry, ListQuery, ObjectRef, load_contexts};
pub use resource::{CATALOG, Resource, parse_discovery};
pub use runtime::spawn;
pub use table::{Row, SortOrder, Table};
