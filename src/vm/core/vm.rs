use std::sync::Arc;
use parking_lot::Mutex;
use std::sync::atomic::Ordering;

use crate::vm::value::Value;
pub use crate::vm::opcode::{OpCode, Chunk};

pub enum OpResult {
    Continue,
    Return(Option<Value>),
    Yield(Option<Value>),
    YieldWithTarget(u8, Option<Value>),
    Halt,
}

#[derive(Clone)]
pub struct SharedContext {
    pub constants: Arc<Vec<Value>>,
    pub functions: Arc<Vec<Arc<Chunk>>>,
    pub http_req: Option<Arc<std::sync::Mutex<Option<tiny_http::Request>>>>,
}

pub struct VM {
    arguments: Arc<Vec<String>>,
    pub globals: parking_lot::RwLock<Vec<Value>>,
    pub error_count: std::sync::atomic::AtomicUsize,
    pub jit: Mutex<crate::jit::JIT>,
    pub disable_jit: std::sync::atomic::AtomicBool,
    pub jit_threshold: u32,
    pub start_instant: std::time::Instant,
    pub stack_pool: Mutex<Vec<Vec<Value>>>,
    mail_resources: std::sync::OnceLock<crate::runtime::builtin::mail::resources::MailResources>,
    mail_quota: crate::runtime::builtin::mail::rate::MailQuota,
    mail_files: std::sync::OnceLock<Result<crate::runtime::builtin::mail::files::MailFiles, crate::runtime::builtin::mail::error::PreparationError>>,
    outbound_http: std::sync::OnceLock<Arc<crate::runtime::builtin::net::transport::HttpTransport>>,
    network_runtime: crate::runtime::network::NetworkRuntime,
}

impl VM {
    pub fn new() -> Self {
        Self::with_arguments(std::env::args_os().map(|arg| arg.to_string_lossy().into_owned()).collect())
    }

    pub fn with_arguments(arguments: Vec<String>) -> Self {
        let globals = vec![Value::from_bool(false); 65536];
        Self {
            arguments: Arc::new(arguments),
            globals: parking_lot::RwLock::new(globals),
            error_count: std::sync::atomic::AtomicUsize::new(0),
            jit: Mutex::new(crate::jit::JIT::new()),
            disable_jit: std::sync::atomic::AtomicBool::new(false),
            jit_threshold: 50,
            start_instant: std::time::Instant::now(),
            stack_pool: Mutex::new(Vec::new()),
            mail_resources: std::sync::OnceLock::new(),
            mail_quota: crate::runtime::builtin::mail::rate::MailQuota::from_env(),
            mail_files: std::sync::OnceLock::new(),
            outbound_http: std::sync::OnceLock::new(),
            network_runtime: crate::runtime::network::NetworkRuntime::default(),
        }
    }

    pub(crate) fn arguments(&self) -> &[String] {
        &self.arguments
    }

    pub(crate) fn arguments_value(&self) -> Value {
        Value::from_string_array(self.arguments.clone())
    }

    pub fn mail_resources(&self) -> &crate::runtime::builtin::mail::resources::MailResources {
        self.mail_resources.get_or_init(Default::default)
    }

    pub fn network_runtime(&self) -> &crate::runtime::network::NetworkRuntime {
        &self.network_runtime
    }

    pub(crate) fn mail_quota(&self) -> &crate::runtime::builtin::mail::rate::MailQuota {
        &self.mail_quota
    }

    pub(crate) fn mail_files(&self) -> Result<&crate::runtime::builtin::mail::files::MailFiles, crate::runtime::builtin::mail::error::PreparationError> {
        use crate::runtime::builtin::mail::{error::PreparationError, files::MailFiles};
        self.mail_files.get_or_init(|| {
            cap_std::fs::Dir::open_ambient_dir(".", cap_std::ambient_authority())
                .map(MailFiles::new).map_err(|_| PreparationError::AttachmentIo)
        }).as_ref().map_err(|error| *error)
    }

    pub(crate) fn outbound_http(&self) -> Arc<crate::runtime::builtin::net::transport::HttpTransport> {
        Arc::clone(self.outbound_http.get_or_init(Default::default))
    }

