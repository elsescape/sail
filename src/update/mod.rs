//! Newer releases of Sail: finding them on GitHub, and installing them in the background.

mod install;

use std::{path::PathBuf, process::Stdio, time::Duration};

use anyhow::{Context as _, Result, bail};
use gpui::{App, AsyncApp, Global, Task};
use serde::Deserialize;
use tokio::process::Command;

use crate::{k8s, settings};

/// Releases have the version of their tag; other builds are not checked.
const RELEASE: Option<&str> = option_env!("SAIL_VERSION");
pub const VERSION: &str = match RELEASE {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};
const LATEST: &str = "https://api.github.com/repos/elsescape/sail/releases/latest";
/// After the windows are up, to not slow down starting.
const FIRST_CHECK: Duration = Duration::from_secs(10);
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const TIMEOUT_SECONDS: &str = "15";

/// A release of Sail.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// Its page on GitHub.
    pub url: String,
    /// Where its disk image is, and the checksum of that.
    image: Option<String>,
    checksum: Option<String>,
}

/// Where updating is at.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// Being downloaded and installed.
    Installing(Release),
    /// Installed; it runs once Sail starts again.
    Installed(Release),
    /// Out, but for the user to install.
    Available(Release),
    /// Looking failed, for this reason.
    Failed(String),
}

#[derive(Default)]
struct Update {
    status: Status,
    /// Looks now and then, while it is there.
    _checking: Option<Task<()>>,
    /// Looks once, as the user asked.
    _asked: Option<Task<()>>,
    /// Whether to start Sail again once it quits, to run the release that was installed.
    restart: bool,
}

impl Global for Update {}

/// Looks for a newer release now and then, unless the settings say not to.
pub fn init(cx: &mut App) {
    cx.set_global(Update::default());
    follow_settings(cx);
    cx.on_app_quit(|cx| {
        if cx.global::<Update>().restart {
            restart_after_quitting();
        }
        async {}
    })
    .detach();
}

/// Starts or stops looking for newer releases, as the settings now say.
pub fn follow_settings(cx: &mut App) {
    let checks = RELEASE.is_some() && settings::checks_for_updates(cx);
    let update = cx.default_global::<Update>();
    if checks == update._checking.is_some() {
        return;
    }
    if !checks {
        // Dropping the task stops it.
        update._checking = None;
        return;
    }
    let checking = cx.spawn(async move |cx| {
        let mut delay = FIRST_CHECK;
        loop {
            cx.background_executor().timer(delay).await;
            delay = CHECK_INTERVAL;
            if !check(false, cx).await {
                break;
            }
        }
    });
    cx.default_global::<Update>()._checking = Some(checking);
}

/// Looks for a newer release right away, and installs it if there is one.
pub fn check_now(cx: &mut App) {
    if is_busy(&status(cx)) {
        return;
    }
    if RELEASE.is_none() {
        set_status(
            Status::Failed("Only releases of Sail are updated".into()),
            cx,
        );
        return;
    }
    let asked = cx.spawn(async move |cx| {
        check(true, cx).await;
    });
    cx.default_global::<Update>()._asked = Some(asked);
}

pub fn status(cx: &App) -> Status {
    cx.try_global::<Update>()
        .map(|update| update.status.clone())
        .unwrap_or_default()
}

/// Starts Sail again when it quits, or forgets that it should once quitting was called off.
pub fn restart_on_quit(restart: bool, cx: &mut App) {
    cx.default_global::<Update>().restart = restart;
}

fn is_busy(status: &Status) -> bool {
    matches!(
        status,
        Status::Checking | Status::Installing(_) | Status::Installed(_)
    )
}

fn set_status(status: Status, cx: &mut App) {
    cx.default_global::<Update>().status = status;
    cx.refresh_windows();
}

/// Looks for a newer release and installs it; tells along the way only if `asked`.
///
/// Whether there is any point in looking again later.
async fn check(asked: bool, cx: &mut AsyncApp) -> bool {
    let busy = cx.update(|cx| {
        let busy = is_busy(&status(cx));
        if !busy && asked {
            set_status(Status::Checking, cx);
        }
        busy
    });
    if busy {
        return true;
    }
    let latest = match k8s::spawn(latest()).await {
        Ok(latest) => latest,
        Err(error) => {
            // Offline, or GitHub has not answered: next time.
            if asked {
                cx.update(|cx| set_status(Status::Failed(format!("{error:#}")), cx));
            }
            return true;
        }
    };
    if !is_newer(&latest.version, VERSION) {
        if asked {
            cx.update(|cx| set_status(Status::UpToDate, cx));
        }
        return true;
    }
    let Some(bundle) = install::own_bundle() else {
        cx.update(|cx| set_status(Status::Available(latest), cx));
        return true;
    };
    cx.update(|cx| set_status(Status::Installing(latest.clone()), cx));
    let release = latest.clone();
    let installed = k8s::spawn(async move { install::install(&release, &bundle).await }).await;
    match installed {
        Ok(()) => {
            cx.update(|cx| set_status(Status::Installed(latest), cx));
            false
        }
        Err(error) => {
            eprintln!("cannot install Sail {}: {error:#}", latest.version);
            cx.update(|cx| set_status(Status::Available(latest), cx));
            true
        }
    }
}

