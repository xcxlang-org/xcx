use std::fmt;
use std::sync::Arc;

use parking_lot::RwLock;
use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};

use crate::vm::object::{JsonVal, StringObj};

use super::transport::HttpFailure;
use super::workspace::{Lease, bytes_for};

const SHARED_KEY_LIMIT: usize = 256;
const INLINE_OBJECT_MEMBERS: usize = 8;

pub(super) fn parse(bytes: &[u8], tree: &mut Lease) -> Result<Option<JsonVal>, HttpFailure> {
    let first = bytes.iter().copied().find(|byte| !matches!(byte, b' ' | b'\t' | b'\n' | b'\r'));
    if !matches!(first, Some(b'[' | b'{' | b'"' | b'-' | b'0'..=b'9' | b't' | b'f' | b'n')) {
        return Ok(None);
    }
    let mut scratch = tree.sibling();
    if let Some(encoded) = longest_escaped_string(bytes) {
        scratch.reserve(3 * (encoded + 4).max(8))?;
    }
    let keys = KeyDictionary { entries: Vec::new(), storage: tree.sibling() };
    let mut state = DecodeState { tree, keys, failure: None };
    let mut parser = serde_json::Deserializer::from_slice(bytes);
    let parsed = JsonSeed(&mut state).deserialize(&mut parser);
    if let Some(error) = state.failure {
        return Err(error);
    }
    Ok(parsed.ok().filter(|_| parser.end().is_ok()))
}

fn longest_escaped_string(bytes: &[u8]) -> Option<usize> {
    if !bytes.contains(&b'\\') {
        return None;
    }
    let mut longest = None;
    let mut start = None;
    let mut escaped = false;
    let mut skip = false;
    for (index, &byte) in bytes.iter().enumerate() {
        if let Some(start_index) = start {
            if skip {
                skip = false;
            } else if byte == b'\\' {
                escaped = true;
                skip = true;
            } else if byte == b'"' {
                if escaped { longest = Some(longest.unwrap_or(0).max(index - start_index)); }
                start = None;
                escaped = false;
            }
        } else if byte == b'"' {
            start = Some(index + 1);
        }
    }
    if let Some(start) = start.filter(|_| escaped) {
        longest = Some(longest.unwrap_or(0).max(bytes.len() - start));
    }
    longest
}

struct DecodeState<'a> {
    tree: &'a mut Lease,
    keys: KeyDictionary,
    failure: Option<HttpFailure>,
}

impl DecodeState<'_> {
    fn allocate<E: de::Error, T>(&mut self, work: impl FnOnce(&mut Lease) -> Result<T, HttpFailure>) -> Result<T, E> {
        let result = work(self.tree);
        self.account(result)
    }

    fn account<E: de::Error, T>(&mut self, result: Result<T, HttpFailure>) -> Result<T, E> {
        result.map_err(|error| {
            self.failure = Some(error);
            E::custom("HTTP JSON allocation exceeded its workspace")
        })
    }
}

struct KeyDictionary {
    entries: Vec<Arc<String>>,
    storage: Lease,
}

impl KeyDictionary {
    fn intern(&mut self, key: &str, tree: &mut Lease) -> Result<Arc<String>, HttpFailure> {
        let index = match self.entries.binary_search_by(|entry| entry.as_str().cmp(key)) {
            Ok(index) => return Ok(Arc::clone(&self.entries[index])),
            Err(index) => index,
        };
        tree.reserve_arc::<String>()?;
        tree.reserve(key.len())?;
        let mut text = String::new();
        text.try_reserve_exact(key.len()).map_err(|_| HttpFailure::Capacity)?;
        text.push_str(key);
        let key = Arc::new(text);
        let count = self.entries.len();
        if count < SHARED_KEY_LIMIT {
            self.storage.grow(&mut self.entries, count + 1, SHARED_KEY_LIMIT)?;
            self.entries.insert(index, Arc::clone(&key));
        }
        Ok(key)
    }
}

struct JsonSeed<'a, 'b>(&'a mut DecodeState<'b>);
struct KeySeed<'a, 'b>(&'a mut DecodeState<'b>);

impl<'de> DeserializeSeed<'de> for JsonSeed<'_, '_> {
    type Value = JsonVal;

