#[path = "common/artifacts.rs"]
mod artifacts;
#[path = "mail_preparation/heap_measurement.rs"]
mod heap_measurement;
#[path = "mail_m4/smtp_peer.rs"]
mod smtp_peer;

use artifacts::ArtifactDirectory;
use smtp_peer::{Peer, TIMEOUT};
use std::alloc::{GlobalAlloc, Layout};
use std::fs::{self, File};
use std::net::SocketAddr;
use std::process::{Command, Stdio};
use std::sync::{Arc, atomic::{AtomicUsize, Ordering}, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::mail::contract::{MailError, MESSAGE_SIZE_LIMIT, SEND_WORKSPACE_LIMIT, TEMPLATE_OUTPUT_LIMIT, WORKSPACE_LIMIT};
use xcx::runtime::builtin::mail::{TemplateOperation, config::{MailConfig, SecurityMode}, evaluate, resources::Usage};
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::core::{executor::Executor, vm::{SharedContext, VM}};
use xcx::vm::object::{JsonObj, JsonVal, MailObj, StringObj};
use xcx::vm::opcode::Chunk;
use xcx::vm::value::Value;

const MODES: &[(bool, bool)] = &[(false, false), (true, false), (false, true), (true, true)];
const BODY_BYTES: usize = MESSAGE_SIZE_LIMIT - 4096;
const CHILD_MARKER: &str = "XCX_M4_LIFECYCLE_CHILD";
static FAIL_ALLOCATION_AT: AtomicUsize = AtomicUsize::new(usize::MAX);

struct MailTestAllocator;

#[global_allocator]
static ALLOCATOR: MailTestAllocator = MailTestAllocator;

fn deny_allocation(bytes: usize) -> bool {
    let limit = FAIL_ALLOCATION_AT.load(Ordering::Relaxed);
    bytes >= limit && FAIL_ALLOCATION_AT.compare_exchange(limit, usize::MAX, Ordering::Relaxed, Ordering::Relaxed).is_ok()
}

unsafe impl GlobalAlloc for MailTestAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if deny_allocation(layout.size()) { return std::ptr::null_mut(); }
        unsafe { heap_measurement::MeasuringAllocator.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if deny_allocation(layout.size()) { return std::ptr::null_mut(); }
        unsafe { heap_measurement::MeasuringAllocator.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, bytes: usize) -> *mut u8 {
        if deny_allocation(bytes) { return std::ptr::null_mut(); }
        unsafe { heap_measurement::MeasuringAllocator.realloc(pointer, layout, bytes) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { heap_measurement::MeasuringAllocator.dealloc(pointer, layout); }
    }
}

struct OwnedValue(Value);

impl Drop for OwnedValue {
    fn drop(&mut self) { unsafe { self.0.dec_ref(); } }
}

fn text(bytes: impl Into<Vec<u8>>) -> Arc<StringObj> { Arc::new(StringObj::new(bytes.into())) }

fn near_limit_body() -> Arc<StringObj> {
    let mut bytes = vec![b'x'; BODY_BYTES];
    for line in bytes.chunks_exact_mut(76) { line[74..].copy_from_slice(b"\r\n"); }
    text(bytes)
}

struct Delivery {
    vm: Arc<VM>,
    chunk: Arc<Chunk>,
    context: Arc<SharedContext>,
    mailer: OwnedValue,
}

impl Delivery {
    fn compile(address: SocketAddr, (no_jit, no_inline): (bool, bool)) -> Self {
        let mut parser = Parser::new(include_str!("fixtures/mail/send_vm_lifecycle.xcx"));
        let mut syntax = parser.parse_program();
        assert!(!parser.has_error);
        let mut interner = parser.into_interner();
        let diagnostics = Checker::new(&interner).check(&mut syntax, &mut SymbolTable::new());
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let mut compiler = Compiler::new();
        compiler.disable_inline = no_inline;
        let (_, constants, functions) = compiler.try_compile(&syntax, &mut interner).unwrap();
        let chunk = functions.iter().find(|function| function.name == "deliver").unwrap().clone();
        let context = Arc::new(SharedContext { constants, functions, http_req: None });
        let mut vm = VM::new();
        vm.disable_jit.store(no_jit, Ordering::Release);
        vm.jit_threshold = 1;
        let config = MailConfig {
            host: text(address.ip().to_string().into_bytes()), port: address.port(),
            security: SecurityMode::PlaintextLoopback, user: None, pass: None,
            from: text(b"sender@example.com".as_slice()), allow: vec!["example.com".to_owned()],
            rate: 100, retries: 3, dry_run: false,
        };
        let mailer = OwnedValue(Value::from_mail(Arc::new(MailObj { declaration: 1, config })));
        Self { vm: Arc::new(vm), chunk, context, mailer }
    }

    fn send(&self, body: Value) -> Result<OwnedValue, String> {
        let mut executor = Executor::new(self.vm.clone(), self.context.clone());
        let returned = executor.run_frame(self.chunk.clone(), &[self.mailer.0, body], &self.vm).map(OwnedValue);
        if let Some((_, message)) = executor.halt_state.take() {
            assert!(returned.is_none(), "an aborted send returned a value: {message}");
            Err(message)
        } else {
            Ok(returned.expect("send did not return a receipt"))
        }
    }

    fn assert_mode(&self, (no_jit, _): (bool, bool)) {
        assert_eq!(self.vm.disable_jit.load(Ordering::Acquire), no_jit);
        assert_eq!(self.chunk.jit_ptr.load(Ordering::Acquire).is_null(), no_jit);
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        unsafe {
            for value in self.context.constants.iter() { value.dec_ref(); }
            for function in self.context.functions.iter() {
                if let Some(value) = function.ret_default { value.dec_ref(); }
            }
        }
    }
}

fn assert_receipt(value: OwnedValue) {
    assert!(value.0.is_json());
    let json = value.0.as_json();
    let JsonVal::Object(fields) = &json.root else { panic!("expected an object receipt"); };
    let fields = fields.read();
    assert_eq!(fields.len(), 3);
    assert!(fields.iter().any(|(key, value)| key.as_str() == "accepted" && matches!(value, JsonVal::Int(1))));
    assert!(fields.iter().any(|(key, value)| key.as_str() == "dryRun" && matches!(value, JsonVal::Bool(false))));
    assert!(fields.iter().any(|(key, value)| key.as_str() == "messageId"
        && matches!(value, JsonVal::String(id) if id.data.ends_with(b"@example.com"))));
}

fn send_in_child(name: &str, daily_limit: &str) -> bool {
    if std::env::var_os(CHILD_MARKER).is_some() { return false; }
    let directory = ArtifactDirectory::new("mail_public_send_lifecycle");
    let stdout = directory.join("stdout.log");
    let stderr = directory.join("stderr.log");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env(CHILD_MARKER, "1").env("XCX_MAIL_DAILY_LIMIT", daily_limit)
        .stdin(Stdio::null()).stdout(Stdio::from(File::create(&stdout).unwrap()))
        .stderr(Stdio::from(File::create(&stderr).unwrap())).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            outcome => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("{name} child did not complete: {outcome:?}; logs in {}", directory.display());
            }
        }
    };
    let stdout = fs::read_to_string(stdout).unwrap();
    let stderr = fs::read_to_string(stderr).unwrap();
    assert!(status.success() && stdout.contains("1 passed"), "{stdout}\n{stderr}");
    print!("{stdout}{stderr}");
    directory.complete();
    true
}

