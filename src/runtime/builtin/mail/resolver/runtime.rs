use hickory_resolver::net::runtime::{RuntimeProvider, Spawn, TokioRuntimeProvider};
use parking_lot::Mutex;
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;
use tracing::{instrument::WithSubscriber, subscriber::NoSubscriber};

#[derive(Clone)]
pub struct QuietRuntime {
    io: TokioRuntimeProvider,
    handle: QuietHandle,
}

impl QuietRuntime {
    pub fn new(scope: &TaskScope) -> Self {
        Self { io: TokioRuntimeProvider::default(), handle: QuietHandle(Arc::clone(&scope.tasks)) }
    }
}

pub struct TaskScope {
    tasks: Arc<Mutex<Option<JoinSet<()>>>>,
}

impl Default for TaskScope {
    fn default() -> Self { Self { tasks: Arc::new(Mutex::new(Some(JoinSet::new()))) } }
}

impl TaskScope {
    pub async fn close(self) {
        let tasks = self.tasks.lock().take();
        if let Some(mut tasks) = tasks { tasks.shutdown().await; }
    }
}

impl Drop for TaskScope {
    fn drop(&mut self) {
        let tasks = self.tasks.lock().take();
        drop(tasks);
    }
}

#[derive(Clone)]
pub struct QuietHandle(Arc<Mutex<Option<JoinSet<()>>>>);

impl Spawn for QuietHandle {
    fn spawn_bg(&mut self, future: impl Future<Output = ()> + Send + 'static) {
        if let Some(tasks) = self.0.lock().as_mut() {
            tasks.spawn(future.with_subscriber(NoSubscriber::default()));
            while tasks.try_join_next().is_some() {}
        }
    }
}

impl RuntimeProvider for QuietRuntime {
    type Handle = QuietHandle;
    type Timer = <TokioRuntimeProvider as RuntimeProvider>::Timer;
    type Udp = <TokioRuntimeProvider as RuntimeProvider>::Udp;
    type Tcp = <TokioRuntimeProvider as RuntimeProvider>::Tcp;

    fn create_handle(&self) -> Self::Handle { self.handle.clone() }

    fn connect_tcp(&self, server: SocketAddr, local: Option<SocketAddr>, timeout: Option<Duration>) -> Pin<Box<dyn Future<Output = io::Result<Self::Tcp>> + Send>> {
        Box::pin(self.io.connect_tcp(server, local, timeout).with_subscriber(NoSubscriber::default()))
    }

    fn bind_udp(&self, local: SocketAddr, server: SocketAddr) -> Pin<Box<dyn Future<Output = io::Result<Self::Udp>> + Send>> {
        Box::pin(self.io.bind_udp(local, server).with_subscriber(NoSubscriber::default()))
    }
}
