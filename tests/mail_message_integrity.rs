#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use cap_std::fs::Dir;
use mailparse::{MailHeaderMap, ParsedMail};
use parking_lot::RwLock;
use std::sync::Arc;
use xcx::mail::contract::{MailError, MessageFieldKind as Field, MESSAGE_FIELD_COUNT, MESSAGE_SIZE_LIMIT};
use xcx::runtime::builtin::mail::address::Mailbox;
use xcx::runtime::builtin::mail::config::{MailConfig, SecurityMode};
use xcx::runtime::builtin::mail::dry_run::{self, StagedOutput};
use xcx::runtime::builtin::mail::error::PreparationError;
use xcx::runtime::builtin::mail::files::MailFiles;
use xcx::runtime::builtin::mail::message::{MessageFields, prepare};
use xcx::runtime::builtin::mail::resources::{MailResources, Usage};
use xcx::vm::object::{ArrayObj, JsonObj, JsonVal, StringObj};
use xcx::vm::value::Value;

#[path = "mail_preparation/validation.rs"]
mod validation;
#[path = "mail_preparation/mime_and_resources.rs"]
mod mime_and_resources;
#[path = "mail_preparation/output_and_paths.rs"]
mod output_and_paths;
#[path = "mail_preparation/language_inputs.rs"]
mod language_inputs;

fn text(value: &str) -> Value {
    Value::from_string(Arc::new(StringObj::new(value.as_bytes().to_vec())))
}

fn strings(values: &[&str]) -> Value {
    Value::from_array(Arc::new(RwLock::new(ArrayObj::new(values.iter().map(|value| text(value)).collect()))))
}

fn config() -> MailConfig {
    MailConfig {
        host: Arc::new(StringObj::new(b"smtp.unreachable.invalid".to_vec())), port: 587,
        security: SecurityMode::StartTls, user: None, pass: None,
        from: Arc::new(StringObj::new("Équipe <Sender@EXAMPLE.COM>".as_bytes().to_vec())),
        allow: vec!["example.com".to_owned()], rate: 100, retries: 0, dry_run: true,
    }
}

struct Fields {
    values: [Value; MESSAGE_FIELD_COUNT],
    mask: u16,
}

impl Fields {
    fn new() -> Self {
        let mut fields = Self { values: [Value::from_bool(false); MESSAGE_FIELD_COUNT], mask: 0 };
        fields.set(Field::To, strings(&["Recipient <recipient@example.com>"]));
        fields.set(Field::Subject, text("Welcome"));
        fields.set(Field::Text, text("hello"));
        fields
    }

    fn set(&mut self, field: Field, value: Value) {
        unsafe { self.values[field as usize].dec_ref(); }
        self.values[field as usize] = value;
        self.mask |= field.mask();
    }

    fn view(&self) -> MessageFields<'_> { MessageFields::new(&self.values, self.mask).unwrap() }
}

impl Drop for Fields {
    fn drop(&mut self) {
        for value in self.values { unsafe { value.dec_ref(); } }
    }
}

fn files(directory: &ArtifactDirectory) -> MailFiles {
    MailFiles::new(Dir::open_ambient_dir(directory, cap_std::ambient_authority()).unwrap())
}

fn part<'a, 'b>(message: &'a ParsedMail<'b>, kind: &str) -> Option<&'a ParsedMail<'b>> {
    if message.ctype.mimetype == kind { return Some(message); }
    message.subparts.iter().find_map(|child| part(child, kind))
}
