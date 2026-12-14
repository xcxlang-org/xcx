# HIR data structures

`src/hir/hir.rs` defines the representation used between the checked AST and the bytecode emitter.

- `HirFunc` holds a callable's signature, body, locals, branch groups and halt arms. The same representation describes ordinary functions and fibers.
- `HirLocal` is a logical local index. `HirLocalDef` records its name, declared type, constness and optional branch membership. The physical register is assigned during bytecode emission.
- `HirBranchGroup` records mutually exclusive arms and an optional parent arm. This information lets sibling arms reuse registers. A lambda uses its own locals and a designated index range for references to its enclosing locals.
- `HirExpr` carries the expression kind, a source span and a type field. Lowering supplies primitive literal types and uses `Unknown` for other expression forms. All locals and parameters retain their declared types separately.
- `HirStmt` carries a statement and its span. `InlineBlock` can represent a substituted function either as an expression with a result or as a standalone statement.

See [lowering](hir_lower.md), [inlining](hir_inline.md) and [register layout](hir_codegen.md).
