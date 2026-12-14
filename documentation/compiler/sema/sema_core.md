# Semantic analysis and symbol resolution

`src/sema/check/checker.rs` owns the semantic pass. It registers cast signatures and scans declarations before checking statements. Function and fiber signatures are available for forward references. Module resolution in `src/sema/resolve_modules` resolves contextual mail syntax before checking the program.

The checker tracks the current callable, loop depth, fiber return type and halt-arm context. It validates top-level server placement and distinguishes statement context from expression context where an operation, such as database I/O, has different rules. See [statement checks](sema_stmt.md) and [expression checks](sema_expr.md).

`src/sema/symbol/symbol_table.rs` stores scope stacks and optional parent scopes. Each symbol has a type and mutability. Declarations check for redefinition and assignment checks enforce constness. Query predicates provide table columns through a separate scope and reject ambiguous column and variable names.
