use std::cell::Cell;
use std::fmt;
use std::future::Future;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use parking_lot::{Condvar, Mutex};
use tokio::runtime::{Builder, Handle};
use tokio::sync::{Semaphore, SemaphorePermit, oneshot};

const HTTP_OPERATION_LIMIT: usize = 8;
const BLOCKING_THREAD_LIMIT: usize = 2;

thread_local! {
    static NETWORK_DRIVER: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy)]
pub enum NetworkProtocol {
    Http,
    Smtp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkRuntimeError {
    Capacity,
    Reentrant,
    Closed,
    Startup,
    Aborted,
}

impl fmt::Display for NetworkRuntimeError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::Capacity => "Network operation limit reached",
            Self::Reentrant => "Synchronous network calls cannot run on the network driver",
            Self::Closed => "Network runtime is closed",
            Self::Startup => "Network runtime could not start",
            Self::Aborted => "Network operation was interrupted",
        })
    }
}

impl std::error::Error for NetworkRuntimeError {}

pub struct NetworkRuntime {
    state: Mutex<State>,
    stopped: Condvar,
    http: Semaphore,
    smtp: Semaphore,
}

pub(crate) struct NetworkOperation<'a> {
    runtime: &'a NetworkRuntime,
    _permit: SemaphorePermit<'a>,
}

enum State {
    Dormant,
    Running(Driver),
    Stopping,
    Stopped(Result<(), NetworkRuntimeError>),
}

struct Driver {
    handle: Handle,
    shutdown: oneshot::Sender<()>,
    thread: JoinHandle<()>,
}

impl Default for NetworkRuntime {
    fn default() -> Self {
        Self {
            state: Mutex::new(State::Dormant),
            stopped: Condvar::new(),
            http: Semaphore::new(HTTP_OPERATION_LIMIT),
            smtp: Semaphore::new(crate::mail::contract::CONCURRENT_SEND_LIMIT),
        }
    }
}

impl Driver {
    fn start() -> Result<Self, NetworkRuntimeError> {
        let (ready, started) = mpsc::sync_channel(1);
        let (shutdown, stopped) = oneshot::channel();
        let thread = thread::Builder::new().name("xcx-network".to_owned()).spawn(move || {
            NETWORK_DRIVER.set(true);
            if let Ok(runtime) = Builder::new_current_thread()
                .enable_all()
                .max_blocking_threads(BLOCKING_THREAD_LIMIT)
                .build()
            {
                if ready.send(runtime.handle().clone()).is_ok() {
                    let _ = runtime.block_on(stopped);
                }
            }
        }).map_err(|_| NetworkRuntimeError::Startup)?;
        match started.recv() {
            Ok(handle) => Ok(Self { handle, shutdown, thread }),
            Err(_) => {
                let _ = thread.join();
                Err(NetworkRuntimeError::Startup)
            }
        }
    }

    fn stop(self) -> Result<(), NetworkRuntimeError> {
        let _ = self.shutdown.send(());
        self.thread.join().map_err(|_| NetworkRuntimeError::Aborted)
    }
}

impl NetworkRuntime {
    pub fn is_running(&self) -> bool {
        matches!(*self.state.lock(), State::Running(_))
    }

    pub fn execute<F, T>(&self, protocol: NetworkProtocol, operation: F) -> Result<T, NetworkRuntimeError>
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        self.admit(protocol)?.execute(operation)
    }

    pub(crate) fn admit(&self, protocol: NetworkProtocol) -> Result<NetworkOperation<'_>, NetworkRuntimeError> {
        if NETWORK_DRIVER.get() {
            return Err(NetworkRuntimeError::Reentrant);
        }
        if matches!(*self.state.lock(), State::Stopping | State::Stopped(_)) {
            return Err(NetworkRuntimeError::Closed);
        }
        let capacity = match protocol {
            NetworkProtocol::Http => &self.http,
            NetworkProtocol::Smtp => &self.smtp,
        };
        let permit = capacity.try_acquire().map_err(|_| NetworkRuntimeError::Capacity)?;
        Ok(NetworkOperation { runtime: self, _permit: permit })
    }

    pub fn shutdown(&self) -> Result<(), NetworkRuntimeError> {
        if NETWORK_DRIVER.get() {
            return Err(NetworkRuntimeError::Reentrant);
        }

        let driver = {
            let mut state = self.state.lock();
            while matches!(*state, State::Stopping) {
                self.stopped.wait(&mut state);
            }
            if let State::Stopped(result) = *state {
                return result;
            }
            std::mem::replace(&mut *state, State::Stopping)
        };

        let result = match driver {
            State::Running(driver) => driver.stop(),
            _ => Ok(()),
        };
        *self.state.lock() = State::Stopped(result);
        self.stopped.notify_all();
        result
    }
}

impl NetworkOperation<'_> {
    pub(crate) fn execute<F, T>(&self, operation: F) -> Result<T, NetworkRuntimeError>
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static,
    {
        let (reply, result) = mpsc::sync_channel(1);
        {
            let mut state = self.runtime.state.lock();
            if matches!(*state, State::Dormant) {
                *state = State::Running(Driver::start()?);
            }
            let State::Running(driver) = &*state else {
                return Err(NetworkRuntimeError::Closed);
            };
            driver.handle.spawn(async move {
                let output = operation.await;
                let _ = reply.send(output);
            });
        }
        result.recv().map_err(|_| NetworkRuntimeError::Aborted)
    }
}

impl Drop for NetworkRuntime {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
