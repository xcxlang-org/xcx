# Lowering the AST to HIR

`src/hir/lower.rs` lowers function and fiber definitions found directly in the program's top-level statement list. `src/compiler/globals.rs` assigns callable indices before lowering, including for definitions inside script-level blocks. Those block-local definitions are handled by the AST statement emitter, along with script-level executable statements.

`HirFuncBuilder` tracks lexical bindings and allocates logical local indices. `lower_stmt.rs` lowers declarations and control flow, recording branch membership for local declarations in mutually exclusive arms. `lower_match.rs` lowers match patterns, guards and bodies.

`lower_expr.rs` maps identifiers to a local index or a known global. Other names remain `UnresolvedName` for code generation. It preserves member access and method calls as separate forms and lowers checked mail configuration and send fields. `HirExpr::ty` stores primitive literal types at this stage. Parameter and local declarations carry their own type information.
