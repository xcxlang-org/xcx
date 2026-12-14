use std::sync::Arc;
use parking_lot::RwLock;
use xcx::mail::contract::{MailError, MailFieldKind as Field, MAIL_FIELD_COUNT, WORKSPACE_LIMIT};
use xcx::runtime::builtin::mail::config::{create, SecurityMode};
use xcx::runtime::builtin::mail::resources::{MailResources, Usage};
use xcx::runtime::ffi_helpers::mail_ffi::xcx_jit_mail_init;
use xcx::vm::core::executor::Executor;
use xcx::vm::core::vm::{ExecutionSession, SharedContext, VM};
use xcx::vm::object::{ArrayObj, JsonObj, JsonVal, StringObj};
use xcx::vm::opcode::{Chunk, OpCode};
use xcx::vm::value::Value;

struct Fields {
    values: [Value; MAIL_FIELD_COUNT],
    mask: u16,
}

impl Fields {
    fn new() -> Self {
        let mut fields = Self { values: [Value::from_bool(false); MAIL_FIELD_COUNT], mask: 0 };
        fields.set(Field::Host, text("smtp.unreachable.invalid"));
        fields.set(Field::Port, Value::from_i64(587));
        fields.set(Field::From, text("Example <sender@example.com>"));
        fields.set(Field::Allow, array(&["EXAMPLE.COM.", "example.com"]));
        fields.set(Field::DryRun, Value::from_bool(true));
        fields
    }

    fn set(&mut self, field: Field, value: Value) {
        unsafe { self.values[field as usize].dec_ref(); }
        self.values[field as usize] = value;
        self.mask |= field.mask();
    }

    fn create(&self, resources: &MailResources) -> Result<Value, MailError> {
        create(17, self.mask, &self.values, resources)
    }
}

impl Drop for Fields {
    fn drop(&mut self) {
        for value in self.values { unsafe { value.dec_ref(); } }
    }
}

fn text(value: &str) -> Value { Value::from_string(Arc::new(StringObj::new(value.as_bytes().to_vec()))) }

fn array(domains: &[&str]) -> Value {
    Value::from_array(Arc::new(RwLock::new(ArrayObj::new(domains.iter().map(|domain| text(domain)).collect()))))
}

fn executor(vm: &Arc<VM>) -> Executor {
    Executor::new(vm.clone(), Arc::new(SharedContext { constants: Arc::new(Vec::new()), functions: Arc::new(Vec::new()), http_req: None }))
}

#[test]
fn defaults_domains_and_environment_names_are_owned_without_resolving_values() {
    let resources = MailResources::default();
    let mut fields = Fields::new();
    fields.set(Field::User, text("XCX_MAIL_ABSENT_USER"));
    fields.set(Field::Pass, text("XCX_MAIL_ABSENT_PASS"));
    let value = fields.create(&resources).unwrap();
    let owned = value.as_mail();
    assert_eq!(owned.declaration, 17);
    assert_eq!(owned.config.port, 587);
    assert_eq!(owned.config.security, SecurityMode::StartTls);
    assert_eq!(owned.config.rate, 100);
    assert_eq!(owned.config.retries, 0);
    assert!(owned.config.dry_run);
    assert_eq!(owned.config.allow, ["example.com"]);
    assert_eq!(owned.config.user.as_ref().unwrap().name(), "XCX_MAIL_ABSENT_USER");
    assert_eq!(owned.config.pass.as_ref().unwrap().name(), "XCX_MAIL_ABSENT_PASS");
    assert_eq!(format!("{owned:?}"), "MailObj");
    drop(fields);
    assert_eq!(owned.config.host.data, b"smtp.unreachable.invalid");
    assert_eq!(resources.usage(), Usage::default());
    unsafe { value.dec_ref(); }
    assert_eq!(Arc::strong_count(&owned), 1);
}

#[test]
fn native_and_json_allowlists_are_immutable_snapshots() {
    let resources = MailResources::default();
    for json in [false, true] {
        let mut fields = Fields::new();
        if json { fields.set(Field::Allow, Value::from_json(Arc::new(JsonObj::new(JsonVal::from_serde(serde_json::json!(["EXAMPLE.COM."])))))); }
        let value = fields.create(&resources).unwrap();
        if json {
            let source = fields.values[Field::Allow as usize].as_json();
            let JsonVal::Array(items) = &source.root else { panic!("expected array"); };
            items.write().clear();
        } else {
            let source = fields.values[Field::Allow as usize].as_array();
            for removed in source.write().elements.drain(..) { unsafe { removed.dec_ref(); } }
        }
        assert_eq!(value.as_mail().config.allow, ["example.com"]);
        unsafe { value.dec_ref(); }
        assert_eq!(resources.usage(), Usage::default());
    }
}