#[test]
fn repeated_near_limit_public_sends_release_live_heap_and_leases() {
    if send_in_child("repeated_near_limit_public_sends_release_live_heap_and_leases", "100") { return; }
    let body = near_limit_body();
    let body_value = OwnedValue(Value::from_string(body.clone()));
    let warmup = OwnedValue(Value::from_string(text(b"warmup".as_slice())));
    for mode in MODES.iter().copied() {
        let peer = Peer::bind();
        let delivery = Delivery::compile(peer.address(), mode);
        thread::scope(|scope| {
            let relay = scope.spawn(|| {
                for index in 0..5 {
                    let mut session = peer.accept();
                    let size = session.read_message(|_| {});
                    if index != 0 { assert!((BODY_BYTES..=MESSAGE_SIZE_LIMIT).contains(&size), "MIME size {size}"); }
                    session.finish();
                }
            });
            assert_receipt(delivery.send(warmup.0).unwrap());
            delivery.assert_mode(mode);
            let heap = heap_measurement::measure(|| {
                for _ in 0..4 {
                    assert_receipt(delivery.send(body_value.0).unwrap());
                    assert_eq!(Arc::strong_count(&body), 2);
                    assert_eq!(delivery.vm.mail_resources().usage(), Usage::default());
                }
            });
            println!("public SMTP mode={mode:?} {heap:?}");
            assert!(heap.peak_bytes <= SEND_WORKSPACE_LIMIT, "{mode:?} {heap:?}");
            assert!(heap.retained_bytes < 1024 * 1024, "{mode:?} {heap:?}");
            relay.join().unwrap();
        });
        peer.assert_no_pending_connection();
        assert_eq!(delivery.vm.error_count.load(Ordering::Acquire), 0);
        delivery.vm.network_runtime().shutdown().unwrap();
    }
}

#[test]
fn mime_allocation_failure_releases_leases_before_consuming_daily_quota() {
    if send_in_child("mime_allocation_failure_releases_leases_before_consuming_daily_quota", "1") { return; }
    let body = OwnedValue(Value::from_string(near_limit_body()));
    let small_body = OwnedValue(Value::from_string(text(b"recovery".as_slice())));
    for mode in MODES.iter().copied() {
        let peer = Peer::bind();
        let delivery = Delivery::compile(peer.address(), mode);
        FAIL_ALLOCATION_AT.store(16 * 1024 * 1024, Ordering::Relaxed);
        let failure = delivery.send(body.0).err().expect("allocation failure should abort send");
        assert_eq!(FAIL_ALLOCATION_AT.swap(usize::MAX, Ordering::Relaxed), usize::MAX);
        assert!(failure.starts_with("R603:"), "{failure}");
        assert_eq!(delivery.vm.mail_resources().usage(), Usage::default());
        assert!(!delivery.vm.network_runtime().is_running());
        peer.assert_no_pending_connection();
        thread::scope(|scope| {
            let relay = scope.spawn(|| {
                let mut session = peer.accept();
                session.read_message(|_| {});
                session.finish();
            });
            assert_receipt(delivery.send(small_body.0).unwrap());
            relay.join().unwrap();
        });
        let exhausted = delivery.send(small_body.0).err().expect("one successful send exhausted the quota");
        assert!(exhausted.starts_with("R604: daily"), "{exhausted}");
        assert_eq!(delivery.vm.mail_resources().usage(), Usage::default());
        peer.assert_no_pending_connection();
        delivery.assert_mode(mode);
    }
}

