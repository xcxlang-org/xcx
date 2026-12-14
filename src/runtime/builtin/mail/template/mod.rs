mod output;
mod parse;
mod render;

pub use render::render;

use crate::mail::contract::MailError;
use super::resources::MailResources;

pub fn escape(source: &str, resources: &MailResources) -> Result<Vec<u8>, MailError> {
    let mut output = output::Output::new(resources);
    output.escaped(source)?;
    Ok(output.finish())
}
