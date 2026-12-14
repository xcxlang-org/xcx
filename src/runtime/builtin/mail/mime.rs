use mail_builder::{MessageBuilder, headers::address::Address, writer::Writer};
use crate::mail::contract::MESSAGE_SIZE_LIMIT;
use super::address::Mailbox;
use super::attachments::Attachment;
use super::buffer;
use super::error::{PreparationError, PreparationResult};
use super::message::{Snapshot, utf8};
use super::resources::Workspace;

struct Output<'a> {
    bytes: Vec<u8>,
    workspace: &'a mut Workspace,
    error: Option<PreparationError>,
}

impl Writer for Output<'_> {
    fn write(&mut self, input: &[u8]) {
        if self.error.is_some() { return; }
        if let Err(error) = buffer::append(&mut self.bytes, input, MESSAGE_SIZE_LIMIT, self.workspace) {
            self.error = Some(error);
        }
    }

    fn reserve(&mut self, additional: usize) {
        if self.error.is_some() { return; }
        let capacity = self.bytes.len().saturating_add(additional).min(MESSAGE_SIZE_LIMIT);
        if let Err(error) = buffer::reserve(&mut self.bytes, capacity, self.workspace) {
            self.error = Some(error);
        }
    }
}

fn address(mailbox: &Mailbox) -> Address<'_> {
    Address::new_address(mailbox.name(), mailbox.address())
}

pub(super) fn encode(snapshot: &Snapshot, sender: &Mailbox, to: &[Mailbox], cc: &[Mailbox],
    reply_to: Option<&Mailbox>, attachments: &[Attachment], message_id: &str,
    workspace: &mut Workspace) -> PreparationResult<Vec<u8>>
{
    let mut message = MessageBuilder::new().from(address(sender))
        .to(Address::new_list(to.iter().map(address).collect()))
        .subject(utf8(&snapshot.subject)?).message_id(message_id);
    if !cc.is_empty() { message = message.cc(Address::new_list(cc.iter().map(address).collect())); }
    if let Some(reply_to) = reply_to { message = message.reply_to(address(reply_to)); }
    if let Some(text) = &snapshot.text { message = message.text_body(utf8(text)?); }
    if let Some(html) = &snapshot.html { message = message.html_body(utf8(html)?); }
    for attachment in attachments {
        message = message.attachment(attachment.content_type, attachment.filename.as_str(), attachment.bytes.as_slice());
    }
    let mut output = Output { bytes: Vec::new(), workspace, error: None };
    message.serialize(&mut output);
    if let Some(error) = output.error { return Err(error); }
    Ok(output.bytes)
}
