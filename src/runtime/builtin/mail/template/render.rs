use std::fmt::Write;
use crate::mail::contract::{MailError, TEMPLATE_ITERATION_LIMIT};
use crate::vm::object::JsonVal;
use super::super::resources::MailResources;
use super::output::Output;
use super::parse::{self, Tag};

fn resolve(root: &JsonVal, path: &str, element: bool) -> Result<JsonVal, MailError> {
    if element && path == "this" {
        return Ok(root.clone());
    }
    let mut current = root.clone();
    for segment in parse::segments(path) {
        let next = match &current {
            JsonVal::Object(object) => object.read().iter()
                .find(|(key, _)| key.as_str() == segment).map(|(_, value)| value.clone()),
            JsonVal::Array(array) => segment.parse::<usize>().ok()
                .and_then(|index| array.read().get(index).cloned()),
            _ => None,
        };
        current = next.ok_or(MailError::Template("path does not exist"))?;
    }
    Ok(current)
}

struct Number {
    bytes: [u8; 64],
    length: usize,
}

impl Write for Number {
    fn write_str(&mut self, value: &str) -> std::fmt::Result {
        let end = self.length.checked_add(value.len()).filter(|end| *end <= self.bytes.len())
            .ok_or(std::fmt::Error)?;
        self.bytes[self.length..end].copy_from_slice(value.as_bytes());
        self.length = end;
        Ok(())
    }
}

fn scalar(output: &mut Output, value: JsonVal, escaped: bool) -> Result<(), MailError> {
    let mut number = Number { bytes: [0; 64], length: 0 };
    let string;
    let text = match value {
        JsonVal::Null => "null",
        JsonVal::Bool(true) => "true",
        JsonVal::Bool(false) => "false",
        JsonVal::Int(value) => {
            write!(number, "{value}").map_err(|_| MailError::Template("has an invalid number"))?;
            std::str::from_utf8(&number.bytes[..number.length]).map_err(|_| MailError::Template("has an invalid number"))?
        }
        JsonVal::Float(value) if value.is_finite() => {
            let value = serde_json::Number::from_f64(value).ok_or(MailError::Template("has an invalid number"))?;
            write!(number, "{value}").map_err(|_| MailError::Template("has an invalid number"))?;
            std::str::from_utf8(&number.bytes[..number.length]).map_err(|_| MailError::Template("has an invalid number"))?
        }
        JsonVal::String(value) => {
            string = value;
            std::str::from_utf8(&string.data).map_err(|_| MailError::Template("requires UTF-8 text"))?
        }
        _ => return Err(MailError::Template("requires a scalar substitution")),
    };
    if escaped { output.escaped(text) } else { output.append(text) }
}

fn values(source: &str, root: &JsonVal, output: &mut Output, html: bool, element: bool) -> Result<(), MailError> {
    let mut offset = 0;
    while let Some(token) = parse::next(source, offset)? {
        output.append(&source[offset..token.start])?;
        match token.tag {
            Tag::Value { path, raw } => scalar(output, resolve(root, path, element)?, html && !raw)?,
            _ => return Err(MailError::Template("has an invalid each block")),
        }
        offset = token.end;
    }
    output.append(&source[offset..])
}

pub fn render(source: &str, data: &JsonVal, html: bool, resources: &MailResources) -> Result<Vec<u8>, MailError> {
    parse::validate(source)?;
    let mut output = Output::new(resources);
    let mut offset = 0;
    let mut iterations = 0usize;
    while let Some(token) = parse::next(source, offset)? {
        output.append(&source[offset..token.start])?;
        match token.tag {
            Tag::Value { path, raw } => scalar(&mut output, resolve(data, path, false)?, html && !raw)?,
            Tag::Each(path) => {
                let mut cursor = token.end;
                let terminator = loop {
                    let next = parse::next(source, cursor)?.ok_or(MailError::Template("has an unclosed each block"))?;
                    if matches!(next.tag, Tag::End) { break next; }
                    cursor = next.end;
                };
                let JsonVal::Array(array) = resolve(data, path, false)? else {
                    return Err(MailError::Template("each requires an array"));
                };
                let mut workspace = resources.workspace();
                let elements = {
                    let array = array.read();
                    iterations = iterations.checked_add(array.len())
                        .filter(|count| *count <= TEMPLATE_ITERATION_LIMIT)
                        .ok_or(MailError::Template("exceeds the iteration limit"))?;
                    workspace.reserve(array.len().checked_mul(std::mem::size_of::<JsonVal>()).ok_or(MailError::Capacity)?)?;
                    let mut elements = Vec::new();
                    elements.try_reserve_exact(array.len()).map_err(|_| MailError::Capacity)?;
                    elements.extend(array.iter().cloned());
                    elements
                };
                for element in &elements {
                    values(&source[token.end..terminator.start], element, &mut output, html, true)?;
                }
                offset = terminator.end;
                continue;
            }
            Tag::End => return Err(MailError::Template("has an unmatched each terminator")),
        }
        offset = token.end;
    }
    output.append(&source[offset..])?;
    Ok(output.finish())
}
