use std::{
    env,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

const NAME: &str = if cfg!(windows) {
    "kubectl.exe"
} else {
    "kubectl"
};

/// The `kubectl` to run: the user's own, or else the one that comes with the app.
pub fn kubectl() -> &'static Path {
    static KUBECTL: LazyLock<PathBuf> = LazyLock::new(|| {
        let app = env::current_exe().ok();
        find(
            NAME,
            &env::var_os("PATH").unwrap_or_default(),
            app.as_deref().and_then(Path::parent),
        )
        // Fails later, with an error that says so.
        .unwrap_or_else(|| NAME.into())
    });
    &KUBECTL
}

/// The user's own `helm`, which does not come with the app.
pub fn helm() -> &'static Path {
    static HELM: LazyLock<PathBuf> = LazyLock::new(|| {
        let name = if cfg!(windows) { "helm.exe" } else { "helm" };
        find(name, &env::var_os("PATH").unwrap_or_default(), None).unwrap_or_else(|| name.into())
    });
    &HELM
}

/// Whether the user has `helm`.
pub fn has_helm() -> bool {
    helm().is_absolute()
}

fn find(name: &str, search_path: &OsStr, app_folder: Option<&Path>) -> Option<PathBuf> {
    env::split_paths(search_path)
        // A relative folder would depend on where Sail was started.
        .filter(|folder| folder.is_absolute())
        .chain(app_folder.map(Path::to_path_buf))
        .map(|folder| folder.join(name))
        .find(|path| is_executable(path))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o111 == 0 {
        return false;
    }
    metadata.is_file()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn prefers_the_users_own_kubectl() {
        let root = env::temp_dir().join(format!("sail-kubectl-{}", std::process::id()));
        let folder = |name: &str| {
            let folder = root.join(name);
            fs::create_dir_all(&folder).unwrap();
            folder
        };
        let install = |folder: &Path, mode| {
            let path = folder.join(NAME);
            fs::write(&path, "").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            path
        };
        let (dangling, unusable, own, app) = (
            folder("dangling"),
            folder("unusable"),
            folder("own"),
            folder("app"),
        );
        // As left behind by an uninstalled app.
        symlink(root.join("gone"), dangling.join(NAME)).unwrap();
        install(&unusable, 0o644);
        let bundled = install(&app, 0o755);
        let search_path = env::join_paths([&dangling, &unusable, &own]).unwrap();

        assert_eq!(find(NAME, &search_path, Some(&app)), Some(bundled));
        assert_eq!(find(NAME, &search_path, None), None);
        let own = install(&own, 0o755);
        assert_eq!(find(NAME, &search_path, Some(&app)), Some(own));
        fs::remove_dir_all(root).unwrap();
    }
}
