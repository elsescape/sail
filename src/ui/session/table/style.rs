use crate::{
    k8s::{ARGO_ERRORS, Row, Table, parse_quantity},
    ui::theme,
};

/// Colors a row by its health, judging by the status and ready columns.
pub fn row_color(table: &Table, row: &Row) -> u32 {
    let cell = |name| table.column(name).and_then(|ix| row.cells.get(ix));
    if cell(ARGO_ERRORS).is_some_and(|error| !error.is_empty()) {
        return theme::colors().red;
    }
    if let Some(health) = cell("HEALTH STATUS") {
        return argo_color(health, cell("SYNC STATUS").map_or("", String::as_str));
    }
    let status = ["STATUS", "PHASE", "TYPE"]
        .into_iter()
        .find_map(cell)
        .map_or("", String::as_str);
    match status {
        "Running" | "Ready" | "Active" | "Bound" | "Available" | "Normal" => {
            // Some replicas or containers are not ready yet.
            let ready = cell("READY").and_then(|ready| ready.split_once('/'));
            match ready {
                Some((ready, wanted)) if ready != wanted => theme::colors().yellow,
                _ => theme::colors().text,
            }
        }
        "Completed" | "Complete" | "Succeeded" | "Released" | "superseded" | "uninstalled" => {
            theme::colors().muted
        }
        // Those of Helm releases.
        "failed" => theme::colors().red,
        status if status.starts_with("pending-") || status == "uninstalling" => {
            theme::colors().yellow
        }
        status if status.contains("SchedulingDisabled") && !status.contains("NotReady") => {
            theme::colors().yellow
        }
        "Pending" | "ContainerCreating" | "PodInitializing" | "Terminating" | "Warning" => {
            theme::colors().yellow
        }
        status
            if [
                // Also `ErrImagePull` and the like.
                "Err",
                "BackOff",
                "Failed",
                "NotReady",
                "Evicted",
                "OOMKilled",
                "Lost",
            ]
            .iter()
            .any(|bad| status.contains(bad)) =>
        {
            theme::colors().red
        }
        "" => match cell("READY").and_then(|ready| ready.split_once('/')) {
            Some((ready, wanted)) if ready != wanted => theme::colors().yellow,
            _ => theme::colors().text,
        },
        _ => theme::colors().text,
    }
}

/// The color of an Argo CD application, by how healthy it is and whether it is as in Git.
fn argo_color(health: &str, sync: &str) -> u32 {
    match (health, sync) {
        ("Degraded" | "Missing", _) => theme::colors().red,
        ("Progressing", _) | (_, "OutOfSync" | "Unknown") => theme::colors().yellow,
        ("Suspended", _) => theme::colors().muted,
        _ => theme::colors().text,
    }
}

/// Whether something about a row is not as it should be.
pub fn is_faulty(table: &Table, row: &Row) -> bool {
    let color = row_color(table, row);
    color == theme::colors().yellow || color == theme::colors().red
}

/// Colors one cell of a row whose overall color is `health`.
pub fn cell_color(column: &str, cell: &str, health: u32) -> u32 {
    // Trouble should stand out across the whole row.
    if health != theme::colors().text {
        return health;
    }
    match column {
        "NAMESPACE" => theme::colors().teal,
        "STATUS" | "PHASE" | "SYNC STATUS" | "HEALTH STATUS" => theme::colors().green,
        "CPU" | "%CPU" => load_color(cell).unwrap_or(theme::colors().accent),
        "MEM" | "%MEM" => load_color(cell).unwrap_or(theme::colors().teal),
        "READY" if cell.contains('/') => theme::colors().green,
        "RESTARTS" if !cell.starts_with('0') => theme::colors().orange,
        "NODE" | "IP" | "PORTS" | "CLUSTER-IP" | "EXTERNAL-IP" | "INTERNAL-IP" | "PORT(S)"
        | "HOSTS" | "ADDRESS" => theme::colors().purple,
        "RESTARTS" | "AGE" | "LAST SEEN" | "DURATION" => theme::colors().muted,
        _ if matches!(cell, "<none>" | "<unset>" | "<unknown>" | "") => theme::colors().muted,
        _ => theme::colors().text,
    }
}

