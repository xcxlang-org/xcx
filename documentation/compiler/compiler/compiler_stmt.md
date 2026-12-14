# Statements and control flow

`src/compiler/compile_stmt.rs` dispatches AST statements. Declarations use `compile_decl.rs` and table emitters use `compile_table.rs`. `compile_control.rs` emits branches and loops, and `compile_match.rs` handles matching.

Branch targets and loop exits are patched when their bytecode offsets are known. Loop frames record pending `break` and `continue` jumps. When a loop iterates a fiber, the frame also records the fiber register so an early exit can close it.

`compile_fiber.rs` emits fiber construction and yield instructions. The statement dispatcher emits explicit `return` instructions. Callable compilation records recovery arms as bytecode offsets that the VM uses to handle a pending halt.

The [HIR emitter](../hir/hir_codegen.md) produces the same opcode families through its own statement dispatcher and shares the frame and constant-pool machinery.
