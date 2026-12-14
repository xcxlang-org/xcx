# HIR bytecode emission

`src/hir/compile_hir/driver.rs` compiles a callable to a `Chunk`. Statement emitters are in `src/hir/compile_hir`. Expressions use `src/hir/compile_expr`, including dedicated paths for calls, literals and mail expressions. Both HIR and script AST emission use the same `FunctionCompiler`, constant pool and opcode representation.

## Register layout

`register_layout.rs` maps logical HIR locals to physical registers. Each group of mutually exclusive arms starts at the same register. The widest arm determines how much space the group needs. Locals in the parent scope remain available to every arm. The emitted code activates each arm's bindings only while compiling that arm.

The emitter allocates temporaries above the local register floor. `FunctionCompiler` checks capacity when a register is allocated or a contiguous argument window is reserved. The chunk records its register high-water mark. Inlining candidates must fit this same layout.

## Control flow and calls

The statement emitters resolve branch and loop jumps after the target offsets are known. `InlineBlock` uses an inline frame to collect return jumps and place the result in its destination. Fiber halt arms are emitted as landing pads recorded in the callable chunk. Built-in calls can emit dedicated opcodes, and SQLite predicates may emit a separate callable with SQL predicate metadata.
