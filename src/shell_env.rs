//! Environment variables for when Sail is opened from the Finder instead of a terminal.

use std::{
    env,
    ffi::OsString,
    io::Read,
    os::unix::{ffi::OsStringExt, process::CommandExt},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

/// Long enough for slow shell profiles, short enough to still get a window if one hangs.
const TIMEOUT: Duration = Duration::from_secs(10);
/// Separates what shell profiles print from the variables.
const MARKER: &[u8] = b"__SAIL_ENVIRONMENT__";

/// Adopts the variables of the user's login shell that `kubectl` and its credential plugins need.
///
/// Apps opened from the Finder get a minimal `PATH`, where neither `kubectl` nor `aws` is found.
///
/// # Safety
///
/// No other thread may be running, as this changes the process environment.
pub unsafe fn load() {
    // Every terminal sets this.
    if env::var_os("TERM").is_some() {
        return;
    }
    let Some(output) = run_login_shell() else {
        return;
    };
    for (key, value) in parse(&output) {
        if is_wanted(&key) {
            // SAFETY: the caller guarantees that no other thread is running.
            unsafe { env::set_var(key, value) };
        }
    }
}

fn run_login_shell() -> Option<Vec<u8>> {
    let shell = env::var_os("SHELL").unwrap_or_else(|| "/bin/zsh".into());
    let script = format!(
        "printf %s {}; exec /usr/bin/env -0",
        String::from_utf8_lossy(MARKER)
    );
    let mut child = Command::new(shell)
        .args(["-l", "-i", "-c", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // Keeps an interactive shell from taking over a terminal.
        .process_group(0)
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (sender, receiver) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut output = Vec::new();
        let result = stdout.read_to_end(&mut output).map(|_| output);
        sender.send(result).ok();
    });
    let output = receiver.recv_timeout(TIMEOUT);
    if output.is_err() {
        child.kill().ok();
    } else {
        reader.join().ok();
    }
    child.wait().ok();
    output.ok()?.ok()
}

fn parse(output: &[u8]) -> Vec<(String, OsString)> {
    let Some(start) = output
        .windows(MARKER.len())
        .position(|window| window == MARKER)
    else {
        return Vec::new();
    };
    output[start + MARKER.len()..]
        .split(|&byte| byte == 0)
        .filter_map(|entry| {
            let equals = entry.iter().position(|&byte| byte == b'=')?;
            let key = String::from_utf8(entry[..equals].to_vec()).ok()?;
            Some((key, OsString::from_vec(entry[equals + 1..].to_vec())))
        })
        .collect()
}

fn is_wanted(key: &str) -> bool {
    matches!(
        key.to_ascii_uppercase().as_str(),
        "PATH" | "KUBECONFIG" | "HTTP_PROXY" | "HTTPS_PROXY" | "ALL_PROXY" | "NO_PROXY"
    ) || ["AWS_", "AZURE_", "CLOUDSDK_", "GOOGLE_"]
        .iter()
        .any(|prefix| key.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_variables_after_the_marker() {
        let output = b"Welcome! A=1\n__SAIL_ENVIRONMENT__PATH=/bin:/opt/bin\0EMPTY=\0X=a=b\nc\0";
        let expected = [("PATH", "/bin:/opt/bin"), ("EMPTY", ""), ("X", "a=b\nc")]
            .map(|(key, value)| (key.to_string(), OsString::from(value)));
        assert_eq!(parse(output), expected);
        assert!(parse(b"shell failed").is_empty());
    }

    #[test]
    fn wants_what_kubectl_needs() {
        assert!(is_wanted("PATH"));
        assert!(is_wanted("AWS_PROFILE"));
        assert!(is_wanted("https_proxy"));
        assert!(!is_wanted("DYLD_INSERT_LIBRARIES"));
    }
}
