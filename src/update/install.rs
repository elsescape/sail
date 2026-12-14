//! Putting a newer release in place of the app that is running, while it runs.
//!
//! The new app is only used if it is signed, by the same team as this one, and is the release
//! that was asked for; it takes the place of the old one in a single rename, so that a failure
//! at any point leaves the old app as it was.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Stdio,
};

use anyhow::{Context as _, Result, bail, ensure};
use tokio::process::Command;

use super::{Release, TIMEOUT_SECONDS, VERSION};

/// How long a download may take, in seconds; disk images are tens of megabytes.
const DOWNLOAD_SECONDS: &str = "900";

/// The app bundle that is running, if Sail can put a newer one in its place.
pub fn own_bundle() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let executable = env::current_exe().ok()?.canonicalize().ok()?;
    // `Sail.app/Contents/MacOS/sail`
    let bundle = executable.parent()?.parent()?.parent()?;
    let installable = bundle.extension().is_some_and(|it| it == "app")
        // Right from the disk image, or moved aside by Gatekeeper until the user moves it.
        && !bundle.starts_with("/Volumes")
        && !bundle.to_string_lossy().contains("/AppTranslocation/")
        && is_writable(bundle.parent()?);
    installable.then(|| bundle.to_path_buf())
}

fn is_writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".sail-write-test-{}", std::process::id()));
    let writable = fs::write(&probe, b"").is_ok();
    fs::remove_file(probe).ok();
    writable
}

/// Downloads `release` and puts it in place of `bundle`.
pub async fn install(release: &Release, bundle: &Path) -> Result<()> {
    let (Some(image_url), Some(checksum_url)) = (&release.image, &release.checksum) else {
        bail!("release {} has no disk image", release.version);
    };
    // Before downloading what could never be checked.
    team(bundle)
        .await?
        .context("this app is not signed by a team")?;
    let work = env::temp_dir().join(format!("sail-update-{}", release.version));
    fs::remove_dir_all(&work).ok();
    fs::create_dir_all(&work)?;
    let result = install_from(release, image_url, checksum_url, bundle, &work).await;
    fs::remove_dir_all(&work).ok();
    result
}

