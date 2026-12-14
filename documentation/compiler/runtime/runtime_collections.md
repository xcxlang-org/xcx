# Collections, fibers and SQLite

## Collections

The interpreter and JIT share heap objects in `src/vm/object`. Their collection methods are in `src/runtime/builtin/array`, `map`, `set`, `table` and `json`. Boolean arrays use specialized byte storage. Maps maintain insertion order, and sets use ordered storage.

The `json.parse` path in `src/runtime/builtin/json/parse.rs` deserializes directly into `JsonVal`. If decoding the value fails, it retries with relaxed syntax. After decoding one value, it requires the remainder to contain only JSON whitespace. A decoding or trailing-input error raises R305. The thread-local cache stores successful small inputs. Cached containers are deep-cloned for callers so mutations do not alter later parses of the same input.

The bounded HTTP response decoder in `src/runtime/builtin/net/decode.rs` checks for the end of the input before accepting a JSON body.

## Fibers

`src/runtime/builtin/fiber/ops.rs` resumes a fiber's bytecode with saved locals and an instruction pointer. A yield suspends it, and `.next()` returns the yielded value. A return completes it and `.next()` returns the final result. `.run()` reports whether execution suspended or completed normally. When a recovery arm yields, the associated halt state stays with the suspended fiber. Resuming a completed fiber raises R306.

## SQLite

`src/vm/object/database_obj.rs` holds one lazily opened SQLite connection per database handle. A mutex serializes access to the connection. `src/runtime/builtin/db/connection.rs` validates options and creates the handle. `ddl.rs` handles schema synchronization and discovery. Synchronization attaches a SQL binding to the table.

Bound and unbound tables use the same table object. `src/runtime/builtin/table/select.rs` runs the predicate against local rows. For a bound table, `.where()` also binds the compiled predicate to a SQL expression and parameters using `src/vm/object/sql_filter.rs`. The filtered table retains that predicate for later operations such as `db.fetch()` and `.count()`. A missing or unbindable SQL predicate raises R414 for a bound table. A pending removal executes the bound SQL filter directly.

Read, write, transaction and parameter-binding code lives in `src/runtime/builtin/db`. Bound writes apply changes to local rows after SQLite accepts the statement. See the [database reference](../../language/database.md) for user-facing operations.

`parameters.rs` binds native arrays and JSON arrays. Each element must be a supported scalar or null. `read.rs` materializes typed table rows or returns a JSON array of row objects for `queryRaw`. Raw results represent SQL NULL as JSON null. Typed reads substitute the runtime default for the column type. `write.rs` raises R410 at execution if `db.save()` receives a table whose schema has no primary key.
