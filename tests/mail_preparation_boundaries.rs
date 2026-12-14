#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use cap_std::fs::Dir;
use mailparse::MailHeaderMap;
use parking_lot::RwLock;
use std::io::{self, Read};
use std::sync::Arc;
use xcx::mail::contract::{MailError, MessageFieldKind as Field, HEADER_INPUT_LIMIT,
    HEADER_VALUE_LIMIT, MESSAGE_FIELD_COUNT, MESSAGE_SIZE_LIMIT};
use xcx::runtime::builtin::mail::attachments::read_bounded;
use xcx::runtime::builtin::mail::config::{MailConfig, SecurityMode};
use xcx::runtime::builtin::mail::error::PreparationError;
use xcx::runtime::builtin::mail::files::MailFiles;
use xcx::runtime::builtin::mail::message::{MessageFields, prepare};
use xcx::runtime::builtin::mail::resources::{MailResources, Usage};
use xcx::vm::object::{ArrayObj, StringObj};
use xcx::vm::value::Value;

fn text(bytes: impl Into<Vec<u8>>) -> Value {
    Value::from_string(Arc::new(StringObj::new(bytes.into())))
}

fn strings(values: &[String]) -> Value {
    let elements = values.iter().map(|value| text(value.as_bytes())).collect();
    Value::from_array(Arc::new(RwLock::new(ArrayObj::new(elements))))
}

fn config() -> MailConfig {
    MailConfig {
        host: Arc::new(StringObj::new(b"smtp.unreachable.invalid".to_vec())), port: 587,
        security: SecurityMode::StartTls, user: None, pass: None,
        from: Arc::new(StringObj::new(b"sender@example.com".to_vec())),
        allow: vec!["example.com".to_owned()], rate: 100, retries: 0, dry_run: true,
    }
}

struct Inputs {
    values: [Value; MESSAGE_FIELD_COUNT],
    mask: u16,
}

impl Inputs {
    fn new() -> Self {
        let mut fields = Self { values: [Value::from_bool(false); MESSAGE_FIELD_COUNT], mask: 0 };
        fields.set(Field::To, strings(&["recipient@example.com".to_owned()]));
        fields.set(Field::Subject, text(b"Boundary".as_slice()));
        fields.set(Field::Text, text(b"hello".as_slice()));
        fields
    }

    fn set(&mut self, field: Field, value: Value) {
        unsafe { self.values[field as usize].dec_ref(); }
        self.values[field as usize] = value;
        self.mask |= field.mask();
    }

    fn view(&self) -> MessageFields<'_> { MessageFields::new(&self.values, self.mask).unwrap() }
}

impl Drop for Inputs {
    fn drop(&mut self) {
        for value in self.values { unsafe { value.dec_ref(); } }
    }
}

fn files(directory: &ArtifactDirectory) -> MailFiles {
    MailFiles::new(Dir::open_ambient_dir(directory, cap_std::ambient_authority()).unwrap())
}

#[test]
fn encoded_mime_accepts_exactly_twenty_five_mib_and_rejects_one_more_byte() {
    let directory = ArtifactDirectory::new("mail_m3a_exact_mime");
    let files = files(&directory);
    let resources = MailResources::default();
    let config = config();
    let mut fields = Inputs::new();
    fields.set(Field::Text, text(b"x\r\n".as_slice()));
    let sample = prepare(&config, &fields.view(), &files, &resources).unwrap();
    let parsed = mailparse::parse_mail(sample.bytes()).unwrap();
    assert_eq!(parsed.headers.get_first_value("Content-Transfer-Encoding").unwrap(), "7bit");
    let overhead = sample.bytes().len() - 3;
    drop(sample);
    assert_eq!(resources.usage(), Usage::default());
    let mut body = vec![b'a'; MESSAGE_SIZE_LIMIT - overhead];
    for line in body.chunks_exact_mut(76) {
        line[74] = b'\r';
        line[75] = b'\n';
    }
    fields.set(Field::Text, text(body.as_slice()));
    let exact = prepare(&config, &fields.view(), &files, &resources).unwrap();
    assert_eq!(exact.bytes().len(), MESSAGE_SIZE_LIMIT);
    assert_eq!(mailparse::parse_mail(exact.bytes()).unwrap().get_body_raw().unwrap(), body);
    drop(exact);
    assert_eq!(resources.usage(), Usage::default());
    body.push(b'a');
    fields.set(Field::Text, text(body));
    assert!(matches!(prepare(&config, &fields.view(), &files, &resources),
        Err(PreparationError::Mail(MailError::Capacity))));
    assert_eq!(resources.usage(), Usage::default());
    assert!(!directory.join("mail_outbox").exists());
    directory.complete();
}

