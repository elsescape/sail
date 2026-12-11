use std::{
    future::Future,
    pin::Pin,
    sync::LazyLock,
    task::{Context, Poll},
};

use anyhow::{Result, anyhow};
use tokio::{runtime::Runtime, task::JoinHandle};

pub(super) static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .thread_name("sail-k8s")
        .enable_all()
        .build()
        .expect("failed to start the tokio runtime")
});

/// Runs `future` on the tokio runtime and returns a handle that GPUI's executor can await.
///
/// Dropping the handle cancels the work, so replacing a GPUI `Task` also stops its request.
pub fn spawn<T: Send + 'static>(
    future: impl Future<Output = Result<T>> + Send + 'static,
) -> impl Future<Output = Result<T>> {
    Handle(RUNTIME.spawn(future))
}

struct Handle<T>(JoinHandle<Result<T>>);

impl<T> Future for Handle<T> {
    type Output = Result<T>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0)
            .poll(cx)
            .map(|joined| joined.unwrap_or_else(|error| Err(anyhow!("background task: {error}"))))
    }
}

impl<T> Drop for Handle<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}
