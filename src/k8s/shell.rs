use super::{ObjectRef, Resource, kubeconfig, kubectl::kubectl};

/// Starts the best shell there is.
const SCRIPT: &str = "export TERM=xterm-256color; \
     command -v bash >/dev/null 2>&1 && exec bash || exec sh";

/// The program that opens a shell in a pod, to be run in a terminal.
#[derive(Debug, PartialEq, Eq)]
pub struct ShellCommand {
    pub program: String,
    pub args: Vec<String>,
    /// Variables to set for it.
    pub env: Vec<(String, String)>,
}

impl ShellCommand {
    pub(super) fn new(context: &str, pod: &ObjectRef) -> Self {
        Self::interactive("exec", context, pod, &["--", "sh", "-c", SCRIPT])
    }

    pub(super) fn attach(context: &str, pod: &ObjectRef) -> Self {
        Self::interactive("attach", context, pod, &[])
    }

    fn interactive(verb: &str, context: &str, pod: &ObjectRef, command: &[&str]) -> Self {
        let mut args = vec![verb.into(), "--stdin".into(), "--tty".into()];
        args.push(format!("--context={context}"));
        if let Some(namespace) = &pod.namespace {
            args.push(format!("--namespace={namespace}"));
        }
        args.extend(pod.container_flag());
        args.push(pod.slash_name());
        args.extend(command.iter().map(ToString::to_string));
        let kubeconfig = kubeconfig::files().variable(context);
        Self {
            program: kubectl().to_string_lossy().into_owned(),
            args,
            env: vec![(
                "KUBECONFIG".into(),
                kubeconfig.to_string_lossy().into_owned(),
            )],
        }
    }
}

impl Resource {
    /// Whether these can have a shell opened in them.
    pub fn has_shell(&self) -> bool {
        self.qualified_name() == "pods" || self.is_containers()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::k8s::CATALOG;

    #[test]
    fn opens_shells_in_the_right_place() {
        let pod = ObjectRef {
            resource: CATALOG[0].resource(),
            namespace: Some("web".into()),
            name: "api".into(),
            container: Some("main".into()),
        };
        assert!(pod.resource.has_shell());
        let args = ShellCommand::new("dev", &pod).args;
        assert_eq!(
            args[..8].join(" "),
            "exec --stdin --tty --context=dev --namespace=web --container=main pods/api --"
        );
    }
}
