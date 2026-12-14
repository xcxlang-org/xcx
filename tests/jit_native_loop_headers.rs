use xcx::jit::analysis::native_loop_headers;

#[test]
fn cold_branches_back_to_earlier_joins_are_not_loops() {
    let nodes = [0, 10, 20, 30, 80];
    let edges = [(0, 10), (10, 20), (10, 80), (80, 20), (20, 30)];
    assert!(native_loop_headers(&nodes, &edges).is_empty());
}

#[test]
fn nested_loops_remain_visible_among_cold_recovery_edges() {
    let nodes = [0, 10, 20, 30, 40, 50, 90];
    let edges = [(0, 10), (10, 20), (20, 30), (30, 20), (30, 40),
        (40, 10), (40, 50), (20, 90), (90, 30)];
    assert_eq!(native_loop_headers(&nodes, &edges), [10, 20]);
}

#[test]
fn a_loop_header_can_follow_its_latch_in_native_layout() {
    let nodes = [0, 10, 20, 30, 40];
    let edges = [(0, 30), (30, 10), (10, 20), (20, 30), (20, 40)];
    assert_eq!(native_loop_headers(&nodes, &edges), [30]);
}

#[test]
fn unreachable_cycles_are_excluded_and_self_loops_are_included() {
    let nodes = [0, 10, 20, 50, 60];
    let edges = [(0, 10), (10, 10), (10, 20), (50, 60), (60, 50)];
    assert_eq!(native_loop_headers(&nodes, &edges), [10]);
    assert!(native_loop_headers(&[], &[]).is_empty());
}

#[test]
fn deep_control_flow_does_not_use_the_host_call_stack() {
    let nodes: Vec<_> = (0..20_000).collect();
    let mut edges: Vec<_> = (0..19_999).map(|from| (from, from + 1)).collect();
    edges.push((19_999, 10_000));
    assert_eq!(native_loop_headers(&nodes, &edges), [10_000]);
}
