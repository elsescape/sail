//! The icon and color of each kind of resource.

use super::theme;
use crate::{assets::Icon, k8s::Resource};

pub fn resource_icon(resource: &Resource) -> (Icon, u32) {
    match resource.plural.as_str() {
        "pods" => (Icon::Box, theme::ACCENT),
        "containers" => (Icon::Container, theme::ACCENT),
        "deployments" => (Icon::Layers, theme::ACCENT),
        "statefulsets" => (Icon::Database, theme::ACCENT),
        "daemonsets" => (Icon::Copy, theme::ACCENT),
        "jobs" => (Icon::Play, theme::ACCENT),
        "cronjobs" => (Icon::Calendar, theme::ACCENT),
        "replicasets" => (Icon::Replicas, theme::ACCENT),
        "horizontalpodautoscalers" => (Icon::Gauge, theme::ACCENT),
        "services" => (Icon::Network, theme::TEAL),
        "ingresses" => (Icon::Globe, theme::TEAL),
        "endpointslices" | "endpoints" => (Icon::Split, theme::TEAL),
        "configmaps" => (Icon::Config, theme::YELLOW),
        "secrets" => (Icon::Key, theme::YELLOW),
        "serviceaccounts" => (Icon::User, theme::YELLOW),
        "persistentvolumeclaims" => (Icon::Cylinder, theme::PURPLE),
        "persistentvolumes" => (Icon::HardDrive, theme::PURPLE),
        "namespaces" => (Icon::Folder, theme::PINK),
        "nodes" => (Icon::Server, theme::PINK),
        "events" => (Icon::Bell, theme::PINK),
        "releases" if resource.is_releases() => (Icon::Package, theme::ORANGE),
        "applications" if resource.group == "argoproj.io" => (Icon::App, theme::GREEN),
        "applicationsets" if resource.group == "argoproj.io" => (Icon::Grid, theme::GREEN),
        _ => (Icon::Puzzle, theme::MUTED),
    }
}

/// The color of a section of the explorer, matching the icons in it.
pub fn section_color(section: &str) -> u32 {
    match section {
        "Workloads" => theme::ACCENT,
        "Network" => theme::TEAL,
        "Config" => theme::YELLOW,
        "Storage" => theme::PURPLE,
        "Helm" => theme::ORANGE,
        "Argo CD" => theme::GREEN,
        _ => theme::PINK,
    }
}

/// A color for a cluster, so that tabs of different clusters are easy to tell apart.
pub fn cluster_color(context: &str) -> u32 {
    const COLORS: [u32; 6] = [
        theme::ACCENT,
        theme::TEAL,
        theme::YELLOW,
        theme::ORANGE,
        theme::PURPLE,
        theme::PINK,
    ];
    let hash = context.bytes().fold(0, |hash: usize, byte| {
        hash.wrapping_mul(31).wrapping_add(byte.into())
    });
    COLORS[hash % COLORS.len()]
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
