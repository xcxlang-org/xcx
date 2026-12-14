# XCX compiler documentation

This is the implementation reference for the compiler and runtime. For writing XCX programs, start with the [language syntax](../language/syntax.md).

| Area | What it covers |
|---|---|
| [Entry points](entry_points.md) | CLI argument boundaries, script execution and inspection modes. |
| [Frontend](frontend/README.md) | Source loading, tokens, parsing, includes and the AST. |
| [Semantic analysis](sema/README.md) | Scope, type checking, callable validation and module resolution. |
| [Bytecode compiler](compiler/README.md) | Script emission, register allocation and callable construction. |
| [HIR](hir/README.md) | Callable lowering, inlining and register layout. |
| [JIT](jit/README.md) | Native compilation, register analysis and the Cranelift ABI. |
| [Virtual machine](vm/README.md) | Values, bytecode, execution, ownership and halt propagation. |
| [Runtime](runtime/README.md) | Built-ins, network services, process lifecycle and SQLite. |
| [Mail implementation](runtime/runtime_mail.md) | Mail compilation, resource accounting, preparation and submission. |
| [Diagnostics](diagnostics/README.md) | Source diagnostics and execution failures. |
| [REPL](repl/README.md) | Session state, incremental compilation and terminal input. |
| [Offline deployment](frontend/deployment.md) | Source inspection, bundle planning and publication. |
