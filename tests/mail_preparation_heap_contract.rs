#[path = "common/artifacts.rs"]
mod artifacts;
#[path = "mail_preparation/heap_measurement.rs"]
mod heap_measurement;

#[global_allocator]
static ALLOCATOR: heap_measurement::MeasuringAllocator = heap_measurement::MeasuringAllocator;

use artifacts::ArtifactDirectory;
use cap_std::fs::Dir;
use heap_measurement::measure;
use parking_lot::RwLock;
use std::sync::Arc;
use xcx::mail::contract::{MailError, MessageFieldKind as Field, HEADER_INPUT_LIMIT,
    HEADER_VALUE_LIMIT, MESSAGE_FIELD_COUNT, SEND_WORKSPACE_LIMIT, WORKSPACE_LIMIT};
use xcx::runtime::builtin::mail::config::{MailConfig, SecurityMode};
use xcx::runtime::builtin::mail::dry_run;
use xcx::runtime::builtin::mail::error::PreparationError;
use xcx::runtime::builtin::mail::files::MailFiles;
use xcx::runtime::builtin::mail::message::{MessageFields, prepare};
use xcx::runtime::builtin::mail::resources::{MailResources, Usage};
use xcx::vm::object::{ArrayObj, JsonObj, JsonVal, StringObj};
use xcx::vm::value::Value;

fn text(value: &str) -> Value {
    Value::from_string(Arc::new(StringObj::new(value.as_bytes().to_vec())))
}

fn strings(values: &[String], json: bool) -> Value {
    if json {
        Value::from_json(Arc::new(JsonObj::new(JsonVal::from_serde(serde_json::json!(values)))))
    } else {
        let elements = values.iter().map(|value| text(value)).collect();
        Value::from_array(Arc::new(RwLock::new(ArrayObj::new(elements))))
    }
}

struct Inputs {
    values: [Value; MESSAGE_FIELD_COUNT],
    mask: u16,
}

impl Inputs {
    fn new() -> Self {
        let mut fields = Self { values: [Value::from_bool(false); MESSAGE_FIELD_COUNT], mask: 0 };
        fields.set(Field::To, strings(&["recipient@example.com".to_owned()], false));
        fields.set(Field::Subject, text("Heap"));
        fields.set(Field::Text, text("hello"));
        fields
    }

    fn set(&mut self, field: Field, value: Value) {
        unsafe { self.values[field as usize].dec_ref(); }
        self.values[field as usize] = value;
        self.mask |= field.mask();
    }

    fn fields(&self) -> MessageFields<'_> { MessageFields::new(&self.values, self.mask).unwrap() }
}

impl Drop for Inputs {
    fn drop(&mut self) {
        for value in self.values { unsafe { value.dec_ref(); } }
    }
}

