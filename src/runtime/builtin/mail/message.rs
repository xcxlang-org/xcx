use std::sync::Arc;
use rand::TryRngCore;
use crate::mail::contract::{MailError, MessageFieldKind as Field, ATTACHMENT_LIMIT,
    HEADER_INPUT_LIMIT, HEADER_VALUE_LIMIT, MESSAGE_FIELD_COUNT, MESSAGE_SIZE_LIMIT, RECIPIENT_LIMIT};
use crate::vm::object::{JsonVal, StringObj};
use crate::vm::value::Value;
use super::address::Mailbox;
use super::attachments;
use super::config::MailConfig;
use super::error::PreparationResult;
use super::files::MailFiles;
use super::resources::{MailResources, Workspace};

const CONTROL_BUDGET: usize = 2 * 1024 * 1024;

pub struct MessageFields<'a> {
    values: &'a [Value],
    mask: u16,
}

impl<'a> MessageFields<'a> {
    pub fn new(values: &'a [Value], mask: u16) -> PreparationResult<Self> {
        let required = Field::To.mask() | Field::Subject.mask();
        if values.len() < MESSAGE_FIELD_COUNT || mask >> MESSAGE_FIELD_COUNT != 0
            || mask & required != required || mask & (Field::Text.mask() | Field::Html.mask()) == 0
        { return Err(MailError::Configuration("requires recipients, subject and a body").into()); }
        Ok(Self { values, mask })
    }

    fn get(&self, field: Field) -> Option<Value> {
        (self.mask & field.mask() != 0).then(|| self.values[field as usize])
    }
}

pub(super) struct Snapshot {
    pub to: Vec<Arc<StringObj>>,
    pub cc: Vec<Arc<StringObj>>,
    pub bcc: Vec<Arc<StringObj>>,
    pub reply_to: Option<Arc<StringObj>>,
    pub subject: Arc<StringObj>,
    pub text: Option<Arc<StringObj>>,
    pub html: Option<Arc<StringObj>>,
    pub attachments: Vec<Arc<StringObj>>,
}

fn string_field(value: Value) -> PreparationResult<Arc<StringObj>> {
    if !value.is_string() { return Err(MailError::Configuration("message fields require strings").into()); }
    let string = value.as_string();
    utf8(&string)?;
    Ok(string)
}

pub(super) fn utf8(value: &StringObj) -> PreparationResult<&str> {
    std::str::from_utf8(&value.data).map_err(|_| MailError::Configuration("message requires UTF-8 text").into())
}

fn header(value: &StringObj, total: &mut usize) -> PreparationResult<()> {
    if value.data.len() > HEADER_VALUE_LIMIT { return Err(MailError::Capacity.into()); }
    *total = total.checked_add(value.data.len()).filter(|bytes| *bytes <= HEADER_INPUT_LIMIT).ok_or(MailError::Capacity)?;
    if value.data.iter().any(u8::is_ascii_control) { return Err(MailError::HeaderInjection.into()); }
    utf8(value)?;
    Ok(())
}

fn strings(value: Option<Value>, limit: usize, total: &mut usize) -> PreparationResult<Vec<Arc<StringObj>>> {
    let Some(value) = value else { return Ok(Vec::new()); };
    let mut output = Vec::new();
    let mut push = |source: Arc<StringObj>| -> PreparationResult<()> {
        header(&source, total)?;
        output.push(source);
        Ok(())
    };
    if value.is_array() {
        let array = value.as_array();
        let array = array.read();
        if array.elements.len() > limit { return Err(MailError::Capacity.into()); }
        for value in &array.elements { push(string_field(*value)?)?; }
    } else if value.is_json() {
        let json = value.as_json();
        let JsonVal::Array(array) = &json.root else { return Err(MailError::Configuration("message requires string arrays").into()); };
        let array = array.read();
        if array.len() > limit { return Err(MailError::Capacity.into()); }
        for value in array.iter() {
            let JsonVal::String(string) = value else { return Err(MailError::Configuration("message requires string arrays").into()); };
            push(Arc::clone(string))?;
        }
    } else { return Err(MailError::Configuration("message requires string arrays").into()); }
    Ok(output)
}

