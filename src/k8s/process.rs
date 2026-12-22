//! Running `kubectl` for as long as it has something to say.

use std::{
    process::Stdio,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

use anyhow::{Context as _, Result};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader},
    process::{Child, ChildStderr, ChildStdout, Command},
};

use super::{kubeconfig, kubectl::kubectl};

/// Every program that may be running.
static CHILDREN: Mutex<Vec<Weak<Mutex<Option<Child>>>>> = Mutex::new(Vec::new());

/// Ends all programs, which would otherwise go on after the app has quit.
pub fn kill_all() {
    super::tunnel::stop_all();
    let children = std::mem::take(&mut *lock(&CHILDREN));
    for child in children.iter().filter_map(Weak::upgrade) {
        SharedChild(child).kill();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A program that can be ended at once, even when the app is about to quit.
#[derive(Clone, Default)]
pub(super) struct SharedChild(Arc<Mutex<Option<Child>>>);

impl SharedChild {
    /// Starts `kubectl` for `context`, and returns what it has to say.
    pub(super) fn start(
        &self,
        context: &str,
        args: &[String],
    ) -> Result<(ChildStdout, ChildStderr)> {
        let mut child = Command::new(kubectl())
            .env("KUBECONFIG", kubeconfig::files().variable(context))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("cannot run kubectl")?;
        let output = child.stdout.take().context("kubectl has no output")?;
        let errors = child.stderr.take().context("kubectl has no errors")?;
        *self.lock() = Some(child);
        let mut children = lock(&CHILDREN);
        let own = Arc::downgrade(&self.0);
        children.retain(|child| child.strong_count() > 0 && !child.ptr_eq(&own));
        children.push(own);
        Ok((output, errors))
    }

    /// Waits until it has ended, and returns whether it succeeded.
    pub(super) async fn finish(&self) -> bool {
        let child = self.lock().take();
        match child {
            Some(mut child) => child.wait().await.is_ok_and(|status| status.success()),
            None => false,
        }
    }

    pub(super) fn kill(&self) {
        if let Some(child) = self.lock().as_mut() {
            // It may have ended by itself.
            child.start_kill().ok();
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Child>> {
        lock(&self.0)
    }
}

/// Longer lines are cut into several, so that a program that never ends its line cannot use up all
/// memory.
const MAX_LINE: u64 = 1 << 15;

/// Lines of output, including their ends.
pub(super) struct Lines<T>(BufReader<T>);

impl<T: AsyncRead + Unpin> Lines<T> {
    pub(super) fn of(stream: T) -> Self {
        Self(BufReader::new(stream))
    }

    pub(super) async fn next(&mut self) -> Option<String> {
        let mut line = Vec::new();
        // Not everything that a program writes is text.
        let mut limited = (&mut self.0).take(MAX_LINE);
        match limited.read_until(b'\n', &mut line).await {
            Ok(1..) => Some(String::from_utf8_lossy(&line).into_owned()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cuts_lines_that_are_too_long() {
        let max = usize::try_from(MAX_LINE).unwrap();
        let text = format!("a\n\n{}b\nc", "x".repeat(max));
        let mut lines = Lines::of(text.as_bytes());
        let mut found = Vec::new();
        while let Some(line) = lines.next().await {
            found.push(line);
        }
        assert_eq!(found, ["a\n", "\n", &"x".repeat(max), "b\n", "c"]);
    }
}