#[test]
fn live_sends_and_rendering_share_one_bounded_workspace() {
    if send_in_child("live_sends_and_rendering_share_one_bounded_workspace", "100") { return; }
    let body = OwnedValue(Value::from_string(near_limit_body()));
    let source = OwnedValue(Value::from_string(text("{{part}}".repeat(10).into_bytes())));
    let fields = vec![(Arc::new("part".to_owned()), JsonVal::String(text(vec![b'x'; TEMPLATE_OUTPUT_LIMIT / 10])))];
    let data = OwnedValue(Value::from_json(Arc::new(JsonObj::new(JsonVal::Object(Arc::new(parking_lot::RwLock::new(fields)))))));
    for mode in MODES.iter().copied() {
        let peer = Peer::bind();
        let delivery = Delivery::compile(peer.address(), mode);
        let resources = delivery.vm.mail_resources();
        thread::scope(|scope| {
            let first = scope.spawn(|| delivery.send(body.0));
            let mut first_session = peer.accept();
            let first_size = first_session.read_message(|_| {});
            assert!((BODY_BYTES..=MESSAGE_SIZE_LIMIT).contains(&first_size));

            let second = scope.spawn(|| delivery.send(body.0));
            let mut second_session = peer.accept();
            let second_size = second_session.read_message(|_| {});
            assert!((BODY_BYTES..=MESSAGE_SIZE_LIMIT).contains(&second_size));

            let held = resources.usage();
            assert_eq!(held.active_sends, 2);
            assert!(held.workspace_bytes <= WORKSPACE_LIMIT && held.workspace_bytes > WORKSPACE_LIMIT - 16 * 1024 * 1024, "{held:?}");
            let blocked = evaluate(TemplateOperation::RenderText, source.0, data.0, resources).map(OwnedValue);
            assert!(matches!(blocked, Err(MailError::Capacity)));
            assert_eq!(resources.usage(), held);

            first_session.finish();
            second_session.finish();
            assert_receipt(first.join().unwrap().unwrap());
            assert_receipt(second.join().unwrap().unwrap());
        });
        assert_eq!(resources.usage(), Usage::default());
        let rendered = OwnedValue(evaluate(TemplateOperation::RenderText, source.0, data.0, resources).unwrap());
        assert_eq!(rendered.0.as_string().data.len(), TEMPLATE_OUTPUT_LIMIT);
        assert_eq!(resources.usage(), Usage::default());
        peer.assert_no_pending_connection();
        delivery.assert_mode(mode);
    }
}

#[test]
fn stopping_the_driver_preserves_the_smtp_acceptance_boundary() {
    if send_in_child("stopping_the_driver_preserves_the_smtp_acceptance_boundary", "100") { return; }
    let body = OwnedValue(Value::from_string(text(b"shutdown".as_slice())));
    for mode in MODES.iter().copied() {
        for (data_started, accepted, expected) in [(false, false, Some("R609:")), (true, false, Some("R610:")), (true, true, None)] {
            let peer = Peer::bind();
            let delivery = Delivery::compile(peer.address(), mode);
            thread::scope(|scope| {
                let (finished, result) = mpsc::sync_channel(1);
                let active = &delivery;
                let payload = body.0;
                let submit = scope.spawn(move || finished.send(active.send(payload)).unwrap());
                let mut session = peer.accept();
                if data_started { session.read_message(|_| {}); }
                if accepted { session.confirm(); }
                let usage = delivery.vm.mail_resources().usage();
                assert_eq!(usage.active_sends, 1);
                assert!(usage.workspace_bytes > 0 && usage.workspace_bytes <= SEND_WORKSPACE_LIMIT);

                delivery.vm.network_runtime().shutdown().unwrap();
                let outcome = result.recv_timeout(TIMEOUT).unwrap();
                match expected {
                    Some(code) => {
                        let error = outcome.err().expect("interrupted send must fail");
                        assert!(error.starts_with(code), "{mode:?} {error}");
                    }
                    None => assert_receipt(outcome.unwrap()),
                }
                session.expect_closed();
                submit.join().unwrap();
            });
            assert!(!delivery.vm.network_runtime().is_running());
            assert_eq!(delivery.vm.mail_resources().usage(), Usage::default());
            peer.assert_no_pending_connection();
            delivery.assert_mode(mode);
        }
    }
}
