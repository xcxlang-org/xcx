use std::sync::{Arc, Barrier};
use xcx::mail::contract::{MailError, SEND_WORKSPACE_LIMIT, WORKSPACE_LIMIT};
use xcx::runtime::builtin::mail::resources::{MailResources, Usage};
use xcx::runtime::builtin::mail::template::{escape, render};
use xcx::vm::core::vm::{ExecutionSession, VM};
use xcx::vm::object::JsonVal;

#[test]
fn aggregate_workspace_rejects_overflow_without_consuming_capacity() {
    let resources = MailResources::default();
    let mut first = resources.workspace();
    first.reserve(WORKSPACE_LIMIT - 1).unwrap();
    let mut second = resources.workspace();
    second.reserve(1).unwrap();
    assert_eq!(second.reserve(1), Err(MailError::Capacity));
    assert_eq!(first.reserve(usize::MAX), Err(MailError::Capacity));
    assert_eq!(first.bytes(), WORKSPACE_LIMIT - 1);
    assert_eq!(second.bytes(), 1);
    assert_eq!(resources.usage().workspace_bytes, WORKSPACE_LIMIT);
    drop(first);
    second.release(1);
    assert_eq!(resources.usage(), Usage::default());
}

#[test]
fn sends_share_two_fail_fast_slots_and_individual_byte_limits() {
    let resources = Arc::new(MailResources::default());
    let mut first = resources.admit_send().unwrap();
    let mut second = resources.admit_send().unwrap();
    first.reserve(SEND_WORKSPACE_LIMIT).unwrap();
    second.reserve(SEND_WORKSPACE_LIMIT).unwrap();
    assert_eq!(first.reserve(1), Err(MailError::Capacity));
    assert_eq!(second.reserve(usize::MAX), Err(MailError::Capacity));
    let other = resources.clone();
    std::thread::spawn(move || {
        assert!(matches!(other.admit_send(), Err(MailError::Capacity)));
    }).join().unwrap();
    drop(first);
    let replacement = resources.admit_send().unwrap();
    assert_eq!(resources.usage().active_sends, 2);
    drop(replacement);
    drop(second);
    assert_eq!(resources.usage(), Usage::default());
}

#[test]
fn unwind_releases_send_slots_and_workspace() {
    let resources = MailResources::default();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut lease = resources.admit_send().unwrap();
        lease.reserve(4096).unwrap();
        panic!("exercise lease unwinding");
    }));
    assert!(result.is_err());
    assert_eq!(resources.usage(), Usage::default());
}

#[test]
fn rendering_shares_send_capacity_and_returns_it_on_every_outcome() {
    let resources = MailResources::default();
    let mut occupied = resources.workspace();
    occupied.reserve(WORKSPACE_LIMIT).unwrap();
    assert_eq!(escape("hello", &resources), Err(MailError::Capacity));
    assert_eq!(resources.usage().workspace_bytes, WORKSPACE_LIMIT);
    drop(occupied);
    let data = JsonVal::from_serde(serde_json::json!({"name":"Alice"}));
    assert!(render("prefix {{absent}}", &data, true, &resources).is_err());
    assert_eq!(resources.usage(), Usage::default());
    assert_eq!(render("Hello {{name}}", &data, true, &resources).unwrap(), b"Hello Alice");
    assert_eq!(resources.usage(), Usage::default());
}

#[test]
fn simultaneous_reservations_cannot_oversubscribe_the_vm_budget() {
    let resources = Arc::new(MailResources::default());
    let barrier = Arc::new(Barrier::new(3));
    let threads: Vec<_> = (0..2).map(|_| {
        let resources = resources.clone();
        let barrier = barrier.clone();
        std::thread::spawn(move || {
            let mut lease = resources.workspace();
            lease.reserve(WORKSPACE_LIMIT / 2).unwrap();
            barrier.wait();
            barrier.wait();
        })
    }).collect();
    barrier.wait();
    assert_eq!(resources.usage().workspace_bytes, WORKSPACE_LIMIT);
    assert_eq!(resources.workspace().reserve(1), Err(MailError::Capacity));
    barrier.wait();
    for thread in threads { thread.join().unwrap(); }
    assert_eq!(resources.usage(), Usage::default());
}

#[test]
fn isolated_sessions_do_not_reset_resources_and_distinct_vms_are_independent() {
    let first = Arc::new(VM::new());
    let second = VM::new();
    let mut lease = first.mail_resources().admit_send().unwrap();
    lease.reserve(4096).unwrap();
    let session = ExecutionSession::fork(&first);
    assert_eq!(first.mail_resources().usage(), Usage { workspace_bytes: 4096, active_sends: 1 });
    assert_eq!(second.mail_resources().usage(), Usage::default());
    drop(session);
    assert_eq!(first.mail_resources().usage().workspace_bytes, 4096);
    drop(lease);
    assert_eq!(first.mail_resources().usage(), Usage::default());
}
