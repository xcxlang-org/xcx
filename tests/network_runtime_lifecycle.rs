use std::future::pending;
use std::net::TcpListener;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use xcx::runtime::network::{NetworkProtocol, NetworkRuntime, NetworkRuntimeError};
use xcx::vm::core::vm::VM;

const TIMEOUT: Duration = Duration::from_secs(5);

#[test]
fn vm_runtime_starts_for_io_and_reuses_its_driver() {
    let vm = Arc::new(VM::new());
    assert!(!vm.network_runtime().is_running());
    let _ = vm.mail_resources();
    assert!(!vm.network_runtime().is_running());

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (peer_result, sent) = mpsc::sync_channel(1);
    let host = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let driver = host.block_on(async {
        let listener = tokio::net::TcpListener::from_std({
            listener.set_nonblocking(true).unwrap();
            listener
        }).unwrap();
        let peer = tokio::spawn(async move {
            let (mut peer, _) = listener.accept().await.unwrap();
            let mut request = [0; 4];
            peer.read_exact(&mut request).await.unwrap();
            peer.write_all(b"pong").await.unwrap();
            peer_result.send(request).unwrap();
        });
        let vm = Arc::clone(&vm);
        let driver = tokio::task::spawn_blocking(move || {
            let caller = thread::current().id();
            let driver = vm.network_runtime().execute(NetworkProtocol::Http, async move {
                tokio::time::timeout(TIMEOUT, async move {
                    let mut stream = TcpStream::connect(address).await.unwrap();
                    stream.write_all(b"ping").await.unwrap();
                    let mut reply = [0; 4];
                    stream.read_exact(&mut reply).await.unwrap();
                    (thread::current().id(), reply)
                }).await.unwrap()
            }).unwrap();
            assert_ne!(caller, driver.0);
            driver
        }).await.unwrap();
        peer.await.unwrap();
        driver
    });
    assert_eq!(driver.1, *b"pong");
    assert_eq!(sent.recv_timeout(TIMEOUT).unwrap(), *b"ping");
    assert!(vm.network_runtime().is_running());
    assert_eq!(vm.network_runtime().execute(NetworkProtocol::Smtp, async {
        thread::current().id()
    }), Ok(driver.0));
}

struct NotifyOnDrop(mpsc::Sender<()>);

impl Drop for NotifyOnDrop {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

#[test]
fn admission_is_separate_and_shutdown_cancels_inflight_operations() {
    let runtime = Arc::new(NetworkRuntime::default());
    let (entered, ready) = mpsc::channel();
    let (cancelled, dropped) = mpsc::channel();
    let mut operations = Vec::new();
    for _ in 0..8 {
        let runtime = Arc::clone(&runtime);
        let entered = entered.clone();
        let cancelled = NotifyOnDrop(cancelled.clone());
        operations.push(thread::spawn(move || runtime.execute(NetworkProtocol::Http, async move {
            let _cancelled = cancelled;
            entered.send(()).unwrap();
            pending::<()>().await;
        })));
    }
    for _ in 0..8 {
        ready.recv_timeout(TIMEOUT).unwrap();
    }
    assert_eq!(runtime.execute(NetworkProtocol::Http, async {}), Err(NetworkRuntimeError::Capacity));
    let nested = Arc::clone(&runtime);
    assert_eq!(runtime.execute(NetworkProtocol::Smtp, async move {
        nested.execute(NetworkProtocol::Http, async {})
    }), Ok(Err(NetworkRuntimeError::Reentrant)));

    assert_eq!(runtime.shutdown(), Ok(()));
    assert_eq!(runtime.shutdown(), Ok(()));
    assert!(!runtime.is_running());
    assert_eq!(runtime.execute(NetworkProtocol::Smtp, async {}), Err(NetworkRuntimeError::Closed));
    for operation in operations {
        assert_eq!(operation.join().unwrap(), Err(NetworkRuntimeError::Aborted));
        dropped.recv_timeout(TIMEOUT).unwrap();
    }
}
