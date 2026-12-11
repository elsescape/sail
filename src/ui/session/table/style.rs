use crate::{
    k8s::{Row, Table},
    ui::theme,
};

/// Colors a row by its health, judging by the status and ready columns.
pub fn row_color(table: &Table, row: &Row) -> u32 {
    let cell = |name| table.column(name).and_then(|ix| row.cells.get(ix));
    let status = ["STATUS", "PHASE", "TYPE"]
        .into_iter()
        .find_map(cell)
        .map_or("", String::as_str);
    match status {
        "Running" | "Ready" | "Active" | "Bound" | "Available" | "Normal" => {
            // Some replicas or containers are not ready yet.
            let ready = cell("READY").and_then(|ready| ready.split_once('/'));
            match ready {
                Some((ready, wanted)) if ready != wanted => theme::YELLOW,
                _ => theme::TEXT,
            }
        }
        "Completed" | "Complete" | "Succeeded" | "Released" => theme::MUTED,
        "Pending" | "ContainerCreating" | "PodInitializing" | "Terminating" | "Warning" => {
            theme::YELLOW
        }
        status
            if [
                "Error",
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
            theme::RED
        }
        "" => match cell("READY").and_then(|ready| ready.split_once('/')) {
            Some((ready, wanted)) if ready != wanted => theme::YELLOW,
            _ => theme::TEXT,
        },
        _ => theme::TEXT,
    }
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
    fn colors_rows_by_health() {
        assert_eq!(color("Ready Status", "1/1 Running"), theme::TEXT);
        assert_eq!(color("Ready Status", "0/1 Running"), theme::YELLOW);
        assert_eq!(color("Ready Status", "0/1 CrashLoopBackOff"), theme::RED);
        assert_eq!(color("Ready Status", "0/1 Completed"), theme::MUTED);
        assert_eq!(color("Name Ready", "web 1/3"), theme::YELLOW);
        assert_eq!(color("Name Status", "n1 NotReady"), theme::RED);
        assert_eq!(color("Name Type", "svc ClusterIP"), theme::TEXT);
    }
}
