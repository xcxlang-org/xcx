use xcx::mail::contract::{MailError, WORKSPACE_LIMIT};
use xcx::runtime::builtin::mail::resources::MailResources;
use xcx::runtime::builtin::mail::template::render;
use xcx::vm::object::JsonVal;

#[test]
fn buffer_growth_reserves_new_and_old_capacities_at_the_same_time() {
    let resources = MailResources::default();
    let mut occupied = resources.workspace();
    occupied.reserve(WORKSPACE_LIMIT - 512).unwrap();
    let value = JsonVal::from_serde(serde_json::json!({"x":"x"}));
    let source = "a".repeat(256) + "{{x}}";
    assert_eq!(render(&source, &value, true, &resources), Err(MailError::Capacity));
    assert_eq!(resources.usage().workspace_bytes, WORKSPACE_LIMIT - 512);
    occupied.release(256);
    let output = render(&source, &value, true, &resources).unwrap();
    assert_eq!(output.len(), 257);
    assert_eq!(output.capacity(), 512);
    assert_eq!(resources.usage().workspace_bytes, WORKSPACE_LIMIT - 768);
    drop(occupied);
    assert_eq!(resources.usage().workspace_bytes, 0);
    assert_eq!(output.len(), 257);
}

#[test]
fn each_reference_snapshot_is_accounted_before_vector_allocation() {
    let resources = MailResources::default();
    let mut occupied = resources.workspace();
    occupied.reserve(WORKSPACE_LIMIT).unwrap();
    let value = JsonVal::from_serde(serde_json::json!({"items":[1]}));
    assert_eq!(render("{{#each items}}{{/each}}", &value, true, &resources), Err(MailError::Capacity));
    assert_eq!(resources.usage().workspace_bytes, WORKSPACE_LIMIT);
    occupied.release(std::mem::size_of::<JsonVal>());
    assert!(render("{{#each items}}{{/each}}", &value, true, &resources).unwrap().is_empty());
    assert_eq!(resources.usage().workspace_bytes, WORKSPACE_LIMIT - std::mem::size_of::<JsonVal>());
}
