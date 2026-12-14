use anyhow::{Context as _, Result};

use super::kubeconfig;

/// A context from the user's kubeconfig.
#[derive(Clone, Debug)]
pub struct ContextEntry {
    pub name: String,
    pub cluster: String,
    pub current: bool,
}

/// Reads the available contexts, with the current one first.
pub fn load_contexts() -> Result<Vec<ContextEntry>> {
    // Files may have been added, changed or removed since.
    let config = kubeconfig::reload()
        .merged()
        .context("cannot read kubeconfig")?;
    let current = config.current_context.unwrap_or_default();
    let mut contexts: Vec<_> = config
        .contexts
        .into_iter()
        .map(|context| ContextEntry {
            current: context.name == current,
            cluster: context.context.map(|c| c.cluster).unwrap_or_default(),
            name: context.name,
        })
        .collect();
    contexts.sort_by(|a, b| b.current.cmp(&a.current).then_with(|| a.name.cmp(&b.name)));
    Ok(contexts)
}
