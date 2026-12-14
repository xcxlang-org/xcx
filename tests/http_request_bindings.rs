#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::opcode::OpCode;

struct Peer {
    url: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Peer {
    fn start() -> Self {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr().to_ip().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                if let Some(request) = server.recv_timeout(Duration::from_millis(50)).unwrap() {
                    let body = serde_json::json!({
                        "method": request.method().as_str(), "path": request.url(),
                    });
                    request.respond(tiny_http::Response::from_string(body.to_string())).unwrap();
                }
            }
        });
        Self { url, stop, thread: Some(thread) }
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let result = thread.join();
            if !std::thread::panicking() { result.unwrap(); }
        }
    }
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn responses_have_independent_storage_in_functions_blocks_and_suspended_fibers() {
    let peer = Peer::start();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/http_request_bindings.xcx");
    for flags in [
        &["--threshold=1"][..], &["--no-jit"][..],
        &["--threshold=1", "--no-inline"][..], &["--no-jit", "--no-inline"][..],
    ] {
        let directory = ArtifactDirectory::new("http_request_bindings");
        let mut process = Process(Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(flags).arg(&fixture).env("XCX_HTTP_BINDING_URL", &peer.url)
            .current_dir(&directory).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().unwrap());
        let stdout = process.0.stdout.take().unwrap();
        let stderr = process.0.stderr.take().unwrap();
        let read = |mut pipe: Box<dyn Read + Send>| thread::spawn(move || {
            let mut output = String::new();
            pipe.read_to_string(&mut output).unwrap();
            output
        });
        let out = read(Box::new(stdout));
        let err = read(Box::new(stderr));
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            if let Some(status) = process.0.try_wait().unwrap() { break status; }
            assert!(Instant::now() < deadline, "HTTP binding fixture timed out: {flags:?}");
            thread::sleep(Duration::from_millis(10));
        };
        let stdout = out.join().unwrap();
        let stderr = err.join().unwrap();
        assert!(status.success(), "{flags:?}: {stdout}\n{stderr}");
        assert!(stderr.is_empty(), "{flags:?}: {stderr}");
        assert_eq!(stdout.lines().collect::<Vec<_>>(), ["FIBER_OK", "BINDINGS_OK"], "{flags:?}");
        directory.complete();
    }
}

#[test]
fn function_response_bindings_do_not_write_global_slots() {
    let source = r#"
        func pair() {
            net.request { url = "http://127.0.0.1/first" } as first;
            net.request { url = "http://127.0.0.1/second" } as second;
            >! first.body;
            >! second.body;
        }
        pair();
    "#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    assert!(!parser.has_error);
    let mut interner = parser.into_interner();
    let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
    assert!(errors.is_empty(), "{errors:?}");
    let mut compiler = Compiler::new();
    compiler.disable_inline = true;
    let compiled = compiler.try_compile_owned(&program, &mut interner).unwrap();
    let chunk = compiled.functions().iter().find(|chunk| chunk.name == "pair").unwrap();
    let destinations = chunk.bytecode.iter().filter_map(|opcode| match opcode {
        OpCode::HttpRequest { dst, .. } => Some(*dst), _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(destinations.len(), 2);
    assert_ne!(destinations[0], destinations[1], "{:?}", chunk.bytecode);
    assert!(!chunk.bytecode.iter().any(|opcode| matches!(opcode, OpCode::SetVar { .. })), "{:?}", chunk.bytecode);
}
