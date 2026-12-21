//! Custom iced executor backed by the application-owned Tokio runtime

use std::{cell::RefCell, future::Future, io, marker::PhantomData, rc::Rc};

use iced::Executor;
use tokio::runtime::Handle;

thread_local! {
    static INSTALLED_HANDLE: RefCell<Option<Handle>> = const { RefCell::new(None) };
}

/// Guard that keeps a Tokio runtime handle installed for [`SharedTokioExecutor::new`]
///
/// Restores the previous thread-local handle when dropped, including during unwinding
#[derive(Debug)]
pub struct RuntimeScope {
    previous: Option<Handle>,
    _not_send: PhantomData<Rc<()>>,
}

impl Drop for RuntimeScope {
    fn drop(&mut self) {
        INSTALLED_HANDLE.with(|slot| {
            *slot.borrow_mut() = self.previous.take();
        });
    }
}

/// Installs a Tokio runtime handle on the current thread so [`SharedTokioExecutor::new`]
/// attaches iced futures and subscriptions to the application-owned runtime
///
/// Callers must not hold an active `Handle::enter` guard on the UI thread while running
/// `iced_winit`, because compositor creation calls [`Executor::block_on`]
#[must_use]
pub fn install_runtime(handle: Handle) -> RuntimeScope {
    let previous = INSTALLED_HANDLE.with(|slot| slot.borrow_mut().replace(handle));
    RuntimeScope {
        previous,
        _not_send: PhantomData,
    }
}

/// Iced [`Executor`] that delegates `spawn`, `enter`, and `block_on` to an existing
/// Tokio runtime handle instead of spawning a separate runtime
#[derive(Debug)]
pub struct SharedTokioExecutor {
    handle: Handle,
}

impl Executor for SharedTokioExecutor {
    fn new() -> Result<Self, io::Error> {
        let handle = INSTALLED_HANDLE
            .with(|slot| slot.borrow().clone())
            .ok_or_else(|| {
                io::Error::other("no Tokio runtime handle installed for SharedTokioExecutor")
            })?;
        Ok(Self { handle })
    }

    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        drop(self.handle.spawn(future));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.handle.block_on(future)
    }

    fn enter<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guard = self.handle.enter();
        f()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::oneshot;

    use super::*;

    fn test_runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("build test Tokio runtime")
    }

    #[test]
    fn new_errors_without_installed_runtime() {
        let result = SharedTokioExecutor::new();
        assert!(result.is_err());
    }

    #[test]
    fn install_runtime_restores_previous_handle_on_drop() {
        let first = test_runtime();
        let second = test_runtime();
        let first_id = first.handle().id();
        let second_id = second.handle().id();

        {
            let _outer = install_runtime(first.handle().clone());
            let outer_exec = SharedTokioExecutor::new().expect("outer executor");
            assert_eq!(outer_exec.handle.id(), first_id);

            {
                let _inner = install_runtime(second.handle().clone());
                let inner_exec = SharedTokioExecutor::new().expect("inner executor");
                assert_eq!(inner_exec.handle.id(), second_id);
            }

            let restored_exec = SharedTokioExecutor::new().expect("restored executor");
            assert_eq!(restored_exec.handle.id(), first_id);
        }

        assert!(SharedTokioExecutor::new().is_err());
        second.shutdown_timeout(Duration::from_secs(1));
        first.shutdown_timeout(Duration::from_secs(1));
    }

    #[test]
    fn executor_uses_caller_runtime_for_spawn_enter_and_block_on() {
        let runtime = test_runtime();
        let expected_id = runtime.handle().id();

        let scope = install_runtime(runtime.handle().clone());
        let executor = SharedTokioExecutor::new().expect("shared executor");

        let entered_id = executor.enter(|| Handle::current().id());
        assert_eq!(entered_id, expected_id);

        let (tx, rx) = oneshot::channel();
        executor.spawn(async move {
            tokio::time::sleep(Duration::from_millis(5)).await;
            let _ = tx.send(Handle::current().id());
        });

        let spawned_id = executor.block_on(async move {
            assert_eq!(Handle::current().id(), expected_id);
            tokio::time::timeout(Duration::from_secs(1), rx)
                .await
                .expect("spawned task finishes")
                .expect("sender alive")
        });
        assert_eq!(spawned_id, expected_id);

        drop(executor);
        drop(scope);
        runtime.shutdown_timeout(Duration::from_secs(1));
    }
}
