//! Which kubeconfig files there are: those of `KUBECONFIG`, or `~/.kube/config`, and those in the
//! files and folders that the user added.

use std::{
    env,
    ffi::OsString,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, PoisonError, RwLock},
};

use anyhow::{Context as _, Result, anyhow};
use kube::config::Kubeconfig;

use super::tunnel;

/// The files and folders that the user added.
static ADDED: RwLock<Vec<PathBuf>> = RwLock::new(Vec::new());
/// The files as they were last read.
static FILES: LazyLock<RwLock<Option<Arc<Files>>>> = LazyLock::new(RwLock::default);

/// Kubeconfig files, in the order in which they count.
#[derive(Debug, Default)]
pub struct Files {
    files: Vec<(PathBuf, Kubeconfig)>,
    /// Why the first file that could not be read could not be.
    error: Option<String>,
}

/// Adds the files in these files and folders to those of `KUBECONFIG`.
pub fn set_added(added: Vec<PathBuf>) {
    *ADDED.write().unwrap_or_else(PoisonError::into_inner) = added;
    reload();
}

/// Reads the files again, as they may have changed.
pub fn reload() -> Arc<Files> {
    let added = ADDED.read().unwrap_or_else(PoisonError::into_inner).clone();
    let files = Arc::new(Files::read(&base(), &added));
    *FILES.write().unwrap_or_else(PoisonError::into_inner) = Some(files.clone());
    files
}

/// The files, as they were last read.
pub fn files() -> Arc<Files> {
    let files = FILES.read().unwrap_or_else(PoisonError::into_inner).clone();
    files.unwrap_or_else(reload)
}

/// Whether the files come from `KUBECONFIG`, rather than from where kubectl looks by default.
pub fn uses_variable() -> bool {
    env::var_os("KUBECONFIG")
        .is_some_and(|value| env::split_paths(&value).any(|it| !it.as_os_str().is_empty()))
}

/// The files of `KUBECONFIG`, or else the one where kubectl looks.
pub fn base() -> Vec<PathBuf> {
    let paths: Vec<_> = env::var_os("KUBECONFIG")
        .map(|value| env::split_paths(&value).collect())
        .unwrap_or_default();
    let paths: Vec<_> = paths
        .into_iter()
        .filter(|path| !path.as_os_str().is_empty())
        .collect();
    if !paths.is_empty() {
        return paths;
    }
    env::home_dir()
        .map(|home| home.join(".kube").join("config"))
        .into_iter()
        .collect()
}

/// The files that `entry` stands for: itself, or those right in it if it is a folder.
pub fn expand(entry: &Path) -> Vec<PathBuf> {
    let Ok(listing) = fs::read_dir(entry) else {
        return vec![entry.to_path_buf()];
    };
    let mut files: Vec<_> = listing
        .filter_map(|it| it.ok())
        .filter(|it| it.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|it| it.path())
        // Such as `.DS_Store`, or the lock files of editors.
        .filter(|path| {
            !path
                .file_name()
                .is_some_and(|it| it.to_string_lossy().starts_with('.'))
        })
        .collect();
    files.sort();
    files
}

impl Files {
    fn read(base: &[PathBuf], added: &[PathBuf]) -> Self {
        let mut files: Vec<(PathBuf, Kubeconfig)> = Vec::new();
        let mut error = None;
        let added = added.iter().flat_map(|entry| expand(entry));
        for path in base.iter().cloned().chain(added) {
            // The same file, as named by `KUBECONFIG` and in a folder.
            let same = |(other, _): &(PathBuf, Kubeconfig)| {
                fs::canonicalize(other).ok() == fs::canonicalize(&path).ok()
            };
            if files.iter().any(same) {
                continue;
            }
            match read(&path) {
                Ok(Some(config)) => files.push((path, config)),
                Ok(None) => {}
                Err(failed) => {
                    error.get_or_insert(failed);
                }
            }
        }
        Self { files, error }
    }

    /// All of them as one, as kubectl merges them: the first to name something wins.
    pub fn merged(&self) -> Result<Kubeconfig> {
        if self.files.is_empty() {
            return Err(anyhow!(
                "{}",
                self.error
                    .as_deref()
                    .unwrap_or("no kubeconfig file was found")
            ));
        }
        merge(self.files.iter().map(|(_, config)| config.clone()))
    }

    /// All of them as one, with the file of `context` first: files of their own often name
    /// their clusters and users the same, which must not mix up their credentials.
    pub fn for_context(&self, context: &str) -> Result<Kubeconfig> {
        let configs = self.ordered(context).map(|(_, config)| config.clone());
        merge(configs)
    }

    /// The value of `KUBECONFIG` for kubectl and helm to use `context` as Sail does.
    pub fn variable(&self, context: &str) -> OsString {
        let proxied = tunnel::proxy(context).and_then(|proxy| self.proxied(context, &proxy).ok());
        let paths = self.ordered(context).map(|(path, _)| path.clone());
        env::join_paths(proxied.into_iter().chain(paths)).unwrap_or_default()
    }

    /// A file of the cluster of `context` only, as it is but reached through `proxy`. It comes
    /// first, so its cluster is the one that counts, without changing the user's files.
    fn proxied(&self, context: &str, proxy: &str) -> Result<PathBuf> {
        let config = self.for_context(context)?;
        let mut proxied = with_proxy(&config, context, proxy)?;
        proxied.api_version = Some("v1".into());
        proxied.kind = Some("Config".into());
        let folder = env::temp_dir().join(format!("sail-tunnel-{}", std::process::id()));
        fs::create_dir_all(&folder)?;
        let mut hasher = DefaultHasher::new();
        context.hash(&mut hasher);
        let path = folder.join(format!("{:016x}.json", hasher.finish()));
        // JSON is YAML too, and has no surprises.
        let mut file = fs::OpenOptions::new();
        file.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
        file.open(&path)?
            .write_all(&serde_json::to_vec_pretty(&proxied)?)?;
        Ok(path)
    }