async fn install_from(
    release: &Release,
    image_url: &str,
    checksum_url: &str,
    bundle: &Path,
    work: &Path,
) -> Result<()> {
    let image = work.join("Sail.dmg");
    download(image_url, &image, DOWNLOAD_SECONDS).await?;
    let checksum = work.join("Sail.dmg.sha256");
    download(checksum_url, &checksum, TIMEOUT_SECONDS).await?;
    let expected = fs::read_to_string(&checksum)?;
    let expected = expected.split_whitespace().next().unwrap_or_default();
    ensure!(
        sha256(&image).await? == expected,
        "the disk image is not what was published"
    );

    let folder = bundle.parent().context("the app is in no folder")?;
    let name = bundle.file_name().context("the app has no name")?;
    // Next to the app, so that it can take its place in a rename.
    let staged = folder.join(format!(".{}.update", name.to_string_lossy()));
    fs::remove_dir_all(&staged).ok();
    let mount = work.join("mount");
    run("hdiutil", |command| {
        command
            .args([
                "attach",
                "-nobrowse",
                "-readonly",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(&mount)
            .arg(&image)
    })
    .await?;
    let copied = run("ditto", |command| {
        command.arg(mount.join("Sail.app")).arg(&staged)
    })
    .await;
    run("hdiutil", |command| {
        command.args(["detach", "-force"]).arg(&mount)
    })
    .await
    .ok();
    copied?;

    if let Err(error) = verify(&staged, bundle, &release.version).await {
        fs::remove_dir_all(&staged).ok();
        return Err(error);
    }
    replace(bundle, &staged)
}

/// Whether `staged` is a release of the same team as `bundle`, and of `version`.
async fn verify(staged: &Path, bundle: &Path, version: &str) -> Result<()> {
    run("codesign", |command| {
        command.args(["--verify", "--deep", "--strict"]).arg(staged)
    })
    .await
    .context("the new app is not signed as it should be")?;
    let ours = team(bundle)
        .await?
        .context("this app is not signed by a team")?;
    let theirs = team(staged).await?;
    ensure!(
        theirs.as_deref() == Some(ours.as_str()),
        "the new app is signed by someone else"
    );
    let plist = staged.join("Contents/Info.plist");
    let found = output("plutil", |command| {
        command
            .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
            .arg(&plist)
    })
    .await?;
    ensure!(
        found.trim() == version,
        "the new app is version {}, not {version}",
        found.trim()
    );
    ensure!(found.trim() != VERSION, "the new app is this version");
    Ok(())
}

/// The team that signed `app`, if one did.
async fn team(app: &Path) -> Result<Option<String>> {
    // `codesign` describes the signature on standard error.
    let output = Command::new("codesign")
        .args(["--display", "--verbose=2"])
        .arg(app)
        .stdin(Stdio::null())
        .output()
        .await
        .context("cannot run codesign")?;
    Ok(team_in(&String::from_utf8_lossy(&output.stderr)))
}

fn team_in(description: &str) -> Option<String> {
    let team = description
        .lines()
        .find_map(|line| line.strip_prefix("TeamIdentifier="))?;
    (team != "not set").then(|| team.to_string())
}

/// Puts `staged` where `bundle` is, and removes the old app.
fn replace(bundle: &Path, staged: &Path) -> Result<()> {
    let old = staged.with_extension("old");
    fs::remove_dir_all(&old).ok();
    // Renaming keeps the files that the running app has open where they are.
    fs::rename(bundle, &old).context("cannot move the old app aside")?;
    if let Err(error) = fs::rename(staged, bundle) {
        fs::rename(&old, bundle).ok();
        return Err(error).context("cannot put the new app in place");
    }
    fs::remove_dir_all(&old).ok();
    Ok(())
}

async fn download(url: &str, to: &Path, seconds: &str) -> Result<()> {
    run("curl", |command| {
        command
            .args(["--fail", "--silent", "--show-error", "--location"])
            .args(["--max-time", seconds])
            .args(["--user-agent", &format!("Sail/{VERSION}")])
            .arg("--output")
            .arg(to)
            .arg(url)
    })
    .await
}

async fn sha256(file: &Path) -> Result<String> {
    let output = output("shasum", |command| command.args(["-a", "256"]).arg(file)).await?;
    Ok(output.split_whitespace().next().unwrap_or_default().into())
}

async fn run(program: &str, args: impl FnOnce(&mut Command) -> &mut Command) -> Result<()> {
    output(program, args).await.map(drop)
}

/// What `program` prints, if it succeeds.
async fn output(program: &str, args: impl FnOnce(&mut Command) -> &mut Command) -> Result<String> {
    let mut command = Command::new(program);
    args(&mut command);
    let output = command
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .with_context(|| format!("cannot run {program}"))?;
    if !output.status.success() {
        bail!(
            "{program}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_team_of_a_signature() {
        let signed = "Executable=/Applications/Sail.app/Contents/MacOS/sail\n\
            Authority=Developer ID Application: Someone (FA96K4PBN8)\nTeamIdentifier=FA96K4PBN8\n";
        assert_eq!(team_in(signed).as_deref(), Some("FA96K4PBN8"));
        assert_eq!(team_in("Signature=adhoc\nTeamIdentifier=not set\n"), None);
        assert_eq!(team_in(""), None);
    }

    #[test]
    fn swaps_the_app_in_one_step() {
        let folder = env::temp_dir().join(format!("sail-replace-{}", std::process::id()));
        let bundle = folder.join("Sail.app");
        let staged = folder.join(".Sail.app.update");
        fs::create_dir_all(&bundle).unwrap();
        fs::write(bundle.join("version"), "old").unwrap();
        fs::create_dir_all(&staged).unwrap();
        fs::write(staged.join("version"), "new").unwrap();
        replace(&bundle, &staged).unwrap();
        assert_eq!(fs::read_to_string(bundle.join("version")).unwrap(), "new");
        assert!(!staged.exists());
        assert!(!folder.join(".Sail.app.old").exists());
        fs::remove_dir_all(folder).unwrap();
    }
}

/// Installs the latest release over a copy of an installed Sail; run with `--ignored`, and
/// `SAIL_TEST_APP` naming a release of Sail to copy.
#[cfg(test)]
#[tokio::test]
#[ignore = "downloads the latest release"]
async fn installs_the_latest_release() {
    let app = PathBuf::from(env::var("SAIL_TEST_APP").expect("SAIL_TEST_APP"));
    let folder = env::temp_dir().join(format!("sail-install-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let bundle = folder.join("Sail.app");
    let copied = std::process::Command::new("ditto")
        .arg(&app)
        .arg(&bundle)
        .status();
    assert!(copied.unwrap().success());
    let release = super::latest().await.unwrap();
    install(&release, &bundle).await.unwrap();
    let plist = bundle.join("Contents/Info.plist");
    let version = output("plutil", |command| {
        command
            .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
            .arg(&plist)
    })
    .await
    .unwrap();
    assert_eq!(version.trim(), release.version);
    assert_eq!(
        fs::read_dir(&folder).unwrap().count(),
        1,
        "nothing is left over"
    );
    fs::remove_dir_all(folder).unwrap();
}
