//! Runs work of the core away from the window.
//!
//! The core waits for servers with Tokio, which GPUI does not use. So its work
//! runs on threads of its own, and only the result comes back to the view.

use std::pin::Pin;
use std::sync::LazyLock;
use std::task::{Context, Poll};

use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;
use unikat_core::{Error, Result};

/// Lives as long as Unikat. Work that still runs when Unikat quits ends with
/// it, as it would with a crash.
static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("unikat-core")
        .enable_all()
        .build()
        .expect("the system can start threads")
});

/// Work that runs in the background. Dropping it calls the work off.
pub struct Work<T>(JoinHandle<Result<T>>);

/// Starts work of the core. The result can be awaited in a task of GPUI. If
/// the work crashes, that is an error like any other.
pub fn run<T: Send + 'static>(work: impl Future<Output = Result<T>> + Send + 'static) -> Work<T> {
    Work(RUNTIME.spawn(work))
}

impl<T> Future for Work<T> {
    type Output = Result<T>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Result<T>> {
        Pin::new(&mut self.0)
            .poll(cx)
            .map(|result| result.unwrap_or_else(|error| Err(Error::Internal(error.to_string()))))
    }
}

impl<T> Drop for Work<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}