    fn deserialize<D: de::Deserializer<'de>>(self, parser: D) -> Result<Self::Value, D::Error> {
        parser.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for JsonSeed<'_, '_> {
    type Value = JsonVal;

    fn expecting(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result { output.write_str("a JSON value") }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> { Ok(JsonVal::Null) }
    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Self::Value, E> { Ok(JsonVal::Bool(value)) }
    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> { Ok(JsonVal::Int(value)) }
    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
        Ok(i64::try_from(value).map_or_else(|_| JsonVal::Float(value as f64), JsonVal::Int))
    }
    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> { Ok(JsonVal::Float(value)) }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        self.0.allocate(|lease| {
            lease.reserve_arc::<StringObj>()?;
            let mut bytes = lease.allocate(value.len())?;
            bytes.extend_from_slice(value.as_bytes());
            Ok(JsonVal::String(Arc::new(StringObj::new(bytes))))
        })
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element_seed(JsonSeed(&mut *self.0))? {
            let required = values.len() + 1;
            self.0.allocate(|lease| lease.grow_compact(&mut values, required))?;
            values.push(value);
        }
        self.0.allocate(|lease| lease.reserve_arc::<RwLock<Vec<JsonVal>>>())?;
        Ok(JsonVal::Array(Arc::new(RwLock::new(values))))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        type Member = (Arc<String>, JsonVal, usize);
        let mut inline: [Option<Member>; INLINE_OBJECT_MEMBERS] = [const { None }; INLINE_OBJECT_MEMBERS];
        let mut overflow: Vec<Option<Member>> = Vec::new();
        let mut length = 0;
        while let Some(key) = map.next_key_seed(KeySeed(&mut *self.0))? {
            let value = map.next_value_seed(JsonSeed(&mut *self.0))?;
            let member = Some((key, value, length));
            if length < inline.len() {
                inline[length] = member;
            } else {
                self.0.allocate(|lease| lease.grow(&mut overflow, length + 1, usize::MAX))?;
                if overflow.is_empty() {
                    overflow.extend(inline.iter_mut().map(Option::take));
                }
                overflow.push(member);
            }
            length += 1;
        }
        let members = if overflow.is_empty() { &mut inline[..length] } else { overflow.as_mut_slice() };
        members.sort_unstable_by(|left, right| {
            let left = left.as_ref().map(|(key, _, index)| (key.as_str(), *index));
            let right = right.as_ref().map(|(key, _, index)| (key.as_str(), *index));
            left.cmp(&right)
        });
        let mut previous_key = None;
        let mut count = 0;
        for (key, _, _) in members.iter().filter_map(Option::as_ref) {
            if previous_key != Some(key.as_str()) {
                count += 1;
                previous_key = Some(key.as_str());
            }
        }
        let mut fields: Vec<(Arc<String>, JsonVal)> = self.0.allocate(|lease| lease.allocate(count))?;
        for (key, value, _) in members.iter_mut().filter_map(Option::take) {
            if let Some((last_key, last_value)) = fields.last_mut().filter(|(last_key, _)| *last_key == key) {
                *last_key = key;
                *last_value = value;
            } else {
                fields.push((key, value));
            }
        }
        let previous = self.0.allocate(|_| bytes_for::<Option<Member>>(overflow.capacity()))?;
        drop(overflow);
        self.0.tree.release(previous);
        self.0.allocate(|lease| lease.reserve_arc::<RwLock<Vec<(Arc<String>, JsonVal)>>>())?;
        Ok(JsonVal::Object(Arc::new(RwLock::new(fields))))
    }
}

impl<'de> DeserializeSeed<'de> for KeySeed<'_, '_> {
    type Value = Arc<String>;

    fn deserialize<D: de::Deserializer<'de>>(self, parser: D) -> Result<Self::Value, D::Error> {
        parser.deserialize_str(self)
    }
}

impl<'de> Visitor<'de> for KeySeed<'_, '_> {
    type Value = Arc<String>;

    fn expecting(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result { output.write_str("a JSON object key") }

    fn visit_str<E: de::Error>(self, key: &str) -> Result<Self::Value, E> {
        let result = self.0.keys.intern(key, self.0.tree);
        self.0.account(result)
    }
}

#[cfg(test)]
#[path = "../../../../tests/network_qualification/http_response_key_sharing.rs"]
mod key_tests;

#[cfg(test)]
#[path = "../../../../tests/network_qualification/http_response_object_members.rs"]
mod member_tests;

#[cfg(test)]
#[path = "../../../../tests/network_qualification/http_response_array_growth.rs"]
mod array_tests;
