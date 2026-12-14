use super::parse;
use crate::runtime::builtin::net::workspace::HttpBudget;
use crate::vm::object::JsonVal;

#[test]
fn decoded_array_limits_capacity_growth_while_preserving_the_entire_sequence() {
    let workspace = HttpBudget::default().workspace();
    for count in [1_usize, 65, 4_097, 5_000, 20_000] {
        let source = format!("[{}7]", "0,".repeat(count - 1));
        let decoded = parse(source.as_bytes(), &mut workspace.lease()).unwrap().unwrap();
        let JsonVal::Array(values) = decoded else { panic!("Expected a JSON array") };
        let values = values.read();
        assert_eq!(values.len(), count);
        assert!(values.capacity() <= count + count.div_ceil(4));
        assert!(matches!(values.last(), Some(JsonVal::Int(7))));
        assert!(values[..count - 1].iter().all(|value| matches!(value, JsonVal::Int(0))));
    }
}
