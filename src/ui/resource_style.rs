//! The icon and color of each kind of resource.

use super::theme;
use crate::{assets::Icon, k8s::Resource};

pub fn resource_icon(resource: &Resource) -> (Icon, u32) {
    match resource.plural.as_str() {
        "pods" => (Icon::Box, theme::colors().accent),
        "containers" => (Icon::Container, theme::colors().accent),
        "deployments" => (Icon::Layers, theme::colors().accent),
        "statefulsets" => (Icon::Database, theme::colors().accent),
        "daemonsets" => (Icon::Copy, theme::colors().accent),
        "jobs" => (Icon::Play, theme::colors().accent),
        "cronjobs" => (Icon::Calendar, theme::colors().accent),
        "replicasets" => (Icon::Replicas, theme::colors().accent),
        "horizontalpodautoscalers" => (Icon::Gauge, theme::colors().accent),
        "services" => (Icon::Network, theme::colors().teal),
        "ingresses" => (Icon::Globe, theme::colors().teal),
        "endpointslices" | "endpoints" => (Icon::Split, theme::colors().teal),
        "configmaps" => (Icon::Config, theme::colors().yellow),
        "secrets" => (Icon::Key, theme::colors().yellow),
        "serviceaccounts" => (Icon::User, theme::colors().yellow),
        "persistentvolumeclaims" => (Icon::Cylinder, theme::colors().purple),
        "persistentvolumes" => (Icon::HardDrive, theme::colors().purple),
        "namespaces" => (Icon::Folder, theme::colors().pink),
        "nodes" => (Icon::Server, theme::colors().pink),
        "events" => (Icon::Bell, theme::colors().pink),
        "releases" if resource.is_releases() => (Icon::Package, theme::colors().orange),
        "applications" if resource.group == "argoproj.io" => (Icon::App, theme::colors().green),
        "applicationsets" if resource.group == "argoproj.io" => (Icon::Grid, theme::colors().green),
        _ => (Icon::Puzzle, theme::colors().muted),
    }
}

/// The color of a section of the explorer, matching the icons in it.
pub fn section_color(section: &str) -> u32 {
    match section {
        "Workloads" => theme::colors().accent,
        "Network" => theme::colors().teal,
        "Config" => theme::colors().yellow,
        "Storage" => theme::colors().purple,
        "Helm" => theme::colors().orange,
        "Argo CD" => theme::colors().green,
        _ => theme::colors().pink,
    }
}

/// A color for a cluster, so that tabs of different clusters are easy to tell apart.
pub fn cluster_color(context: &str) -> u32 {
    let palette = theme::colors();
    let colors = [
        palette.accent,
        palette.teal,
        palette.yellow,
        palette.orange,
        palette.purple,
        palette.pink,
    ];
    let hash = context.bytes().fold(0, |hash: usize, byte| {
        hash.wrapping_mul(31).wrapping_add(byte.into())
    });
    colors[hash % colors.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::k8s::CATALOG;

    #[test]
    fn explorer_resources_have_icons_in_their_section_color() {
        for entry in CATALOG {
            let (icon, color) = resource_icon(&entry.resource());
            assert_ne!(icon, Icon::Puzzle, "{}", entry.label);
            assert_eq!(color, section_color(entry.section), "{}", entry.label);
        }
    }
}
