use std::collections::BTreeMap;

use anyhow::{Result, bail};
use serde::Deserialize;

/// The label selector of a workload or service, or `None` if it selects nothing.
pub fn parse_pod_selector(json: &str) -> Result<Option<String>> {
    #[derive(Deserialize)]
    struct Object {
        spec: Spec,
    }
    #[derive(Deserialize)]
    struct Spec {
        selector: Option<Selector>,
    }
    // Services hold a plain label map; workloads hold a structured selector.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Selector {
        Structured(Structured),
        Labels(BTreeMap<String, String>),
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Structured {
        #[serde(default)]
        match_labels: BTreeMap<String, String>,
        #[serde(default)]
        match_expressions: Vec<Expression>,
    }
    #[derive(Deserialize)]
    struct Expression {
        key: String,
        operator: String,
        #[serde(default)]
        values: Vec<String>,
    }

    let equals = |labels: BTreeMap<String, String>| {
        labels
            .into_iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
    };
    let terms = match serde_json::from_str::<Object>(json)?.spec.selector {
        None => Vec::new(),
        Some(Selector::Labels(labels)) => equals(labels),
        Some(Selector::Structured(selector)) => {
            let mut terms = equals(selector.match_labels);
            for Expression {
                key,
                operator,
                values,
            } in selector.match_expressions
            {
                let values = values.join(",");
                terms.push(match operator.as_str() {
                    "In" => format!("{key} in ({values})"),
                    "NotIn" => format!("{key} notin ({values})"),
                    "Exists" => key,
                    "DoesNotExist" => format!("!{key}"),
                    other => bail!("unknown selector operator {other}"),
                });
            }
            terms
        }
    };
    Ok((!terms.is_empty()).then(|| terms.join(",")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors_of_workloads_and_services() {
        let deployment = r#"{"spec":{"selector":{"matchLabels":{"app":"a"},
            "matchExpressions":[{"key":"env","operator":"In","values":["x","y"]},
                                {"key":"old","operator":"DoesNotExist"}]}}}"#;
        assert_eq!(
            parse_pod_selector(deployment).unwrap().as_deref(),
            Some("app=a,env in (x,y),!old")
        );
        let service = r#"{"spec":{"selector":{"app":"a","tier":"b"}}}"#;
        assert_eq!(
            parse_pod_selector(service).unwrap().as_deref(),
            Some("app=a,tier=b")
        );
        assert_eq!(parse_pod_selector(r#"{"spec":{}}"#).unwrap(), None);
    }
}
