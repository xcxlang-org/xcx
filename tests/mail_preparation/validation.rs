use super::*;

#[test]
fn mailbox_policy_preserves_local_case_and_normalizes_only_domains() {
    for (input, expected) in [
        ("Alice <Local.Tag+filter@EXAMPLE.COM>", "Local.Tag+filter@example.com"),
        ("Åsa <user@Example.Com.>", "user@example.com"),
        ("User<user@example.com>", "user@example.com"),
        ("<user@example.com>", "user@example.com"),
    ] {
        let mailbox = Mailbox::parse(input).unwrap();
        assert_eq!(mailbox.address(), expected);
        assert_eq!(mailbox.domain(), "example.com");
        mailbox.check_allowed(&["example.com".to_owned()]).unwrap();
    }
    for input in ["a@example.com, b@example.com", "Group: a@example.com;", "bad", "a..b@example.com",
        "a@sub..example.com", "user@exämple.com", "üser@example.com", "user@[127.0.0.1]"]
    {
        assert!(matches!(Mailbox::parse(input), Err(PreparationError::Address)), "{input}");
    }
    for input in ["user@sub.example.com", "user@notexample.com", "user@example.com.invalid"] {
        assert_eq!(Mailbox::parse(input).unwrap().check_allowed(&["example.com".to_owned()]), Err(PreparationError::RecipientDomain));
    }
}

#[test]
fn recipients_are_counted_before_deduplication_across_all_fields() {
    let directory = ArtifactDirectory::new("mail_m3a_recipients");
    let files = files(&directory);
    let resources = MailResources::default();
    let mut fields = Fields::new();
    fields.set(Field::To, strings(&vec!["recipient@example.com"; 49]));
    fields.set(Field::Bcc, strings(&["recipient@example.com"]));
    let prepared = prepare(&config(), &fields.view(), &files, &resources).unwrap();
    assert_eq!(prepared.recipients().collect::<Vec<_>>(), ["recipient@example.com"]);
    drop(prepared);
    fields.set(Field::Cc, strings(&["recipient@example.com"]));
    assert!(matches!(prepare(&config(), &fields.view(), &files, &resources), Err(PreparationError::Mail(MailError::Capacity))));
    assert_eq!(resources.usage(), Usage::default());
    directory.complete();
}

#[test]
fn header_injection_and_input_budgets_are_checked_before_encoding_or_files() {
    let directory = ArtifactDirectory::new("mail_m3a_headers");
    let files = files(&directory);
    let resources = MailResources::default();
    for field in [Field::To, Field::Cc, Field::Bcc, Field::ReplyTo, Field::Subject, Field::Attachments] {
        let mut fields = Fields::new();
        let value = "PRIVATE\r\nBcc: injected@example.com";
        let value = if matches!(field, Field::To | Field::Cc | Field::Bcc | Field::Attachments) { strings(&[value]) } else { text(value) };
        fields.set(field, value);
        let error = prepare(&config(), &fields.view(), &files, &resources).err().unwrap();
        assert_eq!(error, PreparationError::Mail(MailError::HeaderInjection));
        assert!(!error.to_string().contains("PRIVATE"));
        assert_eq!(resources.usage(), Usage::default());
    }
    for size in [8193, 65537] {
        let mut fields = Fields::new();
        fields.set(Field::Subject, text(&"x".repeat(size)));
        assert!(matches!(prepare(&config(), &fields.view(), &files, &resources), Err(PreparationError::Mail(MailError::Capacity))));
    }
    let value = format!("{} <recipient@example.com>", "x".repeat(8000));
    let mut fields = Fields::new();
    fields.set(Field::To, strings(&vec![value.as_str(); 9]));
    assert!(matches!(prepare(&config(), &fields.view(), &files, &resources), Err(PreparationError::Mail(MailError::Capacity))));
    assert_eq!(resources.usage(), Usage::default());
    assert!(!directory.join("mail_outbox").exists());
    directory.complete();
}

#[test]
fn invalid_message_layout_types_utf8_and_attachment_counts_fail_without_resources() {
    let directory = ArtifactDirectory::new("mail_m3a_invalid");
    let files = files(&directory);
    let resources = MailResources::default();
    assert!(MessageFields::new(&[], 0).is_err());
    assert!(MessageFields::new(&[Value::from_bool(false); MESSAGE_FIELD_COUNT], u16::MAX).is_err());
    for (field, value) in [
        (Field::To, strings(&[])),
        (Field::Subject, Value::from_i64(7)),
        (Field::Text, Value::from_string(Arc::new(StringObj::new(vec![0xff])))),
        (Field::To, Value::from_json(Arc::new(JsonObj::new(JsonVal::from_serde(serde_json::json!([1])))))),
        (Field::Attachments, strings(&vec!["missing.bin"; 11])),
    ] {
        let mut fields = Fields::new();
        fields.set(field, value);
        assert!(prepare(&config(), &fields.view(), &files, &resources).is_err());
        assert_eq!(resources.usage(), Usage::default());
    }
    directory.complete();
}

#[test]
fn reply_to_is_validated_but_is_outside_the_recipient_allowlist() {
    let directory = ArtifactDirectory::new("mail_m3a_reply_to");
    let files = files(&directory);
    let resources = MailResources::default();
    let mut fields = Fields::new();
    fields.set(Field::ReplyTo, text("Support <support@other.example>"));
    let prepared = prepare(&config(), &fields.view(), &files, &resources).unwrap();
    let parsed = mailparse::parse_mail(prepared.bytes()).unwrap();
    assert!(parsed.headers.get_first_value("Reply-To").unwrap().contains("support@other.example"));
    assert_eq!(prepared.recipients().collect::<Vec<_>>(), ["recipient@example.com"]);
    drop(prepared);
    assert_eq!(resources.usage(), Usage::default());
    directory.complete();
}
