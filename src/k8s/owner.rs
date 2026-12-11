//! What objects belong to.

use anyhow::Result;
use serde::Deserialize;

/// What an object belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub kind: String,
    pub group: String,
    pub name: String,
}

/// Reads the owner of an object, if it has one.
pub(super) fn parse_owner(json: &str) -> Result<Option<Owner>> {
    #[derive(Deserialize)]
    struct Object {
        metadata: Metadata,
    }
    #[derive(Deserialize)]
    struct Metadata {
        #[serde(default, rename = "ownerReferences")]
        owners: Vec<Reference>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Reference {
        api_version: String,
        kind: String,
        name: String,
    }
    let Object { metadata } = serde_json::from_str(json)?;
    let owner = metadata.owners.into_iter().next();
    Ok(owner.map(|owner| Owner {
        kind: owner.kind,
        group: owner
            .api_version
            .split_once('/')
            .map_or_else(String::new, |(group, _)| group.into()),
        name: owner.name,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_owners() {
        let json = r#"{"metadata":{"ownerReferences":[
            {"apiVersion":"apps/v1","kind":"ReplicaSet","name":"web-1"}]}}"#;
        let owner = parse_owner(json).unwrap().unwrap();
        assert_eq!(
            (
                owner.group.as_str(),
                owner.kind.as_str(),
                owner.name.as_str()
            ),
            ("apps", "ReplicaSet", "web-1")
        );
        assert_eq!(parse_owner(r#"{"metadata":{}}"#).unwrap(), None);
    }
}
