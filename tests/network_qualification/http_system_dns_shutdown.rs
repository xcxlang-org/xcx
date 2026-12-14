use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::future::{Either, select};
use reqwest::dns::{Name, Resolve};
use tokio::sync::oneshot;

use crate::runtime::network::{NetworkProtocol, NetworkRuntime};

use super::{HttpResolver, resolve_system};

const DEADLINE: Duration = Duration::from_secs(10);

#[test]
fn cancelled_dns_waits_keep_their_slots_until_blocking_resolution_exits() {
    let runtime = Arc::new(NetworkRuntime::default());
    let resolver = Arc::new(HttpResolver::default());
    let (entered, started) = mpsc::channel();
    let mut waiting = Vec::new();
    let mut cancellations = Vec::new();
    let mut releases = Vec::new();

    for _ in 0..2 {
        let (cancel, cancelled) = oneshot::channel::<()>();
        let (release, released) = mpsc::channel::<()>();
        let runtime = Arc::clone(&runtime);
        let resolver = Arc::clone(&resolver);
        let entered = entered.clone();
        cancellations.push(cancel);
        releases.push(release);
        waiting.push(thread::spawn(move || runtime.execute(NetworkProtocol::Http, async move {
            let lookup = resolver.lookup(move || {
                entered.send(()).unwrap();
                released.recv_timeout(DEADLINE).unwrap();
                resolve_system("localhost")
            });
            match select(lookup, cancelled).await {
                Either::Right((Ok(()), lookup)) => drop(lookup),
                _ => panic!("The caller must cancel while the DNS worker is still blocked"),
            }
        })));
    }

    for _ in 0..2 { started.recv_timeout(DEADLINE).unwrap(); }
    for cancel in cancellations { cancel.send(()).unwrap(); }
    for operation in waiting { operation.join().unwrap().unwrap(); }

    let resolver = Arc::clone(&resolver);
    let saturated = runtime.execute(NetworkProtocol::Http, async move {
        resolver.resolve("localhost".parse::<Name>().unwrap()).await.err().map(|error| error.to_string())
    }).unwrap();
    assert_eq!(saturated.as_deref(), Some("HTTP DNS capacity exhausted"));

    let (closed, shutdown_result) = mpsc::channel();
    let owner = Arc::clone(&runtime);
    let shutdown = thread::spawn(move || closed.send(owner.shutdown()).unwrap());
    let deadline = Instant::now() + DEADLINE;
    while runtime.is_running() {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert!(matches!(shutdown_result.try_recv(), Err(mpsc::TryRecvError::Empty)));
    for release in releases { release.send(()).unwrap(); }
    assert_eq!(shutdown_result.recv_timeout(DEADLINE).unwrap(), Ok(()));
    shutdown.join().unwrap();
}
