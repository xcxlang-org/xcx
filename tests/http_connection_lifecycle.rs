#[path = "network_qualification/http_client.rs"]
mod http_client;
#[path = "network_qualification/http_peer.rs"]
mod http_peer;
#[path = "mail_preparation/heap_measurement.rs"]
mod heap_measurement;

#[global_allocator]
static ALLOCATOR: heap_measurement::MeasuringAllocator = heap_measurement::MeasuringAllocator;

use std::thread;
use std::time::{Duration, Instant};

use http_peer::HttpPeer;
use xcx::runtime::network::NetworkProtocol;
use xcx::vm::core::vm::VM;

fn wait_until(timeout: Duration, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + timeout;
    while !condition() {
        assert!(Instant::now() < deadline, "HTTP connection lifecycle deadline exceeded");
        thread::sleep(Duration::from_millis(10));
    }
}

fn check_origin_eviction() {
    let peers = (0..25).map(|_| HttpPeer::new()).collect::<Vec<_>>();
    let vm = VM::new();
    let before = xcx::runtime::memory::sample_process_memory().unwrap();
    let heap = heap_measurement::measure(|| {
        for _ in 0..4 {
            for peer in &peers {
                assert_eq!(http_client::request(&vm, &peer.url(), 10_000), (200, None, 2));
            }
        }
    });
    wait_until(Duration::from_secs(10), || peers.iter().map(HttpPeer::connections).sum::<usize>() == 16);
    let first_driver = vm.network_runtime().execute(NetworkProtocol::Smtp, async { thread::current().id() }).unwrap();
    let second_driver = vm.network_runtime().execute(NetworkProtocol::Http, async { thread::current().id() }).unwrap();
    assert_eq!(first_driver, second_driver);
    assert_eq!(peers.iter().map(HttpPeer::requests).sum::<usize>(), 100);
    let after = xcx::runtime::memory::sample_process_memory().unwrap();
    println!("Origin churn heap peak_bytes={}, retained_bytes={}; before={before:?}, after={after:?}; sockets=16, driver={first_driver:?}", heap.peak_bytes, heap.retained_bytes);
    assert!(heap.retained_bytes < 16 * 1024 * 1024, "{heap:?}");
    drop(vm);
    wait_until(Duration::from_secs(10), || peers.iter().all(|peer| peer.connections() == 0));
}

fn check_closed_connections() {
    let peer = HttpPeer::new();
    let vm = VM::new();
    assert_eq!(http_client::request(&vm, &peer.url(), 10_000), (200, None, 2));
    peer.close_connections();
    wait_until(Duration::from_secs(10), || peer.connections() == 0);
    let recycled = http_client::request(&vm, &peer.url(), 10_000);
    assert!(matches!(recycled.0, 0 | 200), "{recycled:?}");
    if recycled.0 == 0 { assert!(recycled.1.is_some()); }
    assert_eq!(http_client::request(&vm, &peer.url(), 10_000), (200, None, 2));
    assert_eq!(peer.requests(), 2 + usize::from(recycled.0 == 200));
    println!("Closed pooled socket result {recycled:?}");
    drop(vm);
    wait_until(Duration::from_secs(10), || peer.connections() == 0);
}

fn check_idle_expiry() {
    let peer = HttpPeer::new();
    let vm = VM::new();
    assert_eq!(http_client::request(&vm, &peer.url(), 10_000), (200, None, 2));
    assert_eq!(peer.connections(), 1);
    let idle_since = Instant::now();
    wait_until(Duration::from_secs(110), || peer.connections() == 0);
    let elapsed = idle_since.elapsed();
    assert!(elapsed >= Duration::from_secs(85), "Idle connection expired early after {elapsed:?}");
    println!("Idle HTTP socket closed after {} ms", elapsed.as_millis());
    assert_eq!(http_client::request(&vm, &peer.url(), 10_000), (200, None, 2));
    assert_eq!(peer.requests(), 2);
    drop(vm);
    wait_until(Duration::from_secs(10), || peer.connections() == 0);
}

#[test]
fn origin_eviction_stale_connections_idle_expiry_and_vm_drop_release_sockets() {
    check_origin_eviction();
    check_closed_connections();
    check_idle_expiry();
}
