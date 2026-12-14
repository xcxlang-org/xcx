# Abstract syntax tree

`src/frontend/ast/node.rs` defines `Program`, which holds the statements parsed from a source or expanded include tree. `stmt.rs` and `expr.rs` define the statement and expression nodes. Each node carries a `Span`, and interned names carry a `StringId`.

The AST distinguishes member access from a method call. Argument nodes distinguish positional and named arguments. Function and fiber definitions carry the parameter list and optional return type. Fiber recovery arms and match patterns have dedicated data structures.

| Source | What it represents |
|---|---|
| `table.rs` | Column definitions and attributes. |
| `match_arm.rs` | Match arms, patterns and guards. |
| `mail.rs` | Mail declarations and message fields. |
| `ty.rs` | Access to the semantic types used in declarations and signatures. |
| `visit_mut.rs` | Mutable traversal used when transforming syntax. |

Semantic analysis validates and resolves the expanded AST. The compiler emits script-level statements from the AST and lowers callable bodies to [HIR](../hir/README.md).