/// The color of an amount such as `1.5/4`, `3Gi/4Gi` or `75%`, when it is near all there is.
fn load_color(cell: &str) -> Option<u32> {
    if let Some(percent) = cell.strip_suffix('%') {
        let percent = percent.parse().ok()?;
        return theme::load_color(percent, 100.);
    }
    let (used, of) = cell.split_once('/')?;
    let used = if used == "<1m" {
        0.
    } else {
        parse_quantity(used)?
    };
    let of = parse_quantity(of).filter(|of| *of > 0.)?;
    theme::load_color(used, of)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(columns: &str, cells: &str) -> u32 {
        let json = serde_json::json!({
            "kind": "Table",
            "columnDefinitions": columns.split(' ').map(|name| serde_json::json!({"name": name})).collect::<Vec<_>>(),
            "rows": [{ "cells": cells.split(' ').collect::<Vec<_>>() }],
        });
        let table = Table::parse(&json.to_string(), false).unwrap();
        row_color(&table, &table.rows[0])
    }

    #[test]
    fn colors_cells_unless_the_row_is_unhealthy() {
        assert_eq!(
            cell_color("STATUS", "Running", theme::colors().text),
            theme::colors().green
        );
        assert_eq!(
            cell_color("RESTARTS", "0", theme::colors().text),
            theme::colors().muted
        );
        assert_eq!(
            cell_color("RESTARTS", "3 (1d ago)", theme::colors().text),
            theme::colors().orange
        );
        assert_eq!(
            cell_color("AGE", "3d", theme::colors().red),
            theme::colors().red
        );
    }

    #[test]
    fn colors_usage_by_how_near_it_is_to_all_there_is() {
        assert_eq!(
            cell_color("CPU", "359m/7.91", theme::colors().text),
            theme::colors().accent
        );
        assert_eq!(
            cell_color("CPU", "250m", theme::colors().text),
            theme::colors().accent
        );
        assert_eq!(
            cell_color("CPU", "6/7.91", theme::colors().text),
            theme::colors().yellow
        );
        assert_eq!(
            cell_color("MEM", "1.86Gi/29.8Gi", theme::colors().text),
            theme::colors().teal
        );
        assert_eq!(
            cell_color("MEM", "58Gi/60.7Gi", theme::colors().text),
            theme::colors().red
        );
        assert_eq!(
            cell_color("MEM", "1Gi/0", theme::colors().text),
            theme::colors().teal
        );
        assert_eq!(
            cell_color("%CPU", "<1%", theme::colors().text),
            theme::colors().accent
        );
        assert_eq!(
            cell_color("%CPU", "75%", theme::colors().text),
            theme::colors().yellow
        );
        assert_eq!(
            cell_color("%MEM", "95%", theme::colors().text),
            theme::colors().red
        );
    }

    #[test]
    fn colors_rows_by_health() {
        assert_eq!(color("Ready Status", "1/1 Running"), theme::colors().text);
        assert_eq!(color("Ready Status", "0/1 Running"), theme::colors().yellow);
        assert_eq!(
            color("Ready Status", "0/1 CrashLoopBackOff"),
            theme::colors().red
        );
        assert_eq!(
            color("Ready Status", "0/1 ErrImagePull"),
            theme::colors().red
        );
        assert_eq!(
            color("Ready Status", "0/1 Completed"),
            theme::colors().muted
        );
        assert_eq!(color("Name Ready", "web 1/3"), theme::colors().yellow);
        assert_eq!(color("Name Status", "n1 NotReady"), theme::colors().red);
        assert_eq!(
            color("Name Status", "n1 Ready,SchedulingDisabled"),
            theme::colors().yellow
        );
        assert_eq!(color("Name Type", "svc ClusterIP"), theme::colors().text);
    }

    #[test]
    fn colors_argo_cd_applications() {
        assert_eq!(argo_color("Healthy", "Synced"), theme::colors().text);
        assert_eq!(argo_color("Healthy", "OutOfSync"), theme::colors().yellow);
        assert_eq!(argo_color("Degraded", "Synced"), theme::colors().red);
        assert_eq!(argo_color("Suspended", "Synced"), theme::colors().muted);
    }
}
