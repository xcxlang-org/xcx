# Bytecode registers

Bytecode uses eight-bit register operands. Registers are addressed within an execution frame, and the emitter rejects a frame that exceeds the capacity with S119. `src/compiler/registers.rs` validates individual slots and contiguous operand windows.

`FunctionCompiler::next_local` tracks the next temporary slot. `max_locals_used` records the high-water mark used to size the chunk's frame. During AST emission, `scope_tracker.rs` restores the allocation point supplied by the enclosing emitter when leaving a scope. Name lookup walks the lexical scopes from the innermost outward.

In HIR, logical locals are mapped to physical slots before emission. Mutually exclusive arms reuse slots, and expression temporaries are allocated above the local register floor. See [HIR bytecode emission](../hir/hir_codegen.md) for branch layout and [HIR inlining](../hir/hir_inline.md) for register-capacity handling at call sites.

Captured values occupy leading slots in the nested callable frame. Query lambdas reserve their row parameter before their captures. Capture discovery is in `src/compiler/captures.rs`.
