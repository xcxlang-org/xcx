use super::{INLINE_OBJECT_MEMBERS, parse};
use crate::runtime::builtin::net::workspace::HttpBudget;
use crate::vm::object::JsonVal;

#[test]
fn unordered_object_preserves_the_last_duplicate_across_member_storage() {
    let workspace = HttpBudget::default().workspace();
    for count in [INLINE_OBJECT_MEMBERS - 2, INLINE_OBJECT_MEMBERS, INLINE_OBJECT_MEMBERS * 2] {
        let mut entries = vec![r#""selected":0"#.to_owned()];
        entries.extend((0..count).rev().map(|index| format!(r#""field{index:02}":{index}"#)));
        entries.push(r#""selected":7"#.to_owned());
        let input = format!("{{{}}}", entries.join(","));
        let object = parse(input.as_bytes(), &mut workspace.lease()).unwrap().unwrap();
        let JsonVal::Object(fields) = object else { panic!("Expected a JSON object") };
        let fields = fields.read();
        assert_eq!(fields.len(), count + 1);
        for (index, (key, value)) in fields[..count].iter().enumerate() {
            assert_eq!(key.as_str(), format!("field{index:02}"));
            assert!(matches!(value, JsonVal::Int(value) if *value == index as i64));
        }
        assert_eq!(fields[count].0.as_str(), "selected");
        assert!(matches!(fields[count].1, JsonVal::Int(7)));
    }
}
