use std::{
    collections::hash_map::DefaultHasher,
    env, fs,
    hash::{Hash, Hasher},
    io,
    path::{Path, PathBuf},
    process,
};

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
    /// Where it starts, if not where Sail is.
    pub directory: Option<PathBuf>,
}

impl ShellCommand {
    pub(super) fn new(context: &str, pod: &ObjectRef) -> Self {
        Self::interactive("exec", context, pod, &["--", "sh", "-c", SCRIPT])
    }

    pub(super) fn attach(context: &str, pod: &ObjectRef) -> Self {
        Self::interactive("attach", context, pod, &[])
    }

    /// The user's own shell on this computer, where `kubectl` uses `context` as Sail does.
    pub fn local(context: &str) -> io::Result<Self> {
        let program = env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let folder = env::temp_dir().join(format!("sail-terminal-{}", process::id()));
        fs::create_dir_all(&folder)?;
        // Comes first, so that its context is the one kubectl uses, without changing the user's
        // files. `kubectl config use-context` then changes only this shell.
        let mut paths = vec![pinned_context(&folder, context)?];
        paths.extend(env::split_paths(&kubeconfig::files().variable(context)));
        let kubeconfig = env::join_paths(paths).map_err(io::Error::other)?;
        let kubeconfig = kubeconfig.to_string_lossy().into_owned();
        let home = env::var_os("HOME").map(PathBuf::from);
        let mut env = vec![
            ("KUBECONFIG".into(), kubeconfig.clone()),
            // For prompts to show.
            ("SAIL_CONTEXT".into(), context.into()),
            // Startup files often set KUBECONFIG, so it is set again after them.
            ("SAIL_KUBECONFIG".into(), kubeconfig),
        ];
        let name = Path::new(&program)
            .file_name()
            .and_then(|name| name.to_str());
        let args = match name {
            Some("zsh") => {
                let startup = folder.join("zsh");
                fs::create_dir_all(&startup)?;
                for (file, script) in ZSH_STARTUP {
                    fs::write(startup.join(file), script)?;
                }
                let own = env::var_os("ZDOTDIR").or_else(|| home.clone().map(Into::into));
                let path = |path: &Path| path.to_string_lossy().into_owned();
                env.extend([
                    ("ZDOTDIR".into(), path(&startup)),
                    ("SAIL_STARTUP".into(), path(&startup)),
                    (
                        "SAIL_ZDOTDIR".into(),
                        own.map_or_else(String::new, |own| path(own.as_ref())),
                    ),
                ]);
                vec!["-l".into()]
            }
            Some("bash") => {
                let startup = folder.join("bashrc");
                fs::write(&startup, BASH_STARTUP)?;
                vec![
                    "--init-file".into(),
                    startup.to_string_lossy().into_owned(),
                    "-i".into(),
                ]
            }
            // Other shells get the variable only, unless their startup files change it.
            _ => vec!["-l".into()],
        };
        Ok(Self {
            program,
            args,
            env,
            directory: home,
        })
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
            directory: None,
        }
    }
}

/// Runs the user's own `file`, then `then`.
macro_rules! zsh_startup {
    ($file:literal, $then:literal) => {
        concat!(
            "# Written by Sail.\n",
            "ZDOTDIR=${SAIL_ZDOTDIR:-$HOME}\n",
            "[[ -r $ZDOTDIR/",
            $file,
            " ]] && source $ZDOTDIR/",
            $file,
            "\n",
            // What the user's .zshenv may have set it to.
            "SAIL_ZDOTDIR=$ZDOTDIR\n",
            "ZDOTDIR=$SAIL_STARTUP\n",
            $then
        )
    };
}

