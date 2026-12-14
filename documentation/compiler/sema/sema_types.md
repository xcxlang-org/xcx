# Semantic types and compatibility

`src/sema/types/ty.rs` defines the types used by the AST and checker. Besides scalars and collections, it represents fibers, database connections, pending database operations and mail handles. Table types include their column schemas.

`src/sema/types/compat.rs` implements assignment and argument compatibility. Equal types and `Unknown` are accepted. Mail handles require their own type once the other operand is known. JSON can participate in dynamic conversions with other supported types, with operations checked at runtime when needed.

Array and map compatibility recurses through element types. Set compatibility uses the element domain. A typed fiber compares its payload type and a void fiber is compatible with another void fiber. A nonempty table schema is compared column by column. Numeric compatibility is defined in `src/sema/types/primitive.rs`.
