# Expressions and calls

`src/compiler/compile_expr` emits AST expressions. `leaf.rs` loads constants and names. `binary.rs` and `unary.rs` emit arithmetic, comparisons and short-circuit branches. `collection.rs` handles collection literals and `control.rs` handles lambdas and yield expressions.

`call.rs` emits ordinary calls, methods and built-ins. An ordinary call uses a contiguous argument window. `access.rs` owns member emission shared by the AST and HIR paths. A JSON field such as `query` uses member lookup. A call such as `db.query(...)` uses method dispatch.

`captures.rs` discovers values captured by AST lambdas. For query predicates, `compile_query.rs` supports both AST and HIR lowering. The callable evaluates the expression against in-memory rows. When the expression can be represented as SQL, its chunk also stores a predicate tree with columns, literals and capture indices. The runtime quotes column identifiers and binds literals and captures as parameters for [SQLite-backed tables](../runtime/runtime_collections.md#sqlite).
