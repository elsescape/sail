//! Editing an object as YAML.

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Map, Value, json};

use crate::diff::{self as text_diff, DiffLine};

use super::{
    ObjectRef,
    secret::{conceal, reveal},
};

/// What the cluster writes into the metadata of objects, which is only in the way of editing.
const NOISE: [&str; 6] = [
    "creationTimestamp",
    "generation",
    "managedFields",
    "resourceVersion",
    "selfLink",
    "uid",
];
const NOISY_ANNOTATIONS: [&str; 2] = [
    "deployment.kubernetes.io/revision",
    "kubectl.kubernetes.io/last-applied-configuration",
];

/// Values longer than this are left out when listing changes.
const MAX_VALUE_CHARS: usize = 32;

/// An object as it was when the user started to edit it.
#[derive(Clone, Debug)]
pub struct Draft {
    object: ObjectRef,
    /// Without what is not worth editing.
    original: Value,
    yaml: String,
}

impl Draft {
    pub(super) fn new(object: ObjectRef, json: &str) -> Result<Self> {
        let original = clean(serde_json::from_str(json)?);
        let shown = if object.resource.is_secret() {
            reveal(&original)
        } else {
            original.clone()
        };
        let yaml = to_yaml(&shown)?;
        // Or else text that nobody touched would count as changed.
        ensure!(
            parse(&yaml)? == shown,
            "{} cannot be edited as YAML",
            object.name
        );
        Ok(Self {
            object,
            original,
            yaml,
        })
    }

    pub fn yaml(&self) -> &str {
        &self.yaml
    }

    /// What the user changed, if anything, given the text as it is now.
    pub fn edit(&self, yaml: &str) -> Result<Option<Edit>> {
        let mut edited = parse(yaml)?;
        ensure!(edited.is_object(), "this is not an object");
        for path in [
            "/apiVersion",
            "/kind",
            "/metadata/name",
            "/metadata/namespace",
        ] {
            if edited.pointer(path) != self.original.pointer(path) {
                let path = path[1..].replace('/', ".");
                bail!("{path} cannot be changed");
            }
        }
        if self.object.resource.is_secret() {
            edited = conceal(edited)?;
        }
        let patch = match diff(&self.original, &keep_annotations(edited)) {
            Some(patch) => patch,
            None => return Ok(None),
        };
        Ok(Some(Edit {
            object: self.object.clone(),
            original: self.original.clone(),
            patch,
            before: self.yaml.clone(),
            after: yaml.into(),
        }))
    }
}

/// A change to an object that the user made in its YAML.
#[derive(Clone, Debug)]
pub struct Edit {
    object: ObjectRef,
    original: Value,
    /// A JSON merge patch, so that nothing is sent that was not changed.
    patch: Value,
    /// The YAML as it was loaded, and as the user left it.
    before: String,
    after: String,
}

impl Edit {
    pub fn object(&self) -> &ObjectRef {
        &self.object
    }

    /// What is changed, one line each, such as `spec.replicas: 1 → 2`.
    pub fn changes(&self) -> Vec<String> {
        let mut changes = Vec::new();
        // Secrets are not for showing.
        let with_values = !self.object.resource.is_secret();
        list_changes(
            "",
            Some(&self.original),
            &self.patch,
            with_values,
            &mut changes,
        );
        changes
    }

    /// The lines of the YAML that changed, with `context` unchanged lines around each.
    pub fn diff(&self, context: usize) -> Vec<DiffLine> {
        text_diff::lines(&self.before, &self.after, context)
    }

    /// What to send, given the object as it is in the cluster now.
    pub(super) fn body(&self, current: &str) -> Result<Vec<u8>> {
        let current: Value = serde_json::from_str(current)?;
        let version = current.pointer("/metadata/resourceVersion").cloned();
        if let Some(path) =
            find_conflict("", Some(&self.original), Some(&clean(current)), &self.patch)
        {
            bail!("{path} was changed by someone else since you started editing");
        }
        let mut patch = self.patch.clone();
        // Fails if someone changes it just now.
        patch["metadata"]["resourceVersion"] = version.unwrap_or_default();
        Ok(serde_json::to_vec(&patch)?)
    }
}

