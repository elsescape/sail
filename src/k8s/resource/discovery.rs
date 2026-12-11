use serde::Deserialize;

use super::Resource;

#[derive(Deserialize)]
struct GroupList {
    #[serde(default)]
    items: Vec<Group>,
}

#[derive(Deserialize)]
struct Group {
    #[serde(default)]
    metadata: GroupMetadata,
    #[serde(default)]
    versions: Vec<Version>,
}

#[derive(Default, Deserialize)]
struct GroupMetadata {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct Version {
    version: String,
    #[serde(default)]
    resources: Vec<DiscoveredResource>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiscoveredResource {
    resource: String,
    #[serde(default)]
    response_kind: ResponseKind,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    singular_resource: String,
    #[serde(default)]
    verbs: Vec<String>,
    #[serde(default)]
    short_names: Vec<String>,
}

#[derive(Default, Deserialize)]
struct ResponseKind {
    #[serde(default)]
    kind: String,
}

/// Parses an aggregated discovery document into its listable resources.
///
/// Versions come in the server's order of preference, so the first one serving a resource wins.
pub fn parse_discovery(json: &str) -> serde_json::Result<Vec<Resource>> {
    let groups: GroupList = serde_json::from_str(json)?;
    let mut resources: Vec<Resource> = Vec::new();
    for group in groups.items {
        let first_in_group = resources.len();
        for version in group.versions {
            for found in version.resources {
                let listable = found.verbs.iter().any(|verb| verb == "list");
                let known = resources[first_in_group..]
                    .iter()
                    .any(|resource| resource.plural == found.resource);
                if !listable || known {
                    continue;
                }
                resources.push(Resource {
                    group: group.metadata.name.clone(),
                    version: version.version.clone(),
                    singular: if found.singular_resource.is_empty() {
                        found.response_kind.kind.to_lowercase()
                    } else {
                        found.singular_resource
                    },
                    plural: found.resource,
                    kind: found.response_kind.kind,
                    short_names: found.short_names,
                    namespaced: found.scope == "Namespaced",
                });
            }
        }
    }
    Ok(resources)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_keeps_preferred_listable_resources() {
        let json = r#"{"items":[{"metadata":{"name":"example.com"},"versions":[
            {"version":"v2","resources":[
                {"resource":"widgets","responseKind":{"kind":"Widget"},"scope":"Namespaced",
                 "singularResource":"widget","verbs":["get","list"],"shortNames":["wd"]},
                {"resource":"reviews","responseKind":{"kind":"Review"},"scope":"Cluster","verbs":["create"]}]},
            {"version":"v1","resources":[
                {"resource":"widgets","responseKind":{"kind":"Widget"},"scope":"Namespaced","verbs":["list"]},
                {"resource":"gears","responseKind":{"kind":"Gear"},"scope":"Cluster","verbs":["list"]}]}
        ]}]}"#;
        let resources = parse_discovery(json).unwrap();
        let summary: Vec<_> = resources
            .iter()
            .map(|r| (r.plural.as_str(), r.version.as_str(), r.namespaced))
            .collect();
        assert_eq!(summary, [("widgets", "v2", true), ("gears", "v1", false)]);
        assert_eq!(resources[0].short_names, ["wd"]);
        assert_eq!(resources[1].singular, "gear");
    }
}