/// Startup files for zsh, found through `ZDOTDIR`. Each runs the user's own, from where they
/// are, and the last ones set `KUBECONFIG` again.
const ZSH_STARTUP: [(&str, &str); 4] = [
    (".zshenv", zsh_startup!(".zshenv", "")),
    (".zprofile", zsh_startup!(".zprofile", "")),
    (
        ".zshrc",
        zsh_startup!(".zshrc", "export KUBECONFIG=$SAIL_KUBECONFIG\n"),
    ),
    (
        ".zlogin",
        zsh_startup!(
            ".zlogin",
            "export KUBECONFIG=$SAIL_KUBECONFIG\n\
             ZDOTDIR=$SAIL_ZDOTDIR\n\
             [[ -n $ZDOTDIR ]] || unset ZDOTDIR\n\
             unset SAIL_STARTUP SAIL_ZDOTDIR SAIL_KUBECONFIG\n"
        ),
    ),
];

/// What bash runs in place of the startup files of a login shell, and then sets `KUBECONFIG` again.
const BASH_STARTUP: &str = "# Written by Sail.
[ -r /etc/profile ] && . /etc/profile
for file in ~/.bash_profile ~/.bash_login ~/.profile; do
  [ -r \"$file\" ] && { . \"$file\"; break; }
done
export KUBECONFIG=$SAIL_KUBECONFIG
unset SAIL_KUBECONFIG
";

/// A kubeconfig that says only which context is the current one.
fn pinned_context(folder: &Path, context: &str) -> io::Result<PathBuf> {
    let mut hasher = DefaultHasher::new();
    context.hash(&mut hasher);
    let path = folder.join(format!("{:016x}.yaml", hasher.finish()));
    // JSON is YAML, and quotes any name.
    let config = serde_json::json!({
        "apiVersion": "v1",
        "kind": "Config",
        "current-context": context,
    });
    fs::write(&path, config.to_string())?;
    Ok(path)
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

    #[test]
    fn local_shells_use_the_context_of_the_tab() {
        let shell = ShellCommand::local("arn:aws:eks:\"odd\" name").unwrap();
        let kubeconfig = &shell
            .env
            .iter()
            .find(|(key, _)| key == "KUBECONFIG")
            .unwrap()
            .1;
        let first = env::split_paths(kubeconfig).next().unwrap();
        let config: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(first).unwrap()).unwrap();
        assert_eq!(config["current-context"], "arn:aws:eks:\"odd\" name");
    }

    /// As many have it in their .zshrc.
    #[test]
    fn startup_files_do_not_take_kubectl_elsewhere() {
        let zsh = Path::new("/bin/zsh");
        if !zsh.exists() {
            return;
        }
        let home = env::temp_dir().join(format!("sail-zsh-home-{}", process::id()));
        fs::create_dir_all(&home).unwrap();
        fs::write(
            home.join(".zshrc"),
            "export KUBECONFIG=$HOME/.kube/config\n",
        )
        .unwrap();
        fs::write(home.join(".zlogin"), "print -n zlogin:\n").unwrap();
        let mut shell = ShellCommand::local("dev").unwrap();
        for (key, value) in &mut shell.env {
            if key == "SAIL_ZDOTDIR" {
                *value = home.to_string_lossy().into_owned();
            }
        }
        let wanted = shell
            .env
            .iter()
            .find(|(key, _)| key == "KUBECONFIG")
            .unwrap()
            .1
            .clone();
        if !shell.env.iter().any(|(key, _)| key == "ZDOTDIR") {
            // Another shell is the user's.
            return;
        }
        let output = process::Command::new(zsh)
            .args([
                "-l",
                "-i",
                "-c",
                "print -rn -- $KUBECONFIG:${ZDOTDIR-unset}",
            ])
            .envs(shell.env.iter().map(|(key, value)| (key, value)))
            .env("HOME", &home)
            .output()
            .unwrap();
        let printed = String::from_utf8_lossy(&output.stdout);
        // The user's own files ran, and then their ZDOTDIR is theirs again.
        assert_eq!(printed, format!("zlogin:{wanted}:{}", home.display()));
    }
}
