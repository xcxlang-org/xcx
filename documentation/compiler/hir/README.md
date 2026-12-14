# High-level intermediate representation

XCX lowers top-level callable definitions from the checked AST to HIR. Eligible calls within those functions can be inlined before bytecode emission. Script-level executable statements and callable definitions inside script-level blocks use the AST emitter. Both paths target the same VM instruction set.

- [Data structures](hir_core.md)
- [AST lowering](hir_lower.md)
- [Inlining and capacity checks](hir_inline.md)
- [Emission and register layout](hir_codegen.md)