    pub fn run_compiled(self: &Arc<Self>, program: crate::compiler::CompiledProgram) -> Option<Value> {
        self.run(Arc::new(program.entry), program.context, &[])
    }

    pub fn run(self: &Arc<Self>, chunk: Arc<Chunk>, ctx: SharedContext, params: &[Value]) -> Option<Value> {
        self.ensure_jit_compiled(&chunk, &ctx.constants, &ctx.functions);
        let ctx = Arc::new(ctx);
        let mut executor = crate::vm::core::executor::Executor::new(self.clone(), ctx);
        let res = executor.run_frame(chunk, params, self);
        finish_top_level(&mut executor);
        res
    }


    pub fn run_isolated(self: &Arc<Self>, chunk: Arc<Chunk>, ctx: SharedContext, params: &[Value]) -> Option<Value> {
        let mut session = ExecutionSession::fork(self);
        session.run(chunk, ctx, params)
    }

    fn ensure_jit_compiled(self: &Arc<Self>, chunk: &Chunk, constants: &Arc<Vec<Value>>, functions: &Arc<Vec<Arc<Chunk>>>) {
        if chunk.is_fiber || self.disable_jit.load(Ordering::Acquire) || !chunk.jit_ptr.load(Ordering::Acquire).is_null() {
            return;
        }
        let mut jit = self.jit.lock();
        let func_id_idx = chunk.id;
        match jit.compile_method(func_id_idx, u32::MAX, chunk, constants, functions, "main") {
            Ok(ptr) => { chunk.jit_ptr.store(ptr as *mut _, Ordering::Release); }
            Err(e) => {
                eprintln!("[XCX] JIT disabled: code finalization failed for `main`: {e}. Falling back to the interpreter.");
                self.disable_jit.store(true, Ordering::Release);
            }
        }
    }

    pub fn get_global(&self, idx: usize) -> Value {
        if idx >= 65536 { return Value::from_bool(false); }
        self.globals.read()[idx]
    }

    pub fn set_global(&self, idx: usize, val: Value) {
        if idx >= 65536 { return; }
        if val.is_ptr() { unsafe { val.inc_ref(); } }
        let mut g = self.globals.write();
        let old = g[idx];
        g[idx] = val;
        drop(g);
        if old.is_ptr() { unsafe { old.dec_ref(); } }
    }
}

impl Drop for VM {
    fn drop(&mut self) {
        let g = self.globals.get_mut();
        for val in g.iter() {
            if val.is_ptr() { unsafe { val.dec_ref(); } }
        }
    }
}

