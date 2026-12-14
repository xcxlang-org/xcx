use parking_lot::Mutex;
use std::sync::atomic::AtomicU64;
use super::json_val::JsonVal;

pub struct JsonObj {
    pub root: JsonVal,
    pub cached_str: Mutex<Option<std::sync::Arc<super::string_obj::StringObj>>>,
    pub version: AtomicU64,
    pub cached_version: AtomicU64,
}

impl JsonObj {
    pub fn new(value: JsonVal) -> Self {
        Self {
            root: value,
            cached_str: Mutex::new(None),
            version: AtomicU64::new(0),
            cached_version: AtomicU64::new(1),
        }
    }
}

impl Clone for JsonObj {
    fn clone(&self) -> Self {
        Self::new(self.root.clone())
    }
}
