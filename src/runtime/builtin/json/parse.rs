use crate::vm::value::Value;
use crate::vm::utils::json::json_val_to_value;

struct JsonCache {
    map: std::collections::HashMap<String, crate::vm::object::JsonVal>,
    order: std::collections::VecDeque<String>,
    total_len: usize,
}

impl JsonCache {
    fn new() -> Self {
        Self {
            map: std::collections::HashMap::with_capacity(16),
            order: std::collections::VecDeque::with_capacity(16),
            total_len: 0,
        }
    }

    fn get(&self, key: &str) -> Option<crate::vm::object::JsonVal> {
        self.map.get(key).cloned()
    }

    fn insert(&mut self, key: String, val: crate::vm::object::JsonVal) {
        let key_len = key.len();
        
        if self.map.contains_key(&key) {
            self.map.insert(key.clone(), val);
            if let Some(pos) = self.order.iter().position(|x| x == &key) {
                self.order.remove(pos);
            }
            self.order.push_back(key);
            return;
        }

        while (self.order.len() >= 16 || self.total_len + key_len > 512_000) && !self.order.is_empty() {
            if let Some(oldest) = self.order.pop_front() {
                self.total_len = self.total_len.saturating_sub(oldest.len());
                self.map.remove(&oldest);
            }
        }

        self.total_len += key_len;
        self.order.push_back(key.clone());
        self.map.insert(key, val);
    }
}

fn parse_json(s: &str) -> Result<crate::vm::object::JsonVal, serde_json::Error> {
    use serde::Deserialize as _;
    let relaxed;
    let mut de = serde_json::Deserializer::from_str(s);
    de.disable_recursion_limit();
    let value = match crate::vm::object::JsonVal::deserialize(&mut de) {
        Ok(value) => value,
        Err(_) => {
            relaxed = relaxed_preprocess(s);
            de = serde_json::Deserializer::from_str(&relaxed);
            de.disable_recursion_limit();
            crate::vm::object::JsonVal::deserialize(&mut de)?
        }
    };
    de.end()?;
    Ok(value)
}

pub fn handle_json_parse(json_str: &str) -> Value {
    parse_json_value(json_str, 0)
}

fn parse_json_value(json_str: &str, ip: usize) -> Value {
    thread_local! {
        static JSON_CACHE: std::cell::RefCell<JsonCache> = std::cell::RefCell::new(JsonCache::new());
    }

    let cached_val = if json_str.len() <= 16384 {
        JSON_CACHE.with(|c| {
            c.borrow().get(json_str)
        })
    } else {
        None
    };

    if let Some(val) = cached_val {
        let fresh = val.deep_clone();
        return json_val_to_value(&fresh);
    }

    let json_val = match parse_json(json_str) {
        Ok(value) => value,
        Err(_) => {
            let snippet: String = json_str
                .chars()
                .take(80)
                .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                .collect();
            crate::vm::core::executor::Executor::raise_runtime_error_at_active(format!(
                "Invalid JSON (R305): {}",
                snippet
            ), ip);
            return Value::from_bool(false);
        }
    };

    if json_str.len() <= 16384 {
        JSON_CACHE.with(|c| {
            c.borrow_mut().insert(json_str.to_string(), json_val.deep_clone());
        });
    }

    json_val_to_value(&json_val)
}

fn relaxed_preprocess(s: &str) -> String {
    let mut result = s.as_bytes().to_vec();
    let mut stack = Vec::new();
    let mut in_string = false;
    let mut escaped = false;

    for i in 0..result.len() {
        let b = result[i];
        if in_string {
            if escaped { escaped = false; }
            else if b == b'\\' { escaped = true; }
            else if b == b'"' { in_string = false; }
        } else {
            match b {
                b'"' => { in_string = true; }
                b'{' => { stack.push((i, false)); }
                b':' => {
                    if let Some(top) = stack.last_mut() {
                        top.1 = true;
                    }
                }
                b'}' => {
                    if let Some((start_idx, has_colon)) = stack.pop() {
                        if !has_colon {
                            result[start_idx] = b'[';
                            result[i] = b']';
                        }
                    }
                }
                _ => {}
            }
        }
    }
    String::from_utf8(result).unwrap_or_else(|_| s.to_string())
}

pub fn json_parse_impl(src: Value, ip: usize) -> Value {

    if src.tag == crate::vm::value::nan_boxing::TAG_STR {
        let arc = crate::vm::value::heap_object::as_string(&src);
        match std::str::from_utf8(&arc.data) {
            Ok(s) => parse_json_value(s, ip),
            Err(_) => {
                let s = String::from_utf8_lossy(&arc.data).into_owned();
                parse_json_value(&s, ip)
            }
        }
    } else {
        let s = src.to_string();
        parse_json_value(&s, ip)
    }
}


pub fn is_parseable_json(s: &str) -> bool {
    parse_json(s).is_ok()
}
