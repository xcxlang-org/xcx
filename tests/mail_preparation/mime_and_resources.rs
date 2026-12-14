use super::*;

#[test]
fn mime_roundtrips_every_binary_byte_and_keeps_bcc_out_of_headers() {
    let directory = ArtifactDirectory::new("mail_m3a_binary");
    let payload: Vec<u8> = (0..4096).map(|index| index as u8).collect();
    std::fs::write(directory.join("bytes.bin"), &payload).unwrap();
    let files = files(&directory);
    let resources = MailResources::default();
    let mut fields = Fields::new();
    fields.set(Field::Cc, strings(&["Copy <copy@example.com>"]));
    fields.set(Field::Bcc, strings(&["Hidden <hidden@example.com>"]));
    fields.set(Field::Subject, text("Zażółć & welcome"));
    fields.set(Field::Html, text("<p>Zażółć &amp; welcome</p>"));
    fields.set(Field::Attachments, strings(&["bytes.bin"]));
    let prepared = prepare(&config(), &fields.view(), &files, &resources).unwrap();
    let parsed = mailparse::parse_mail(prepared.bytes()).unwrap();
    assert_eq!(parsed.ctype.mimetype, "multipart/mixed");
    assert!(part(&parsed, "multipart/alternative").is_some());
    assert_eq!(part(&parsed, "application/octet-stream").unwrap().get_body_raw().unwrap(), payload);
    assert!(part(&parsed, "text/plain").unwrap().get_body().unwrap().contains("hello"));
    assert!(part(&parsed, "text/html").unwrap().get_body().unwrap().contains("Zażółć"));
    assert_eq!(parsed.headers.get_first_value("Subject").unwrap(), "Zażółć & welcome");
    assert!(parsed.headers.get_first_value("Bcc").is_none());
    assert!(!String::from_utf8_lossy(prepared.bytes()).contains("hidden@example.com"));
    assert_eq!(prepared.recipients().collect::<Vec<_>>(), ["recipient@example.com", "copy@example.com", "hidden@example.com"]);
    assert_eq!(prepared.sender(), "Sender@example.com");
    assert_eq!(parsed.headers.get_first_value("Message-ID").unwrap(), format!("<{}>", prepared.message_id()));
    assert!(prepared.bytes().len() <= MESSAGE_SIZE_LIMIT);
    drop(prepared);
    assert_eq!(resources.usage(), Usage::default());
    directory.complete();
}

#[test]
fn prepared_bytes_and_envelope_are_independent_of_later_input_mutation() {
    let directory = ArtifactDirectory::new("mail_m3a_snapshot");
    std::fs::write(directory.join("data.png"), [0x89, 0, 0xff, 0x50]).unwrap();
    let files = files(&directory);
    let resources = MailResources::default();
    let mut fields = Fields::new();
    fields.set(Field::Attachments, strings(&["data.png"]));
    let prepared = prepare(&config(), &fields.view(), &files, &resources).unwrap();
    let expected = prepared.bytes().to_vec();
    let identity = prepared.message_id().to_owned();
    {
        let recipients = fields.values[Field::To as usize].as_array();
        let old = std::mem::replace(&mut recipients.write().elements[0], text("changed@blocked.example"));
        unsafe { old.dec_ref(); }
    }
    fields.set(Field::Subject, text("changed subject"));
    fields.set(Field::Text, text("changed body"));
    std::fs::write(directory.join("data.png"), [1, 2, 3]).unwrap();
    assert_eq!(prepared.bytes(), expected);
    assert_eq!(prepared.message_id(), identity);
    assert_eq!(prepared.recipients().collect::<Vec<_>>(), ["recipient@example.com"]);
    let parsed = mailparse::parse_mail(prepared.bytes()).unwrap();
    assert_eq!(part(&parsed, "image/png").unwrap().get_body_raw().unwrap(), [0x89, 0, 0xff, 0x50]);
    drop(prepared);
    assert_eq!(resources.usage(), Usage::default());
    directory.complete();
}

#[test]
fn large_binary_messages_fit_the_budget_and_oversized_encoding_is_rejected() {
    let directory = ArtifactDirectory::new("mail_m3a_sizes");
    let files = files(&directory);
    let resources = MailResources::default();
    let mut fields = Fields::new();
    let payload = vec![0x89; 17 * 1024 * 1024];
    std::fs::write(directory.join("large.bin"), &payload).unwrap();
    fields.set(Field::Attachments, strings(&["large.bin"]));
    let prepared = prepare(&config(), &fields.view(), &files, &resources).unwrap();
    assert!(prepared.bytes().len() < MESSAGE_SIZE_LIMIT);
    assert!(prepared.workspace_bytes() <= xcx::mail::contract::SEND_WORKSPACE_LIMIT);
    let parsed = mailparse::parse_mail(prepared.bytes()).unwrap();
    assert_eq!(part(&parsed, "application/octet-stream").unwrap().get_body_raw().unwrap(), payload);
    drop(prepared);
    std::fs::write(directory.join("large.bin"), vec![0x89; 20_000_000]).unwrap();
    assert!(matches!(prepare(&config(), &fields.view(), &files, &resources), Err(PreparationError::Mail(MailError::Capacity))));
    assert_eq!(resources.usage(), Usage::default());
    fields.set(Field::Attachments, strings(&[]));
    fields.set(Field::Text, text(&"é".repeat(10_000_000)));
    assert!(matches!(prepare(&config(), &fields.view(), &files, &resources), Err(PreparationError::Mail(MailError::Capacity))));
    assert_eq!(resources.usage(), Usage::default());
    directory.complete();
}

#[test]
fn shared_admission_and_workspace_are_released_on_success_and_failure() {
    let directory = ArtifactDirectory::new("mail_m3a_admission");
    let files = files(&directory);
    let resources = MailResources::default();
    let fields = Fields::new();
    let first = prepare(&config(), &fields.view(), &files, &resources).unwrap();
    let second = prepare(&config(), &fields.view(), &files, &resources).unwrap();
    assert_eq!(resources.usage().active_sends, 2);
    assert!(matches!(prepare(&config(), &fields.view(), &files, &resources), Err(PreparationError::Mail(MailError::Capacity))));
    drop(first);
    let replacement = prepare(&config(), &fields.view(), &files, &resources).unwrap();
    drop(second);
    drop(replacement);
    assert_eq!(resources.usage(), Usage::default());
    let mut occupied = resources.workspace();
    occupied.reserve(xcx::mail::contract::WORKSPACE_LIMIT).unwrap();
    assert!(matches!(prepare(&config(), &fields.view(), &files, &resources), Err(PreparationError::Mail(MailError::Capacity))));
    assert_eq!(resources.usage().active_sends, 0);
    drop(occupied);
    assert_eq!(resources.usage(), Usage::default());
    directory.complete();
}

#[test]
fn attachment_reads_enforce_the_limit_during_streaming_without_metadata() {
    use std::io::Read;
    use xcx::runtime::builtin::mail::attachments::read_bounded;
    let resources = MailResources::default();
    {
        let mut workspace = resources.admit_send().unwrap();
        let exact = read_bounded(std::io::repeat(0x89).take(4096), 4096, &mut workspace).unwrap();
        assert_eq!(exact, vec![0x89; 4096]);
    }
    assert_eq!(resources.usage(), Usage::default());
    {
        let mut workspace = resources.admit_send().unwrap();
        assert_eq!(read_bounded(std::io::repeat(0x89).take(4097), 4096, &mut workspace), Err(PreparationError::Mail(MailError::Capacity)));
    }
    assert_eq!(resources.usage(), Usage::default());
}
