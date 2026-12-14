# VM heap objects

`src/vm/object` owns the structures addressed by pointer-tagged VM values.

| Object | Storage or responsibility |
|---|---|
| `StringObj` | Bytes and optional cached hash. |
| `ArrayObj`, `BoolArrayObj` | General VM values or specialized byte storage for booleans. |
| `MapObj`, `SetObj` | Ordered key-value entries and ordered set membership. |
| `FiberObj` | Callable index, instruction pointer, suspended locals, completion status and saved halt state. |
| `JsonObj`, `JsonVal` | JSON tree and versioned serialized representation. |
| `TableObj`, `RowObj` | Columns and row values, with row references to a table and index. |
| `DatabaseObj` | A lazy SQLite connection and the registered table bindings. |
| `MailObj` | Mail declaration identity and configuration. |

JSON parse-cache entries and returned mutable trees are separated by a deep clone. `src/vm/utils/json.rs` converts between runtime values and JSON nodes. Tables can carry a `SqlBinding` and a filter with bound parameters. See [collections and databases](../runtime/runtime_collections.md) for execution behaviour.

A request's global snapshot uses `src/vm/core/request_snapshot.rs` to clone request-local state. VM-wide services live on the VM rather than in the snapshot.
