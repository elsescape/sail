//! Whether a newer release of Sail is out, as GitHub says.

use std::{process::Stdio, time::Duration};

use anyhow::{Context as _, Result, bail};
use gpui::{App, Global, Task};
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
}

#[derive(Default)]
struct Update {
    newer: Option<Release>,
    /// Looks now and then, while it is there.
    _checking: Option<Task<()>>,
}

impl Global for Update {}

/// Looks for a newer release now and then, unless the settings say not to.
pub fn init(cx: &mut App) {
    cx.set_global(Update::default());
    follow_settings(cx);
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
        *update = Update::default();
        cx.refresh_windows();
        return;
    }
    let checking = cx.spawn(async move |cx| {
        let mut delay = FIRST_CHECK;
        loop {
            cx.background_executor().timer(delay).await;
            delay = CHECK_INTERVAL;
            // Offline, or GitHub has not answered: next time.
            let Ok(latest) = k8s::spawn(latest()).await else {
                continue;
            };
            if is_newer(&latest.version, VERSION) {
                cx.update(|cx| {
                    cx.global_mut::<Update>().newer = Some(latest);
                    cx.refresh_windows();
                });
            }
        }
    });
    cx.default_global::<Update>()._checking = Some(checking);
}

/// The release that is newer than this one, once one is known.
pub fn newer(cx: &App) -> Option<Release> {
    cx.try_global::<Update>()?.newer.clone()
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
    struct Latest {
        tag_name: String,
        html_url: String,
    }
    let latest: Latest = serde_json::from_str(json)?;
    Ok(Release {
        version: latest.tag_name.trim_start_matches('v').into(),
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
        let json = r#"{"tag_name":"v0.5.0","name":"Sail 0.5.0",
            "html_url":"https://github.com/elsescape/sail/releases/tag/v0.5.0","draft":false}"#;
        assert_eq!(
            parse_release(json).unwrap(),
            Release {
                version: "0.5.0".into(),
                url: "https://github.com/elsescape/sail/releases/tag/v0.5.0".into(),
            }
        );
    }
}
