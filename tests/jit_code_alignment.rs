use xcx::jit::JIT;
use xcx::vm::opcode::{Chunk, OpCode};

#[test]
fn allocated_entries_share_the_loop_planners_alignment_boundary() {
    let mut jit = JIT::new();
    for index in 0..16 {
        let name = format!("aligned_entry_{index}");
        let chunk = Chunk::new(vec![OpCode::ReturnVoid], vec![], false, 1, name.clone(), 0);
        for (id, function_index) in [(index * 2, u32::MAX), (index * 2 + 1, 0)] {
            let entry = jit
                .compile_method(id, function_index, &chunk, &[], &[], &name)
                .expect("compile aligned entry");
            assert!(!entry.is_null());
            assert_eq!(entry as usize % 64, 0, "unaligned entry {id}: {entry:p}");
        }
    }
}
