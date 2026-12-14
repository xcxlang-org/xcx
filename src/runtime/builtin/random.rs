use rand::Rng;
use crate::vm::value::{Value, TAG_ARR, TAG_BOOL_ARR, TAG_MAP, TAG_SET};

pub fn choice(collection: Value) -> Result<Value, &'static str> {
    let mut rng = rand::rng();
    let selected = match collection.tag {
        TAG_ARR => {
            let array = collection.as_array();
            let array = array.read();
            if array.elements.is_empty() { return Err("Cannot choose from an empty collection"); }
            let value = array.elements[rng.random_range(0..array.elements.len())];
            unsafe { value.inc_ref(); }
            value
        }
        TAG_BOOL_ARR => {
            let array = collection.as_bool_array();
            let array = array.read();
            if array.data.is_empty() { return Err("Cannot choose from an empty collection"); }
            Value::from_bool(array.data[rng.random_range(0..array.data.len())] != 0)
        }
        TAG_SET => {
            let set = collection.as_set();
            let mut set = set.write();
            if set.cache.is_none() {
                set.cache = Some(set.elements.iter().copied().collect());
            }
            let cache = set.cache.as_ref().unwrap();
            if cache.is_empty() { return Err("Cannot choose from an empty collection"); }
            let value = cache[rng.random_range(0..cache.len())];
            unsafe { value.inc_ref(); }
            value
        }
        TAG_MAP => {
            let map = collection.as_map();
            let map = map.read();
            if map.elements.is_empty() { return Err("Cannot choose from an empty collection"); }
            let value = map.elements[rng.random_range(0..map.elements.len())].0;
            unsafe { value.inc_ref(); }
            value
        }
        _ => return Err("Random choice requires a collection"),
    };
    Ok(selected)
}