thread_local! {
    static REQUEST_SCOPED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static REQUEST_FATAL_SURFACED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub struct RequestExecutionScope;

impl RequestExecutionScope {
    pub fn enter() -> Self {
        REQUEST_SCOPED.with(|c| c.set(true));
        REQUEST_FATAL_SURFACED.with(|c| c.set(false));
        Self
    }
}

impl Drop for RequestExecutionScope {
    fn drop(&mut self) {
        REQUEST_SCOPED.with(|c| c.set(false));
        REQUEST_FATAL_SURFACED.with(|c| c.set(false));
    }
}

pub fn request_scope_active() -> bool {
    REQUEST_SCOPED.with(|c| c.get())
}

pub fn note_request_fatal() {
    REQUEST_FATAL_SURFACED.with(|c| c.set(true));
}


pub fn take_request_fatal() -> bool {
    REQUEST_FATAL_SURFACED.with(|c| c.replace(false))
}

thread_local! {
    // A store through ACTIVE_EXECUTOR is not guaranteed visible in halt_pending after an opaque call.
    static FATAL_EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub fn fatal_epoch() -> u64 {
    FATAL_EPOCH.with(|c| c.get())
}

pub fn bump_fatal_epoch() {
    FATAL_EPOCH.with(|c| c.set(c.get() + 1));
}


fn finish_top_level(executor: &mut crate::vm::core::executor::Executor) {
    if let Some((level, msg)) = executor.halt_state.as_ref() {
        if *level == crate::vm::opcode::chunk::HALT_LEVEL_FATAL {
            if !msg.is_empty() {
                eprintln!("XCX Fatal: {}", msg);
            }
            if request_scope_active() {
                note_request_fatal();
                executor.halt_exit_code = 1;
            } else {
                std::process::exit(executor.halt_exit_code as i32);
            }
        } else if executor.halt_pending >= 0 && !executor.halt_tallied {
            executor.vm.error_count.fetch_add(1, Ordering::SeqCst);
        }
    }
    executor.halt_state = None;
    executor.halt_pending = -1;
}


pub struct GlobalsSnapshot {
    values: Vec<Value>,
}

impl GlobalsSnapshot {
    pub fn fork(vm: &VM) -> Self {
        let g = vm.globals.read();
        let values = super::request_snapshot::clone_globals(&g);
        Self { values }
    }
}

impl Drop for GlobalsSnapshot {
    fn drop(&mut self) {
        for val in self.values.iter() {
            if val.is_ptr() { unsafe { val.dec_ref(); } }
        }
    }
}


pub struct ExecutionSession {
    vm: Arc<VM>,
    snapshot: GlobalsSnapshot,
}

pub(crate) enum ExecutionOutcome {
    Completed(Option<Value>),
    Halted,
}

impl ExecutionSession {
    pub fn fork(vm: &Arc<VM>) -> Self {
        Self { vm: vm.clone(), snapshot: GlobalsSnapshot::fork(vm) }
    }

    pub fn run(&mut self, chunk: Arc<Chunk>, ctx: SharedContext, params: &[Value]) -> Option<Value> {
        match self.run_with_outcome(chunk, ctx, params) {
            ExecutionOutcome::Completed(value) => value,
            ExecutionOutcome::Halted => None,
        }
    }

    pub(crate) fn run_with_outcome(&mut self, chunk: Arc<Chunk>, ctx: SharedContext, params: &[Value]) -> ExecutionOutcome {
        self.vm.ensure_jit_compiled(&chunk, &ctx.constants, &ctx.functions);
        let ctx = Arc::new(ctx);
        let mut executor = crate::vm::core::executor::Executor::new(self.vm.clone(), ctx);
        executor.globals_raw = self.snapshot.values.as_mut_ptr();
        let res = executor.run_frame(chunk, params, &self.vm);
        let halted = executor.halt_pending >= 0
            || executor.halt_state.as_ref().is_some_and(|(level, _)| *level == crate::vm::opcode::chunk::HALT_LEVEL_FATAL);
        finish_top_level(&mut executor);
        if halted {
            if let Some(value) = res { unsafe { value.dec_ref(); } }
            ExecutionOutcome::Halted
        } else {
            ExecutionOutcome::Completed(res)
        }
    }
}

thread_local! {
    pub static ACTIVE_VM: std::cell::Cell<*const VM> = std::cell::Cell::new(std::ptr::null());
}

pub struct ActiveVmGuard {
    old: *const VM,
}

impl ActiveVmGuard {
    pub fn new(vm: *const VM) -> Self {
        let old = ACTIVE_VM.with(|cell| {
            let old = cell.get();
            cell.set(vm);
            old
        });
        Self { old }
    }
}

impl Drop for ActiveVmGuard {
    fn drop(&mut self) {
        ACTIVE_VM.with(|cell| cell.set(self.old));
    }
}

pub fn increment_error_count() {
    ACTIVE_VM.with(|cell| {
        let ptr = cell.get();
        if !ptr.is_null() {
            unsafe {
                (*ptr).error_count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
    });
}

thread_local! {
    pub static ACTIVE_EXECUTOR: std::cell::Cell<*mut crate::vm::core::executor::Executor> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
}

pub struct ActiveExecutorGuard {
    old: *mut crate::vm::core::executor::Executor,
}

impl ActiveExecutorGuard {
    pub fn new(exec: *mut crate::vm::core::executor::Executor) -> Self {
        let old = ACTIVE_EXECUTOR.with(|cell| {
            let old = cell.get();
            cell.set(exec);
            old
        });
        Self { old }
    }
}

impl Drop for ActiveExecutorGuard {
    fn drop(&mut self) {
        ACTIVE_EXECUTOR.with(|cell| cell.set(self.old));
    }
}

pub fn active_executor() -> *mut crate::vm::core::executor::Executor {
    ACTIVE_EXECUTOR.with(|cell| cell.get())
}

