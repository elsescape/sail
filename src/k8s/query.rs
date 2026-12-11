use super::Resource;

/// Which objects of a resource to list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListQuery {
    /// `None` lists every namespace.
    pub namespace: Option<String>,
    pub label_selector: Option<String>,
    pub field_selector: Option<String>,
}

impl ListQuery {
    pub fn path(&self, resource: &Resource) -> String {
        let mut path = resource.list_path(self.namespace.as_deref());
        let selectors = [
            ("labelSelector", &self.label_selector),
            ("fieldSelector", &self.field_selector),
        ];
        let mut separator = '?';
        for (key, value) in selectors {
            if let Some(value) = value {
                path.push(separator);
                path.push_str(key);
                path.push('=');
                path.push_str(&percent_encode(value));
                separator = '&';
            }
        }
        path
    }
}

/// Identifies one object for `kubectl`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectRef {
    pub resource: Resource,
    pub namespace: Option<String>,
    pub name: String,
}

impl ObjectRef {
    /// The `type/name` form `kubectl` accepts.
    pub fn slash_name(&self) -> String {
        format!("{}/{}", self.resource.qualified_name(), self.name)
    }
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_path_encodes_selectors() {
        let pods = crate::k8s::CATALOG[0].resource();
        let query = ListQuery {
            namespace: Some("web".into()),
            label_selector: Some("app=api,tier in (a,b)".into()),
            field_selector: Some("spec.nodeName=n1".into()),
        };
        assert_eq!(
            query.path(&pods),
            "/api/v1/namespaces/web/pods?labelSelector=app%3Dapi%2Ctier%20in%20%28a%2Cb%29\
             &fieldSelector=spec.nodeName%3Dn1"
        );
    }
}