#[test]
fn ports_modes_rates_and_retries_validate_evaluated_values() {
    let resources = MailResources::default();
    for (port, mode) in [(1, SecurityMode::StartTls), (465, SecurityMode::Implicit), (2465, SecurityMode::Implicit), (65535, SecurityMode::StartTls)] {
        let mut fields = Fields::new();
        fields.set(Field::Port, Value::from_i64(port));
        fields.set(Field::Rate, Value::from_i64(i64::MAX));
        fields.set(Field::Retries, Value::from_i64(3));
        let value = fields.create(&resources).unwrap();
        assert_eq!(value.as_mail().config.security, mode);
        assert_eq!(value.as_mail().config.rate, i64::MAX as u64);
        assert_eq!(value.as_mail().config.retries, 3);
        unsafe { value.dec_ref(); }
    }
    for (field, invalid) in [(Field::Port, 0), (Field::Port, 65536), (Field::Rate, 0), (Field::Retries, -1), (Field::Retries, 4)] {
        let mut fields = Fields::new();
        fields.set(field, Value::from_i64(invalid));
        assert!(matches!(fields.create(&resources), Err(MailError::Configuration(_))));
        assert_eq!(resources.usage(), Usage::default());
    }
    for (field, value) in [(Field::Tls, text("none")), (Field::User, text("ONLY_USER")), (Field::DryRun, Value::from_bool(false)), (Field::Port, text("587"))] {
        let mut fields = Fields::new();
        fields.set(field, value);
        assert!(matches!(fields.create(&resources), Err(MailError::Configuration(_))));
        assert_eq!(resources.usage(), Usage::default());
    }
}

#[test]
fn all_allowlist_boundaries_and_failure_paths_release_workspace() {
    let resources = MailResources::default();
    let mut fields = Fields::new();
    let longest = format!("{}.{}.{}.{}", "a".repeat(63), "b".repeat(63), "c".repeat(63), "d".repeat(61));
    fields.set(Field::Allow, array(&vec![longest.as_str(); 256]));
    let value = fields.create(&resources).unwrap();
    assert_eq!(value.as_mail().config.allow, [longest]);
    unsafe { value.dec_ref(); }
    fields.set(Field::Allow, array(&vec!["example.com"; 257]));
    assert!(matches!(fields.create(&resources), Err(MailError::Capacity)));
    for invalid in ["", "*.example.com", "a..com", "-a.com", "a-.com", "exämple.com", "example.com\r\nX: injected"] {
        fields.set(Field::Allow, array(&[invalid]));
        assert!(matches!(fields.create(&resources), Err(MailError::Configuration(_))));
        assert_eq!(resources.usage(), Usage::default());
    }
    fields.set(Field::Allow, array(&[]));
    assert!(matches!(fields.create(&resources), Err(MailError::Configuration(_))));
    fields.set(Field::Allow, array(&["example.com"]));
    fields.set(Field::From, text("sender@example.com\r\nBcc: injected@example.com"));
    assert!(matches!(fields.create(&resources), Err(MailError::HeaderInjection)));
    assert_eq!(resources.usage(), Usage::default());
}

#[test]
fn repeated_ffi_construction_releases_handles_and_input_references() {
    let vm = Arc::new(VM::new());
    let mut exec = executor(&vm);
    let fields = Fields::new();
    let host = fields.values[Field::Host as usize].as_string();
    for _ in 0..2000 {
        let mut result = Value::from_bool(false);
        unsafe { xcx_jit_mail_init(&mut result, fields.values.as_ptr(), fields.mask.into(), 17, &mut exec); }
        assert!(result.is_mail());
        let owned = result.as_mail();
        assert_eq!(owned.declaration, 17);
        assert_eq!(Arc::strong_count(&owned), 2);
        unsafe { result.dec_ref(); }
        assert_eq!(Arc::strong_count(&owned), 1);
        drop(owned);
        assert_eq!(Arc::strong_count(&host), 2);
        assert_eq!(vm.mail_resources().usage(), Usage::default());
    }
    assert!(exec.halt_state.is_none());
}

#[test]
fn resource_failure_is_recoverable_and_does_not_create_a_handle() {
    let vm = Arc::new(VM::new());
    let mut exec = executor(&vm);
    let fields = Fields::new();
    let mut occupied = vm.mail_resources().workspace();
    occupied.reserve(WORKSPACE_LIMIT).unwrap();
    let mut result = Value::from_bool(false);
    unsafe { xcx_jit_mail_init(&mut result, fields.values.as_ptr(), fields.mask.into(), 17, &mut exec); }
    assert!(result.is_bool_false());
    assert_eq!(exec.halt_pending, xcx::vm::opcode::HALT_LEVEL_ERROR as i64);
    assert!(exec.halt_state.as_ref().unwrap().1.starts_with("R603:"));
    assert!(!exec.halt_state.as_ref().unwrap().1.contains("sender@example.com"));
    assert_eq!(vm.mail_resources().usage().workspace_bytes, WORKSPACE_LIMIT);
    drop(occupied);
    assert_eq!(vm.mail_resources().usage(), Usage::default());
}

#[test]
fn session_snapshots_share_identity_and_release_their_owned_reference() {
    let vm = Arc::new(VM::new());
    let fields = Fields::new();
    let value = fields.create(vm.mail_resources()).unwrap();
    let owned = value.as_mail();
    vm.set_global(23, value);
    let context = SharedContext { constants: Arc::new(Vec::new()), functions: Arc::new(Vec::new()), http_req: None };
    let chunk = Arc::new(Chunk::new(vec![OpCode::GetVar { dst: 0, idx: 23 }, OpCode::Return { src: 0 }], vec![Default::default(); 2], false, 1, "snapshot".into(), 0));
    for _ in 0..100 {
        let mut session = ExecutionSession::fork(&vm);
        let returned = session.run(chunk.clone(), context.clone(), &[]).unwrap();
        assert!(Arc::ptr_eq(&owned, &returned.as_mail()));
        assert_eq!(returned.as_mail().declaration, 17);
        unsafe { returned.dec_ref(); }
        drop(session);
        assert_eq!(Arc::strong_count(&owned), 3);
    }
    vm.set_global(23, Value::from_bool(false));
    unsafe { value.dec_ref(); }
    assert_eq!(Arc::strong_count(&owned), 1);
}