/// Removes what is not worth editing.
fn clean(mut object: Value) -> Value {
    if let Some(object) = object.as_object_mut() {
        object.shift_remove("status");
        // First, as in every example.
        if let Some(version) = object.shift_remove("apiVersion") {
            object.shift_insert(0, "apiVersion".into(), version);
        }
    }
    if let Some(metadata) = object.get_mut("metadata").and_then(Value::as_object_mut) {
        for key in NOISE {
            metadata.shift_remove(key);
        }
        if let Some(annotations) = metadata
            .get_mut("annotations")
            .and_then(Value::as_object_mut)
        {
            for key in NOISY_ANNOTATIONS {
                annotations.shift_remove(key);
            }
            if annotations.is_empty() {
                metadata.shift_remove("annotations");
            }
        }
    }
    object
}

/// Makes removing all annotations that the user can see remove just those.
fn keep_annotations(mut edited: Value) -> Value {
    let annotations = &mut edited["metadata"]["annotations"];
    if annotations.is_null() {
        *annotations = json!({});
    }
    edited
}

fn to_yaml(value: &Value) -> Result<String> {
    let mut options = serde_saphyr::SerializerOptions::default();
    // Long text is easier to edit as it is than wrapped.
    options.folded_wrap_chars = 1_000_000;
    Ok(serde_saphyr::to_string_with_options(value, options)?)
}

fn parse(yaml: &str) -> Result<Value> {
    serde_saphyr::from_str(yaml).context("this is not valid YAML")
}

/// The merge patch that turns one value into another, or `None` if they are the same.
fn diff(from: &Value, to: &Value) -> Option<Value> {
    if from == to {
        return None;
    }
    let (Value::Object(from), Value::Object(to)) = (from, to) else {
        return Some(to.clone());
    };
    let mut patch = Map::new();
    for key in from.keys().filter(|key| !to.contains_key(*key)) {
        patch.insert(key.clone(), Value::Null);
    }
    for (key, value) in to {
        let change = match from.get(key) {
            Some(before) => diff(before, value),
            None if is_empty_object(value) && key == "annotations" => None,
            None => Some(value.clone()),
        };
        if let Some(change) = change {
            patch.insert(key.clone(), change);
        }
    }
    (!patch.is_empty()).then_some(Value::Object(patch))
}

fn is_empty_object(value: &Value) -> bool {
    value.as_object().is_some_and(Map::is_empty)
}

/// Whether the patch changes the inside of this value, rather than replacing it.
fn is_inside<'a>(before: Option<&Value>, patch: &'a Value) -> Option<&'a Map<String, Value>> {
    patch
        .as_object()
        .filter(|_| before.is_some_and(Value::is_object))
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.into()
    } else {
        format!("{path}.{key}")
    }
}

/// The path of something that `patch` changes but that is no longer as it was.
fn find_conflict(
    path: &str,
    original: Option<&Value>,
    current: Option<&Value>,
    patch: &Value,
) -> Option<String> {
    if original == current {
        return None;
    }
    match is_inside(original, patch) {
        Some(patch) if current.is_some_and(Value::is_object) => {
            patch.iter().find_map(|(key, patch)| {
                find_conflict(
                    &join(path, key),
                    original.and_then(|value| value.get(key)),
                    current.and_then(|value| value.get(key)),
                    patch,
                )
            })
        }
        _ => Some(path.into()),
    }
}

