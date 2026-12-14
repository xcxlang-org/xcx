#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use cap_std::fs::Dir;
use mail_builder::MessageBuilder;
use mailparse::MailHeaderMap;
use parking_lot::RwLock;
use std::sync::Arc;
use xcx::mail::contract::{MessageFieldKind as Field, MESSAGE_FIELD_COUNT, MESSAGE_SIZE_LIMIT};
use xcx::runtime::builtin::mail::config::{MailConfig, SecurityMode};
use xcx::runtime::builtin::mail::error::PreparationError;
use xcx::runtime::builtin::mail::files::MailFiles;
use xcx::runtime::builtin::mail::message::{MessageFields, prepare};
use xcx::runtime::builtin::mail::resources::{MailResources, Usage};
use xcx::vm::object::{ArrayObj, StringObj};
use xcx::vm::value::Value;

fn text(value: &str) -> Value {
    Value::from_string(Arc::new(StringObj::new(value.as_bytes().to_vec())))
}

fn strings(value: &str) -> Value {
    Value::from_array(Arc::new(RwLock::new(ArrayObj::new(vec![text(value)]))))
}

struct MessageInput([Value; MESSAGE_FIELD_COUNT]);

impl MessageInput {
    fn new() -> Self {
        let mut values = [Value::from_bool(false); MESSAGE_FIELD_COUNT];
        values[Field::To as usize] = strings("recipient@example.com");
        values[Field::Subject as usize] = text("Review");
        values[Field::Text as usize] = text("hello");
        values[Field::Attachments as usize] = strings("large.txt");
        Self(values)
    }

    fn fields(&self) -> MessageFields<'_> {
        let mask = Field::To.mask() | Field::Subject.mask() | Field::Text.mask() | Field::Attachments.mask();
        MessageFields::new(&self.0, mask).unwrap()
    }
}

impl Drop for MessageInput {
    fn drop(&mut self) {
        for value in self.0 { unsafe { value.dec_ref(); } }
    }
}

#[test]
fn a_text_attachment_that_fits_encoded_mime_is_not_rejected_as_base64() {
    let directory = ArtifactDirectory::new("mail_m3a_review_text");
    let mut payload = vec![b'a'; 20_000_000];
    for line in payload.chunks_exact_mut(76) {
        line[74] = b'\r';
        line[75] = b'\n';
    }
    let encoded_size = {
        let reference = MessageBuilder::new().from("sender@example.com")
            .to("recipient@example.com").subject("Review").message_id("reference@example.com")
            .text_body("hello").attachment("text/plain", "large.txt", payload.as_slice())
            .write_to_vec().unwrap();
        assert!(reference.len() < MESSAGE_SIZE_LIMIT);
        let parsed = mailparse::parse_mail(&reference).unwrap();
        let attachment = parsed.subparts.iter().find(|part| {
            part.get_content_disposition().params.get("filename").is_some_and(|name| name == "large.txt")
        }).unwrap();
        assert_eq!(attachment.headers.get_first_value("Content-Transfer-Encoding").unwrap(), "7bit");
        assert_eq!(attachment.get_body_raw().unwrap(), payload);
        reference.len()
    };
    std::fs::write(directory.join("large.txt"), &payload).unwrap();
    let files = MailFiles::new(Dir::open_ambient_dir(&directory, cap_std::ambient_authority()).unwrap());
    let resources = MailResources::default();
    let input = MessageInput::new();
    let config = MailConfig {
        host: Arc::new(StringObj::new(b"smtp.unreachable.invalid".to_vec())), port: 587,
        security: SecurityMode::StartTls, user: None, pass: None,
        from: Arc::new(StringObj::new(b"sender@example.com".to_vec())),
        allow: vec!["example.com".to_owned()], rate: 100, retries: 0, dry_run: true,
    };
    let result = prepare(&config, &input.fields(), &files, &resources);
    if let Ok(prepared) = &result { assert!(prepared.bytes().len() < MESSAGE_SIZE_LIMIT); }
    let failure = result.as_ref().err().copied();
    drop(result);
    assert_eq!(resources.usage(), Usage::default());
    assert!(failure.is_none(), "encoded MIME is {encoded_size} bytes, limit is {MESSAGE_SIZE_LIMIT}; preparation returned {failure:?}");
    directory.complete();
}

#[cfg(windows)]
fn block_directory_reads(path: &std::path::Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_WRITE};
    std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path).unwrap()
}

#[cfg(windows)]
#[test]
fn an_attachment_directory_sharing_failure_is_recoverable_io() {
    let directory = ArtifactDirectory::new("mail_m3a_review_attachment_lock");
    std::fs::create_dir(directory.join("locked")).unwrap();
    std::fs::write(directory.join("locked/message.txt"), b"owned attachment").unwrap();
    let root = Dir::open_ambient_dir(&directory, cap_std::ambient_authority()).unwrap();
    let files = MailFiles::new(root.try_clone().unwrap());
    let guard = block_directory_reads(&directory.join("locked"));
    assert!(root.symlink_metadata("locked").unwrap().is_dir());
    let error = files.open_attachment("locked/message.txt").err().unwrap();
    drop(guard);
    assert_eq!(error, PreparationError::AttachmentIo);
    assert!(!error.is_fatal());
    directory.complete();
}

#[cfg(windows)]
#[test]
fn an_outbox_directory_sharing_failure_is_an_output_error() {
    let directory = ArtifactDirectory::new("mail_m3a_review_outbox_lock");
    std::fs::create_dir(directory.join("mail_outbox")).unwrap();
    let root = Dir::open_ambient_dir(&directory, cap_std::ambient_authority()).unwrap();
    let files = MailFiles::new(root.try_clone().unwrap());
    let guard = block_directory_reads(&directory.join("mail_outbox"));
    assert!(root.symlink_metadata("mail_outbox").unwrap().is_dir());
    let error = files.open_outbox().err().unwrap();
    drop(guard);
    assert_eq!(error, PreparationError::Output);
    assert!(!error.is_fatal());
    directory.complete();
}
