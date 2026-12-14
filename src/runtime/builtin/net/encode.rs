use std::fmt::{self, Write};

use crate::vm::object::JsonVal;
use crate::vm::value::{Tag, Value, heap_object};

use super::transport::HttpFailure;
use super::workspace::Lease;

const NESTING_LIMIT: usize = 128;
const HEX: &[u8; 16] = b"0123456789abcdef";
pub(super) const REPLACEMENT: &[u8] = "\u{fffd}".as_bytes();

pub(super) struct Encoder<'a> {
    bytes: Vec<u8>,
    lease: &'a mut Lease,
    limit: usize,
    limit_error: &'static str,
    formatting_error: Option<HttpFailure>,
}

impl<'a> Encoder<'a> {
    pub(super) fn new(lease: &'a mut Lease, limit: usize, limit_error: &'static str) -> Self {
        Self { bytes: Vec::new(), lease, limit, limit_error, formatting_error: None }
    }

    pub(super) fn push(&mut self, bytes: &[u8]) -> Result<(), HttpFailure> {
        let required = self.bytes.len().checked_add(bytes.len()).filter(|length| *length <= self.limit)
            .ok_or(HttpFailure::Request(self.limit_error))?;
        self.lease.grow(&mut self.bytes, required, self.limit)?;
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    pub(super) fn finish(self) -> Vec<u8> {
        self.bytes
    }

    pub(super) fn finish_text(self) -> Result<String, HttpFailure> {
        String::from_utf8(self.bytes).map_err(|_| HttpFailure::Request("Invalid HTTP text"))
    }

    pub(super) fn value(&mut self, value: Value) -> Result<(), HttpFailure> {
        self.write_value(value, 0)
    }

    pub(super) fn json_text(&mut self, value: &JsonVal) -> Result<(), HttpFailure> {
        match value {
            JsonVal::String(text) => self.lossy(&text.data),
            other => self.write_json(other, 0),
        }
    }

    fn formatted(&mut self, args: fmt::Arguments<'_>) -> Result<(), HttpFailure> {
        self.write_fmt(args).map_err(|_| self.formatting_error.take()
            .unwrap_or(HttpFailure::Request("HTTP text could not be encoded")))
    }

    fn lossy(&mut self, bytes: &[u8]) -> Result<(), HttpFailure> {
        for chunk in bytes.utf8_chunks() {
            self.push(chunk.valid().as_bytes())?;
            if !chunk.invalid().is_empty() {
                self.push(REPLACEMENT)?;
            }
        }
        Ok(())
    }

    fn write_value(&mut self, value: Value, depth: usize) -> Result<(), HttpFailure> {
        check_depth(depth)?;
        match value.tag() {
            Tag::String => self.lossy(&value.as_string().data),
            Tag::Json => self.write_json(&value.as_json().root, depth),
            Tag::Array => {
                let array = value.as_array();
                self.push(b"[")?;
                for (index, element) in array.read_recursive().iter().enumerate() {
                    self.separator(index, b",")?;
                    self.write_value(*element, depth + 1)?;
                }
                self.push(b"]")
            }
            Tag::BoolArray => {
                let array = value.as_bool_array();
                self.push(b"[")?;
                for (index, element) in array.read_recursive().data.iter().enumerate() {
                    self.separator(index, b",")?;
                    self.push(if *element != 0 { b"true" } else { b"false" })?;
                }
                self.push(b"]")
            }
            Tag::Set => {
                let set = value.as_set();
                for (index, element) in set.read_recursive().elements.iter().enumerate() {
                    self.separator(index, b", ")?;
                    self.write_value(*element, depth + 1)?;
                }
                Ok(())
            }
            Tag::Map => {
                let map = value.as_map();
                for (index, (key, element)) in map.read_recursive().iter().enumerate() {
                    self.separator(index, b", ")?;
                    self.write_value(*key, depth + 1)?;
                    self.push(b" :: ")?;
                    self.write_value(*element, depth + 1)?;
                }
                Ok(())
            }
            Tag::Database => {
                let db = heap_object::as_db(&value);
                self.formatted(format_args!("Database(engine={}, path={})", db.engine, db.path))
            }
            Tag::Int => self.formatted(format_args!("{}", value.as_i64())),
            Tag::Float => self.formatted(format_args!("{}", value.as_f64())),
            _ => self.push(value.to_string().as_bytes()),
        }
    }

    fn write_json(&mut self, value: &JsonVal, depth: usize) -> Result<(), HttpFailure> {
        check_depth(depth)?;
        match value {
            JsonVal::Null => self.push(b"null"),
            JsonVal::Bool(value) => self.push(if *value { b"true" } else { b"false" }),
            JsonVal::Int(value) => self.formatted(format_args!("{value}")),
            JsonVal::Float(value) => self.formatted(format_args!("{value}")),
            JsonVal::String(text) => self.quoted(&text.data),
            JsonVal::Array(array) => {
                self.push(b"[")?;
                for (index, element) in array.read_recursive().iter().enumerate() {
                    self.separator(index, b",")?;
                    self.write_json(element, depth + 1)?;
                }
                self.push(b"]")
            }
            JsonVal::Object(object) => {
                self.push(b"{")?;
                for (index, (key, element)) in object.read_recursive().iter().enumerate() {
                    self.separator(index, b",")?;
                    self.quoted(key.as_bytes())?;
                    self.push(b":")?;
                    self.write_json(element, depth + 1)?;
                }
                self.push(b"}")
            }
        }
    }

    fn separator(&mut self, index: usize, separator: &[u8]) -> Result<(), HttpFailure> {
        if index == 0 { Ok(()) } else { self.push(separator) }
    }

    fn quoted(&mut self, text: &[u8]) -> Result<(), HttpFailure> {
        self.push(b"\"")?;
        for chunk in text.utf8_chunks() {
            let bytes = chunk.valid().as_bytes();
            let mut start = 0;
            for (index, &byte) in bytes.iter().enumerate() {
                let escaped = match byte {
                    b'"' => b"\\\"",
                    b'\\' => b"\\\\",
                    b'\n' => b"\\n",
                    b'\r' => b"\\r",
                    b'\t' => b"\\t",
                    8 => b"\\b",
                    12 => b"\\f",
                    0..=31 => {
                        self.push(&bytes[start..index])?;
                        self.push(&[b'\\', b'u', b'0', b'0', HEX[(byte >> 4) as usize], HEX[(byte & 15) as usize]])?;
                        start = index + 1;
                        continue;
                    }
                    _ => continue,
                };
                self.push(&bytes[start..index])?;
                self.push(escaped)?;
                start = index + 1;
            }
            self.push(&bytes[start..])?;
            if !chunk.invalid().is_empty() {
                self.push(REPLACEMENT)?;
            }
        }
        self.push(b"\"")
    }
}

impl fmt::Write for Encoder<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.push(text.as_bytes()).map_err(|error| {
            self.formatting_error = Some(error);
            fmt::Error
        })
    }
}

fn check_depth(depth: usize) -> Result<(), HttpFailure> {
    if depth < NESTING_LIMIT { Ok(()) } else { Err(HttpFailure::Request("HTTP request nesting limit exceeded")) }
}