impl Snapshot {
    fn capture(fields: &MessageFields<'_>, config: &MailConfig) -> PreparationResult<Self> {
        let mut total = 0;
        header(&config.from, &mut total)?;
        let subject = string_field(fields.get(Field::Subject).ok_or(MailError::Configuration("requires a subject"))?)?;
        header(&subject, &mut total)?;
        let to = strings(fields.get(Field::To), RECIPIENT_LIMIT, &mut total)?;
        if to.is_empty() { return Err(MailError::Configuration("requires at least one recipient").into()); }
        let cc = strings(fields.get(Field::Cc), RECIPIENT_LIMIT - to.len(), &mut total)?;
        let bcc = strings(fields.get(Field::Bcc), RECIPIENT_LIMIT - to.len() - cc.len(), &mut total)?;
        let reply_to = fields.get(Field::ReplyTo).map(string_field).transpose()?;
        if let Some(reply_to) = &reply_to { header(reply_to, &mut total)?; }
        let attachments = strings(fields.get(Field::Attachments), ATTACHMENT_LIMIT, &mut total)?;
        let text = fields.get(Field::Text).map(string_field).transpose()?;
        let html = fields.get(Field::Html).map(string_field).transpose()?;
        let body_length = text.as_ref().map_or(0, |text| text.data.len())
            .checked_add(html.as_ref().map_or(0, |html| html.data.len())).ok_or(MailError::Capacity)?;
        if body_length > MESSAGE_SIZE_LIMIT { return Err(MailError::Capacity.into()); }
        Ok(Self { to, cc, bcc, reply_to, subject, text, html, attachments })
    }
}

pub struct PreparedMessage {
    bytes: Vec<u8>,
    sender: Mailbox,
    recipients: Vec<Mailbox>,
    message_id: String,
    file_id: String,
    dry_run: bool,
    workspace: Workspace,
}

impl PreparedMessage {
    pub fn bytes(&self) -> &[u8] { &self.bytes }
    pub fn sender(&self) -> &str { self.sender.address() }
    pub fn recipients(&self) -> impl ExactSizeIterator<Item = &str> {
        self.recipients.iter().map(Mailbox::address)
    }
    pub fn message_id(&self) -> &str { &self.message_id }
    pub fn file_id(&self) -> &str { &self.file_id }
    pub fn is_dry_run(&self) -> bool { self.dry_run }
    pub fn workspace_bytes(&self) -> usize { self.workspace.bytes() }

    pub(super) fn workspace(&mut self) -> &mut Workspace { &mut self.workspace }
}

fn mailboxes(values: &[Arc<StringObj>], config: &MailConfig) -> PreparationResult<Vec<Mailbox>> {
    let mut output = Vec::new();
    output.try_reserve_exact(values.len()).map_err(|_| MailError::Capacity)?;
    for value in values {
        let mailbox = Mailbox::parse(utf8(value)?)?;
        mailbox.check_allowed(&config.allow)?;
        output.push(mailbox);
    }
    Ok(output)
}

pub fn prepare(config: &MailConfig, fields: &MessageFields<'_>, files: &MailFiles, resources: &MailResources) -> PreparationResult<PreparedMessage> {
    let mut workspace = resources.admit_send()?;
    workspace.reserve(CONTROL_BUDGET)?;
    let snapshot = Snapshot::capture(fields, config)?;
    let sender = Mailbox::parse(utf8(&config.from)?)?;
    let to = mailboxes(&snapshot.to, config)?;
    let cc = mailboxes(&snapshot.cc, config)?;
    let bcc = mailboxes(&snapshot.bcc, config)?;
    let reply_to = snapshot.reply_to.as_ref().map(|value| Mailbox::parse(utf8(value)?)).transpose()?;
    let mut random = [0; 16];
    rand::rngs::OsRng.try_fill_bytes(&mut random).map_err(|_| MailError::Configuration("message identity unavailable"))?;
    let file_id = format!("{:032x}", u128::from_be_bytes(random));
    let message_id = format!("{file_id}@{}", sender.domain());
    let mut minimum_mime = snapshot.text.as_ref().map_or(0, |text| text.data.len())
        + snapshot.html.as_ref().map_or(0, |html| html.data.len());
    let mut loaded = Vec::new();
    loaded.try_reserve_exact(snapshot.attachments.len()).map_err(|_| MailError::Capacity)?;
    for path in &snapshot.attachments {
        loaded.push(attachments::load(files, utf8(path)?, &mut minimum_mime, &mut workspace)?);
    }
    let bytes = super::mime::encode(&snapshot, &sender, &to, &cc, reply_to.as_ref(), &loaded, &message_id, &mut workspace)?;
    let raw_capacity: usize = loaded.iter().map(|attachment| attachment.bytes.capacity()).sum();
    drop(loaded);
    workspace.release(raw_capacity);
    let mut recipients: Vec<Mailbox> = Vec::new();
    recipients.try_reserve_exact(to.len() + cc.len() + bcc.len()).map_err(|_| MailError::Capacity)?;
    for mailbox in to.into_iter().chain(cc).chain(bcc) {
        if !recipients.iter().any(|existing| existing.address() == mailbox.address()) { recipients.push(mailbox); }
    }
    Ok(PreparedMessage { bytes, sender, recipients, message_id, file_id, dry_run: config.dry_run, workspace })
}