    fn ordered(&self, context: &str) -> impl Iterator<Item = &(PathBuf, Kubeconfig)> {
        let defines = |(_, config): &&(PathBuf, Kubeconfig)| {
            config.contexts.iter().any(|it| it.name == context)
        };
        let own = self.files.iter().find(defines);
        let others = self
            .files
            .iter()
            .filter(move |it| !own.is_some_and(|own| std::ptr::eq(own, *it)));
        own.into_iter().chain(others)
    }

    /// Why a file could not be read, if one could not.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// How many contexts the files of `entry` have.
    pub fn context_count(&self, entry: &Path) -> usize {
        let files = expand(entry);
        let in_entry = self.files.iter().filter(|(path, _)| files.contains(path));
        in_entry.map(|(_, config)| config.contexts.len()).sum()
    }
}

/// The kubeconfig at `path`, if it is one.
fn read(path: &Path) -> Result<Option<Kubeconfig>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let config = Kubeconfig::read_from(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    // Other YAML in a folder of kubeconfigs reads as an empty one.
    let is_kubeconfig = !config.contexts.is_empty() || !config.clusters.is_empty();
    Ok(is_kubeconfig.then_some(config))
}

/// The cluster of `context` in `config`, reached through `proxy`.
fn with_proxy(config: &Kubeconfig, context: &str, proxy: &str) -> Result<Kubeconfig> {
    let named = config.contexts.iter().find(|it| it.name == context);
    let cluster = named
        .and_then(|it| it.context.as_ref())
        .map(|it| it.cluster.as_str())
        .with_context(|| format!("no context {context}"))?;
    let mut cluster = config
        .clusters
        .iter()
        .find(|it| it.name == cluster)
        .cloned()
        .with_context(|| format!("no cluster {cluster}"))?;
    if let Some(cluster) = &mut cluster.cluster {
        cluster.proxy_url = Some(proxy.to_string());
    }
    Ok(Kubeconfig {
        clusters: vec![cluster],
        ..Default::default()
    })
}

fn merge(configs: impl Iterator<Item = Kubeconfig>) -> Result<Kubeconfig> {
    let mut merged = Kubeconfig::default();
    for config in configs {
        merged = merged
            .merge(config)
            .context("cannot merge kubeconfig files")?;
    }
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kubeconfig of one cluster, named as kubeadm names them all.
    fn kubeconfig(context: &str, server: &str) -> String {
        format!(
            "apiVersion: v1\nkind: Config\ncurrent-context: {context}\n\
             clusters:\n- name: kubernetes\n  cluster:\n    server: {server}\n\
             users:\n- name: admin\n  user:\n    token: {context}\n\
             contexts:\n- name: {context}\n  context:\n    cluster: kubernetes\n    user: admin\n"
        )
    }

    #[test]
    fn reads_folders_and_keeps_the_clusters_of_each_file_apart() {
        let folder = env::temp_dir().join(format!("sail-kubeconfig-{}", std::process::id()));
        let added = folder.join("clusters");
        fs::create_dir_all(&added).unwrap();
        let base = folder.join("config");
        fs::write(&base, kubeconfig("dev", "https://dev")).unwrap();
        fs::write(added.join("prod.yaml"), kubeconfig("prod", "https://prod")).unwrap();
        fs::write(added.join("notes.yaml"), "title: not a kubeconfig\n").unwrap();
        fs::write(
            added.join(".hidden"),
            kubeconfig("hidden", "https://hidden"),
        )
        .unwrap();

        let files = Files::read(
            &[base.clone(), folder.join("missing")],
            std::slice::from_ref(&added),
        );
        let merged = files.merged().unwrap();
        let names: Vec<_> = merged.contexts.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["dev", "prod"]);
        assert_eq!(merged.current_context.as_deref(), Some("dev"));
        assert_eq!(files.context_count(&added), 1);

        // Each context uses the cluster of its own file, of the same name as another's.
        let server = |context: &str| {
            let config = files.for_context(context).unwrap();
            config.clusters[0].cluster.clone().unwrap().server.unwrap()
        };
        assert_eq!(server("dev"), "https://dev");
        assert_eq!(server("prod"), "https://prod");
        let variable = files.variable("prod");
        let paths: Vec<_> = env::split_paths(&variable).collect();
        assert_eq!(paths, [added.join("prod.yaml"), base]);

        fs::write(added.join("broken.yaml"), "contexts: [").unwrap();
        let files = Files::read(&[], &[added]);
        assert!(files.error.as_deref().unwrap().contains("broken.yaml"));
        assert_eq!(files.merged().unwrap().contexts.len(), 1);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn copies_the_cluster_of_a_context_with_a_proxy() {
        let config: Kubeconfig = serde_saphyr::from_str(&kubeconfig("dev", "https://dev")).unwrap();
        let proxied = with_proxy(&config, "dev", "socks5://127.0.0.1:4321").unwrap();
        let json = serde_json::to_value(&proxied).unwrap();
        assert_eq!(json["clusters"][0]["name"], "kubernetes");
        let cluster = &json["clusters"][0]["cluster"];
        assert_eq!(cluster["server"], "https://dev");
        assert_eq!(cluster["proxy-url"], "socks5://127.0.0.1:4321");
        // Only the cluster: credentials stay in the user's own files.
        assert_eq!(json["users"], serde_json::json!([]));
        assert!(with_proxy(&config, "missing", "socks5://127.0.0.1:1").is_err());
    }
}