#[test]
fn header_input_accepts_exact_per_value_and_aggregate_limits() {
    let directory = ArtifactDirectory::new("mail_m3a_exact_headers");
    let files = files(&directory);
    let resources = MailResources::default();
    let config = config();
    let mut fields = Inputs::new();
    let subject = vec![b's'; HEADER_VALUE_LIMIT];
    fields.set(Field::Subject, text(subject.as_slice()));
    let exact = prepare(&config, &fields.view(), &files, &resources).unwrap();
    let parsed = mailparse::parse_mail(exact.bytes()).unwrap();
    assert_eq!(parsed.headers.get_first_value("Subject").unwrap().as_bytes(), subject);
    drop(exact);
    fields.set(Field::Subject, text(vec![b's'; HEADER_VALUE_LIMIT + 1]));
    assert!(matches!(prepare(&config, &fields.view(), &files, &resources),
        Err(PreparationError::Mail(MailError::Capacity))));
    fields.set(Field::Subject, text(subject));
    let mut remaining = HEADER_INPUT_LIMIT - config.from.data.len() - HEADER_VALUE_LIMIT;
    let mut recipients = Vec::new();
    let suffix = " <recipient@example.com>";
    while remaining != 0 {
        let size = remaining.min(HEADER_VALUE_LIMIT);
        assert!(size >= suffix.len());
        recipients.push(format!("{}{suffix}", "n".repeat(size - suffix.len())));
        remaining -= size;
    }
    assert!(recipients.last().unwrap().len() < HEADER_VALUE_LIMIT);
    fields.set(Field::To, strings(&recipients));
    let exact = prepare(&config, &fields.view(), &files, &resources).unwrap();
    assert_eq!(exact.recipients().collect::<Vec<_>>(), ["recipient@example.com"]);
    drop(exact);
    recipients.last_mut().unwrap().insert(0, 'n');
    fields.set(Field::To, strings(&recipients));
    assert!(matches!(prepare(&config, &fields.view(), &files, &resources),
        Err(PreparationError::Mail(MailError::Capacity))));
    assert_eq!(resources.usage(), Usage::default());
    directory.complete();
}

#[test]
fn ten_binary_attachments_preserve_utf8_filenames_and_bytes() {
    let directory = ArtifactDirectory::new("mail_m3a_ten_attachments");
    let filename = "zażółć.bin";
    let payload = [0x89, 0, 0xff, b'P', b'N', b'G'];
    std::fs::write(directory.join(filename), payload).unwrap();
    let files = files(&directory);
    let resources = MailResources::default();
    let mut fields = Inputs::new();
    fields.set(Field::Attachments, strings(&vec![filename.to_owned(); 10]));
    let prepared = prepare(&config(), &fields.view(), &files, &resources).unwrap();
    let parsed = mailparse::parse_mail(prepared.bytes()).unwrap();
    let attachments: Vec<_> = parsed.subparts.iter()
        .filter(|part| part.ctype.mimetype == "application/octet-stream").collect();
    assert_eq!(attachments.len(), 10);
    for attachment in attachments {
        assert_eq!(attachment.get_body_raw().unwrap(), payload);
        assert_eq!(attachment.get_content_disposition().params["filename"], filename);
    }
    drop(prepared);
    assert_eq!(resources.usage(), Usage::default());
    directory.complete();
}

struct ReadFailure;

impl Read for ReadFailure {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("PRIVATE attachment read failure"))
    }
}

#[test]
fn a_partial_attachment_read_failure_releases_the_admitted_workspace() {
    let resources = MailResources::default();
    {
        let mut workspace = resources.admit_send().unwrap();
        let input = io::Cursor::new(vec![0x89; 64 * 1024]).chain(ReadFailure);
        let error = read_bounded(input, 1024 * 1024, &mut workspace).unwrap_err();
        assert_eq!(error, PreparationError::AttachmentIo);
        assert!(!error.to_string().contains("PRIVATE"));
        assert!(workspace.bytes() >= 64 * 1024);
        assert_eq!(resources.usage().active_sends, 1);
    }
    assert_eq!(resources.usage(), Usage::default());
}
