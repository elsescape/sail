//! Kubernetes access: contexts, discovery, tables and `kubectl` text output.
//!
//! Everything here is independent of the UI, and read-only except for [`Change`] and [`ShellCommand`].

mod age;
mod argo;
mod change;
mod cluster;
mod container;
mod context;
mod edit;
mod event;
mod forward;
mod helm;
pub mod kubeconfig;
mod kubectl;
mod logs;
mod owner;
mod process;
mod quantity;
mod query;
mod resource;
mod runtime;
mod secret;
mod selector;
mod shell;
mod table;
mod table_watch;
pub mod tunnel;
mod usage;

pub use argo::ERRORS as ARGO_ERRORS;
pub use change::Change;
pub use cluster::Cluster;
pub use context::{ContextEntry, load_contexts};
pub use edit::{Draft, Edit};
pub use event::Event;
pub use forward::{Forward, ForwardStatus, Port, PortPair};
pub use logs::{LogEvent, LogOptions, LogRange, LogStream};
pub use owner::Owner;
pub use process::kill_all;
pub use quantity::{format_cpu, format_memory, parse_quantity};
pub use query::{ListQuery, ObjectRef};
pub use resource::{CATALOG, CatalogEntry, Resource};
pub use runtime::spawn;
pub use shell::ShellCommand;
pub use table::{Row, SortOrder, Table};
pub use table_watch::TableWatch;
pub use usage::{Meter, Metrics, Part, Usage};
