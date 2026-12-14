use super::{HttpBudget, HttpFailure, REQUEST_LIMIT, SHARED_LIMIT};

#[test]
fn rejection_rolls_back_both_budget_counters() {
    let budget = HttpBudget::default();
    let first = budget.workspace();
    let mut held = first.lease();
    let mut sibling = first.lease();
    held.reserve(REQUEST_LIMIT - 1).unwrap();
    assert!(matches!(sibling.reserve(2), Err(HttpFailure::Capacity)));
    sibling.reserve(1).unwrap();

    let mut second = budget.workspace().lease();
    second.reserve(SHARED_LIMIT - REQUEST_LIMIT).unwrap();
    let mut third = budget.workspace().lease();
    assert!(matches!(third.reserve(1), Err(HttpFailure::Capacity)));
    drop(second);
    third.reserve(REQUEST_LIMIT).unwrap();
}

#[test]
fn buffer_growth_reserves_overlap_before_moving_the_contents() {
    let budget = HttpBudget::default();
    let workspace = budget.workspace();
    let mut buffer_lease = workspace.lease();
    let mut buffer = buffer_lease.allocate(16).unwrap();
    buffer.extend_from_slice(b"request");
    let mut retained = workspace.lease();
    retained.reserve(REQUEST_LIMIT - 32).unwrap();

    assert!(matches!(buffer_lease.grow(&mut buffer, 17, 32), Err(HttpFailure::Capacity)));
    assert_eq!(buffer.capacity(), 16);
    assert_eq!(buffer, b"request");
    drop(retained);
    buffer_lease.grow(&mut buffer, 17, 32).unwrap();
    assert_eq!(buffer.capacity(), 32);
    assert_eq!(buffer, b"request");
}
