# Expression checks

`src/sema/check/check_expr.rs` dispatches validation by expression form. Operator compatibility is checked in `check_expr_op.rs`, which distinguishes string concatenation with `+`, integer concatenation with `++`, numeric operations and collection operators. Literal checks validate collection element types and row shape.

`check_expr_member.rs` checks member access. Nested JSON values can be read with expressions such as `req.query.page`. `check_expr_methods.rs` checks calls with arguments based on the receiver type, and `check_module_call.rs` checks calls to built-in modules.

`check_query.rs` and `check_table.rs` validate SQL operation arguments, table schemas, named columns and query predicates. Database operations that perform I/O require `yield` inside fibers. See [database operations](../../language/database.md) for the public API.