/// Opens the app again once this process has ended.
fn restart_after_quitting() {
    let Some(bundle) = install::own_bundle().or_else(running_bundle) else {
        return;
    };
    // A process of its own, that outlives this one.
    let script = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.1; done; open "$2""#;
    std::process::Command::new("/bin/sh")
        .args(["-c", script, "sh", &std::process::id().to_string()])
        .arg(bundle)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok();
}

/// The app bundle that is running, writable or not.
fn running_bundle() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let bundle = executable.parent()?.parent()?.parent()?;
    bundle
        .extension()
        .is_some_and(|it| it == "app")
        .then(|| bundle.to_path_buf())
}

async fn latest() -> Result<Release> {
    let output = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--max-time", TIMEOUT_SECONDS])
        .args(["--header", "Accept: application/vnd.github+json"])
        .args(["--user-agent", &format!("Sail/{VERSION}")])
        .arg(LATEST)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .context("cannot run curl")?;
    if !output.status.success() {
        bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
    }
    parse_release(&String::from_utf8_lossy(&output.stdout))
}

fn parse_release(json: &str) -> Result<Release> {
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        browser_download_url: String,
    }
    #[derive(Deserialize)]
    struct Latest {
        tag_name: String,
        html_url: String,
        #[serde(default)]
        assets: Vec<Asset>,
    }
    let latest: Latest = serde_json::from_str(json)?;
    let version = latest.tag_name.trim_start_matches('v').to_string();
    let asset = |name: String| {
        let asset = latest.assets.iter().find(|asset| asset.name == name);
        asset.map(|asset| asset.browser_download_url.clone())
    };
    Ok(Release {
        image: asset(format!("Sail-{version}.dmg")),
        checksum: asset(format!("Sail-{version}.dmg.sha256")),
        version,
        url: latest.html_url,
    })
}

/// Whether `version` comes after `current`, both such as `1.2.3` or `1.2.3-beta.1`.
fn is_newer(version: &str, current: &str) -> bool {
    let parse = |version: &str| {
        let (numbers, preview) = match version.split_once('-') {
            Some((numbers, preview)) => (numbers, Some(preview.to_string())),
            None => (version, None),
        };
        let numbers: Option<Vec<u64>> = numbers.split('.').map(|part| part.parse().ok()).collect();
        Some((numbers?, preview))
    };
    let (Some((version, version_preview)), Some((current, current_preview))) =
        (parse(version), parse(current))
    else {
        return false;
    };
    match version.cmp(&current) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        // A release comes after its previews.
        std::cmp::Ordering::Equal => version_preview.is_none() && current_preview.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.5.0", "0.4.1"));
        assert!(is_newer("0.10.0", "0.9.3"));
        assert!(is_newer("1.0.0", "1.0.0-beta.2"));
        assert!(!is_newer("0.5.0", "0.5.0"));
        assert!(!is_newer("0.4.1", "0.5.0"));
        assert!(!is_newer("0.5.0-beta.1", "0.5.0"));
        assert!(!is_newer("nonsense", "0.5.0"));
    }

    #[test]
    fn reads_the_latest_release() {
        let download = "https://github.com/elsescape/sail/releases/download/v0.5.0";
        let json = format!(
            r#"{{"tag_name":"v0.5.0","name":"Sail 0.5.0",
            "html_url":"https://github.com/elsescape/sail/releases/tag/v0.5.0","draft":false,
            "assets":[{{"name":"Sail-0.5.0.dmg","browser_download_url":"{download}/Sail-0.5.0.dmg"}},
            {{"name":"Sail-0.5.0.dmg.sha256",
            "browser_download_url":"{download}/Sail-0.5.0.dmg.sha256"}}]}}"#
        );
        assert_eq!(
            parse_release(&json).unwrap(),
            Release {
                version: "0.5.0".into(),
                url: "https://github.com/elsescape/sail/releases/tag/v0.5.0".into(),
                image: Some(format!("{download}/Sail-0.5.0.dmg")),
                checksum: Some(format!("{download}/Sail-0.5.0.dmg.sha256")),
            }
        );
        let json = r#"{"tag_name":"v0.5.0","html_url":"https://example.com"}"#;
        assert_eq!(parse_release(json).unwrap().image, None);
    }
}