#[test]
fn integrated_preparation_heap_fits_control_and_payload_budgets_and_releases_allocations() {
    let directory = ArtifactDirectory::new("mail_m3a_heap");
    let files = MailFiles::new(Dir::open_ambient_dir(&directory, cap_std::ambient_authority()).unwrap());
    let config = MailConfig {
        host: Arc::new(StringObj::new(b"smtp.unreachable.invalid".to_vec())), port: 587,
        security: SecurityMode::StartTls, user: None, pass: None,
        from: Arc::new(StringObj::new("Équipe <sender@example.com>".as_bytes().to_vec())),
        allow: vec!["example.com".to_owned()], rate: 100, retries: 0, dry_run: true,
    };
    let resources = MailResources::default();
    let plain = Inputs::new();
    drop(prepare(&config, &plain.fields(), &files, &resources).unwrap());
    dry_run::run(&config, &plain.fields(), &files, &resources).unwrap();

    for json in [false, true] {
        let mut input = Inputs::new();
        input.set(Field::Subject, text(&"s".repeat(HEADER_VALUE_LIMIT)));
        let mut remaining = HEADER_INPUT_LIMIT - config.from.data.len() - HEADER_VALUE_LIMIT;
        let mut recipients = Vec::new();
        for index in 0..50 {
            let length = remaining / (50 - index);
            let suffix = format!(" <user{index}@example.com>");
            let name_bytes = length - suffix.len();
            let name = format!("{}{}", "é".repeat(name_bytes / 2), if name_bytes % 2 == 0 { "" } else { "x" });
            recipients.push(format!("{name}{suffix}"));
            remaining -= length;
        }
        assert_eq!(remaining, 0);
        input.set(Field::To, strings(&recipients[..20], json));
        input.set(Field::Cc, strings(&recipients[20..40], json));
        input.set(Field::Bcc, strings(&recipients[40..], json));
        for _ in 0..16 {
            let heap = measure(|| {
                let prepared = prepare(&config, &input.fields(), &files, &resources).unwrap();
                assert_eq!(prepared.recipients().len(), 50);
                drop(prepared);
            });
            assert!(heap.peak_bytes <= 2 * 1024 * 1024, "json={json} {heap:?}");
            assert_eq!(heap.retained_bytes, 0, "json={json} {heap:?}");
            assert_eq!(resources.usage(), Usage::default());
            println!("metadata json={json} {heap:?}");
        }
    }

    let mut invalid = Inputs::new();
    invalid.set(Field::To, strings(&["a@b,".repeat(2048)], false));
    let heap = measure(|| {
        assert!(matches!(prepare(&config, &invalid.fields(), &files, &resources), Err(PreparationError::Address)));
    });
    assert!(heap.peak_bytes <= 2 * 1024 * 1024, "{heap:?}");
    assert_eq!(heap.retained_bytes, 0, "{heap:?}");
    assert_eq!(resources.usage(), Usage::default());
    println!("invalid address {heap:?}");

    let filename = format!("{}.bin", "é".repeat(96));
    std::fs::write(directory.join(&filename), []).unwrap();
    let mut attachments = Inputs::new();
    attachments.set(Field::Attachments, strings(&vec![filename; 10], false));
    let heap = measure(|| { dry_run::run(&config, &attachments.fields(), &files, &resources).unwrap(); });
    assert!(heap.peak_bytes <= 2 * 1024 * 1024, "{heap:?}");
    assert_eq!(heap.retained_bytes, 0, "{heap:?}");
    assert_eq!(resources.usage(), Usage::default());
    println!("attachment metadata and publication {heap:?}");

    for (name, length, byte, accepted) in [
        ("large.bin", 17 * 1024 * 1024, 0x89, true),
        ("large.txt", 20_000_000, b'a', true),
        ("oversized.bin", 20_000_000, 0x89, false),
    ] {
        let mut payload = vec![byte; length];
        if name.ends_with(".txt") {
            for line in payload.chunks_exact_mut(76) { line[74] = b'\r'; line[75] = b'\n'; }
        }
        std::fs::write(directory.join(name), &payload).unwrap();
        let mut input = Inputs::new();
        input.set(Field::Attachments, strings(&[name.to_owned()], false));
        for _ in 0..3 {
            let heap = measure(|| {
                let result = prepare(&config, &input.fields(), &files, &resources);
                assert_eq!(result.is_ok(), accepted, "{name}");
                if !accepted { assert!(matches!(result, Err(PreparationError::Mail(MailError::Capacity)))); }
            });
            assert!(heap.peak_bytes <= SEND_WORKSPACE_LIMIT, "{name} {heap:?}");
            assert_eq!(heap.retained_bytes, 0, "{name} {heap:?}");
            assert_eq!(resources.usage(), Usage::default());
            println!("payload {name} {heap:?}");
        }
    }

    let mut shared = Inputs::new();
    shared.set(Field::Attachments, strings(&["large.bin".to_owned()], false));
    let heap = measure(|| {
        let first = prepare(&config, &shared.fields(), &files, &resources).unwrap();
        let second = prepare(&config, &shared.fields(), &files, &resources).unwrap();
        assert_eq!(resources.usage().active_sends, 2);
        drop(first);
        drop(second);
    });
    assert!(heap.peak_bytes <= WORKSPACE_LIMIT, "{heap:?}");
    assert_eq!(heap.retained_bytes, 0, "{heap:?}");
    assert_eq!(resources.usage(), Usage::default());
    println!("two admitted jobs {heap:?}");
    directory.complete();
}
