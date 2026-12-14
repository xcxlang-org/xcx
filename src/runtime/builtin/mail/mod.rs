pub mod resources;
pub mod template;
pub mod config;
pub mod delivery;
pub mod address;
pub mod attachments;
pub mod dry_run;
pub mod error;
pub mod files;
pub mod message;
pub mod mime;
mod buffer;
pub(crate) mod rate;
pub(crate) mod service;
pub mod resolver;
pub mod transport;

use std::sync::Arc;
use crate::mail::contract::MailError;
use crate::vm::object::StringObj;
use crate::vm::value::Value;
use resources::MailResources;
pub use crate::mail::contract::TemplateOperation;

pub fn evaluate(operation: TemplateOperation, source: Value, data: Value, resources: &MailResources) -> Result<Value, MailError> {
    if !source.is_string() {
        return Err(MailError::Template("requires a string source"));
    }
    let source = source.as_string();
    let source = std::str::from_utf8(&source.data).map_err(|_| MailError::Template("requires UTF-8 text"))?;
    let bytes = match operation {
        TemplateOperation::Escape => template::escape(source, resources)?,
        TemplateOperation::Render | TemplateOperation::RenderText => {
            if !data.is_json() && !data.is_int() && !data.is_float() && !data.is_bool() && !data.is_string() {
                return Err(MailError::Template("requires JSON data"));
            }
            let data = crate::vm::utils::json::value_to_json(&data);
            template::render(source, &data, operation == TemplateOperation::Render, resources)?
        }
    };
    Ok(Value::from_string(Arc::new(StringObj::new(bytes))))
}