fn list_changes(
    path: &str,
    before: Option<&Value>,
    patch: &Value,
    with_values: bool,
    changes: &mut Vec<String>,
) {
    if let Some(patch) = is_inside(before, patch) {
        for (key, patch) in patch {
            let before = before.and_then(|value| value.get(key));
            list_changes(&join(path, key), before, patch, with_values, changes);
        }
        return;
    }
    let text = |value: &Value| {
        let text = match value {
            Value::Array(_) | Value::Object(_) => return None,
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        (with_values && !text.contains('\n') && text.chars().count() <= MAX_VALUE_CHARS)
            .then_some(text)
    };
    changes.push(match (before, patch) {
        (_, Value::Null) => format!("{path} removed"),
        (None, _) => match text(patch) {
            Some(value) => format!("{path}: {value} added"),
            None => format!("{path} added"),
        },
        (Some(before), _) => match text(before).zip(text(patch)) {
            Some((before, after)) => format!("{path}: {before} → {after}"),
            None => path.into(),
        },
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::k8s::CATALOG;

    const DEPLOYMENT: &str = r#"{"kind":"Deployment","apiVersion":"apps/v1",
        "metadata":{"name":"web","namespace":"prod","uid":"1","resourceVersion":"7","generation":3,
            "creationTimestamp":"2026-01-01T00:00:00Z","managedFields":[{}],
            "labels":{"app":"web"},
            "annotations":{"kubectl.kubernetes.io/last-applied-configuration":"{}","team":"a"}},
        "spec":{"replicas":1,"paused":false,"template":{"containers":[{"name":"web","image":"nginx"}]}},
        "status":{"replicas":1}}"#;

    fn draft(json: &str) -> Draft {
        let resource = CATALOG
            .iter()
            .map(|entry| entry.resource())
            .find(|resource| json.contains(&format!("\"{}\"", resource.kind)))
            .unwrap();
        let object = ObjectRef {
            resource,
            namespace: Some("prod".into()),
            name: "web".into(),
            container: None,
        };
        Draft::new(object, json).unwrap()
    }

    /// The patch for replacing some text.
    fn patch(from: &str, to: &str) -> Value {
        let draft = draft(DEPLOYMENT);
        assert!(draft.yaml().contains(from), "{}", draft.yaml());
        let edit = draft.edit(&draft.yaml().replace(from, to)).unwrap();
        edit.map(|edit| edit.patch).unwrap_or_default()
    }

    #[test]
    fn leaves_out_what_the_cluster_wrote() {
        assert_eq!(
            draft(DEPLOYMENT).yaml(),
            "\
apiVersion: apps/v1
kind: Deployment
metadata:
  name: web
  namespace: prod
  labels:
    app: web
  annotations:
    team: a
spec:
  replicas: 1
  paused: false
  template:
    containers:
    - name: web
      image: nginx
"
        );
    }

    #[test]
    fn sends_only_what_was_changed() {
        assert_eq!(patch("kind", "kind"), Value::Null);
        assert_eq!(
            patch("replicas: 1", "replicas: 2"),
            json!({"spec": {"replicas": 2}})
        );
        assert_eq!(
            patch("image: nginx", "image: nginx:2"),
            json!({"spec": {"template": {"containers": [{"image": "nginx:2", "name": "web"}]}}})
        );
        assert_eq!(
            patch("  paused: false\n", ""),
            json!({"spec": {"paused": null}})
        );
        // What was left out is not removed by removing all that is there.
        assert_eq!(
            patch("  annotations:\n    team: a\n", ""),
            json!({"metadata": {"annotations": {"team": null}}})
        );
    }

    #[test]
    fn refuses_what_cannot_be_saved() {
        let draft = draft(DEPLOYMENT);
        let error = |yaml: &str| draft.edit(yaml).unwrap_err().to_string();
        assert_eq!(
            error(
                &draft
                    .yaml()
                    .replace("name: web\n  namespace", "name: api\n  namespace")
            ),
            "metadata.name cannot be changed"
        );
        assert_eq!(error("a: [1"), "this is not valid YAML");
        assert_eq!(error("text"), "this is not an object");
    }

    #[test]
    fn lists_changes() {
        let draft = draft(DEPLOYMENT);
        let yaml = draft
            .yaml()
            .replace("replicas: 1", "replicas: 2\n  strategy: fast")
            .replace("image: nginx", "image: caddy")
            .replace("    team: a\n", "    owner: b\n");
        let edit = draft.edit(&yaml).unwrap().unwrap();
        assert_eq!(
            edit.changes(),
            [
                "metadata.annotations.team removed",
                "metadata.annotations.owner: b added",
                "spec.replicas: 1 → 2",
                "spec.strategy: fast added",
                "spec.template.containers",
            ]
        );
    }

    #[test]
    fn shows_the_lines_that_changed() {
        let draft = draft(DEPLOYMENT);
        let yaml = draft
            .yaml()
            .replace("replicas: 1", "replicas: 2")
            .replace("      image: nginx\n", "");
        let edit = draft.edit(&yaml).unwrap().unwrap();
        use DiffLine::*;
        let line = |text: &str| text.to_string();
        assert_eq!(
            edit.diff(1),
            [
                Skipped(9),
                Same(line("spec:")),
                Removed(line("  replicas: 1")),
                Added(line("  replicas: 2")),
                Same(line("  paused: false")),
                Skipped(2),
                Same(line("    - name: web")),
                Removed(line("      image: nginx")),
            ]
        );
    }

    #[test]
    fn notices_changes_by_others() {
        let draft = draft(DEPLOYMENT);
        let yaml = draft.yaml().replace("replicas: 1", "replicas: 2");
        let edit = draft.edit(&yaml).unwrap().unwrap();
        // To something else, which does no harm.
        let body = edit.body(&DEPLOYMENT.replace("nginx", "caddy")).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"metadata": {"resourceVersion": "7"}, "spec": {"replicas": 2}})
        );
        let error = edit.body(&DEPLOYMENT.replace(r#""replicas":1"#, r#""replicas":5"#));
        assert!(
            error
                .unwrap_err()
                .to_string()
                .starts_with("spec.replicas was")
        );
    }

    #[test]
    fn edits_secrets_as_text() {
        // cspell:disable-next-line
        let json = r#"{"kind":"Secret","metadata":{"name":"web"},"data":{"user":"YWRtaW4=","pass":"eA==","key":"/w=="}}"#;
        let draft = draft(json);
        let text = "stringData:\n  user: admin\n  pass: x\n";
        assert!(draft.yaml().contains(text), "{}", draft.yaml());
        assert!(draft.edit(draft.yaml()).unwrap().is_none());
        let edit = |yaml: String| draft.edit(&yaml).unwrap().unwrap();
        let changed = edit(draft.yaml().replace("user: admin", "user: root\n  new: x"));
        // cspell:disable-next-line
        assert_eq!(
            changed.patch,
            json!({"data": {"user": "cm9vdA==", "new": "eA=="}})
        );
        // Without the values.
        let mut changes = changed.changes();
        changes.sort();
        assert_eq!(changes, ["data.new added", "data.user"]);
        let removed = edit(draft.yaml().replace(text, ""));
        assert_eq!(removed.patch, json!({"data": {"user": null, "pass": null}}));
    }

    #[test]
    fn keeps_awkward_values() {
        let data = json!({
            "a": "yes", "b": "null", "c": "0777", "d": "1e3", "e": "~", "f": "", "g": " x ",
            "h": "one\ntwo\n", "i": "one\n\n  two", "j": "# x: y", "k": "- x", "l": "a\tb\n",
            "m": "trailing \nspace\n\n", "n": "{", "o": "true", "p": "1.0", "q": "é中", "r": "\n",
            "s": "  indented\nfirst", "t": "a: b", "u": "2026-01-01", "v": "0x1f", "w": "off",
            "x": format!("{}\n", "long ".repeat(100)), "y": "long ".repeat(100),
        });
        let json = json!({"kind": "ConfigMap", "metadata": {"name": "web"}, "data": data});
        let draft = draft(&json.to_string());
        assert!(
            draft.yaml().contains("h: |\n    one\n    two\n"),
            "{}",
            draft.yaml()
        );
    }
}
