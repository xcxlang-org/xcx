# Database
XCX has native relational database support via the `database:` type and a set of built-in methods. Only **SQLite** is supported.

---

## Table of Contents

1. [Connection Declaration (`database:`)](#1-connection-declaration-database)
2. [Table Column Attributes](#2-table-column-attributes)
3. [Named Arguments](#3-named-arguments)
4. [Result Capture (`as`)](#4-result-capture-as)
5. [API Reference](#5-api-reference)
   - 5.1 [DDL](#51-ddl)
   - 5.2 [Write Operations](#52-write-operations)
   - 5.3 [Read Operations](#53-read-operations)
   - 5.4 [Delete Operations](#54-delete-operations)
   - 5.5 [Transactions](#55-transactions)
   - 5.6 [Other](#56-other)
6. [Type Mapping (XCX ↔ SQL)](#6-type-mapping-xcx--sql)
7. [Security Constraints](#7-security-constraints)
8. [Full Example](#8-full-example)

---

## 1. Connection Declaration (`database:`)

```xcx
database: app {
    engine  = "sqlite",
    path    = "app.db"
}
```

### Fields

| Field      | Type | Required | Default | Description                                      |
|------------|------|----------|---------|--------------------------------------------------|
| `engine`   | `s`  | yes      | —       | Database engine; only `"sqlite"` is supported.   |
| `path`     | `s`  | yes      | —       | Path to the `.db` file (relative to project root).|
| `timeout`  | `i`  | no       | `5000`  | Maximum wait for SQLite locks in milliseconds. `0` disables waiting. |
| `readonly` | `b`  | no       | `false` | Read-only mode.                                  |

### Behavior

- Connections open when a database operation first needs SQLite. `isOpen()` returns `false` before that operation. Closing an unopened connection leaves the file uncreated.
- On connection failure (e.g. missing permissions) `halt.error` is triggered automatically.
- SQLite creates the database file if it does not exist (unless `readonly = true`).
- Multiple simultaneous connections are allowed — each has its own name.

```xcx
database: main { engine = "sqlite", path = "main.db" }
database: logs { engine = "sqlite", path = "logs.db" }

yield main.sync(users);
yield logs.sync(events);
```

### I/O Model

All DB operations that touch disk or the driver are I/O operations:

| Context        | Behavior              |
|----------------|-----------------------|
| Inside a fiber | require `yield`       |
| Outside a fiber| block synchronously   |

This applies to **read** (`fetch`, `query`, `queryRaw`), **write** (`push`, `save`, `insert`, `exec`), **delete** (`remove`, `exec`), and **DDL** (`sync`, `drop`) operations.

Ordinary functions call these methods synchronously without `yield`.
Writing `yield` inside a `func` raises `S208`, including in an initializer
or return expression. Script-level database calls may use the explicit
`yield` spelling for synchronous execution.

**Exception — methods without `yield`.** Methods that only operate on transaction state or metadata do not require `yield` in any context:

- `db.has()`, `db.close()`, `db.isOpen()`
- `db.begin()`, `db.commit()`, `db.rollback()`

### SQL Parameter Lists

`queryRaw(sql, parameters)`, `query(schema, sql, parameters)` and
`exec(sql, parameters)` accept native XCX arrays or JSON array values.
Literal lists, variables and lists passed through helper fibers bind in
the same order. Elements may be strings, numbers, booleans or null; native
arrays may also contain `date` values. Boolean parameters bind as integer
0/1 and null binds as SQL NULL. Nested containers are not SQL scalars.

Omitting parameters and passing an empty `[]` both mean zero parameters.
An argument with a statically known non-array type is rejected during
checking. A JSON value whose root is not an array, or a nested container element,
raises catchable `R403` before executing SQL.

A parameter-count mismatch also raises `R403`. In a function, fiber or
HTTP handler, execution does not reach statements after the failed query.
A matching `on halt.error` arm may recover; an uncaught handler failure
returns HTTP 500.

```xcx
json: parameters <<< [7, "Alice"] >>>;
json: row = app.queryRaw("SELECT ? AS id, ? AS name", parameters).first();
app.exec("DELETE FROM sessions", []);
```

---

## 2. Table Column Attributes

These attributes extend the `table:` block declaration and are used by the database module.

### Attributes

| Attribute       | Description                                                        | SQL Equivalent      |
|-----------------|--------------------------------------------------------------------|---------------------|
| `@pk`           | Primary key. Can be combined with `@auto`.                        | `PRIMARY KEY`       |
| `@unique`       | Value must be unique within the column.                            | `UNIQUE`            |
| `@optional`     | Column may be `NULL` in SQL. XCX returns the type's default value on read. | `NULL`        |
| `@default(v)`   | Default column value in SQL.                                       | `DEFAULT v`         |
| `@fk(t.col)`    | Foreign key pointing to column `col` of table `t`.                | `REFERENCES t(col)` |

### Example

```xcx
table: users {
    columns = [
        id      :: i @auto @pk,
        name    :: s @unique,
        age     :: i,
        phone   :: s @optional,
        role    :: s @default("user")
    ]
    rows = [EMPTY]
}

table: posts {
    columns = [
        id      :: i @auto @pk,
        user_id :: i @fk(users.id),
        title   :: s,
        body    :: s @optional
    ]
    rows = [EMPTY]
}
```

### `@optional` Behavior

XCX has no `null` as a standalone declaration type. `@optional` columns in SQL may store `NULL`. Typed `fetch()` and schema-directed `query()` replace SQL NULL with the declared type's default:

| XCX Type | Value when SQL NULL |
|----------|---------------------|
| `i`      | `0`                 |
| `f`      | `0.0`               |
| `s`      | `""`                |
| `b`      | `false`             |
| `date`   | Unix epoch (0 ms)   |

> [!NOTE]
> `queryRaw()` preserves SQL NULL as JSON null. Extracting it with `.get()`
> or `.bind()` retains null identity: `.type()` is `"null"`, serialization
> produces `null`, and rebinding it as an SQL parameter produces SQL NULL.
> SQL integer zero remains an integer, and JSON `false` binds as integer
> zero. Use `queryRaw()` when SQL NULL must remain distinguishable from a
> typed column's default.

### Column Omission Rules for `add()` and `insert()`

| Column Attribute        | Can be omitted? | What goes into SQL             |
|-------------------------|-----------------|--------------------------------|
| `@auto`                 | yes (always)    | auto-generated value           |
| `@default(v)`           | yes             | value `v` from `DEFAULT`       |
| `@optional`             | yes             | `NULL`                         |
| `@optional @default(v)` | yes             | value `v` from `DEFAULT`       |
| no attributes           | **no**          | compile error                  |

> [!IMPORTANT]
> `@auto` columns can never be provided explicitly — neither positionally nor via named argument. Attempting to do so is a **compile error**.

---

## 3. Named Arguments

Named arguments allow passing values to `table.add()`, `table.insert()`, and `db.insert()` **by column name** rather than by position.

Named arguments work **only** for table insert operations. They do not apply to user-defined functions, fibers, or other built-in methods. Column names are statically known to the compiler from the `table:` schema.

### Syntax

```xcx
--- Positional
users.add("Alice", 25, "", "user");

--- Named
users.add(name = "Alice", age = 25, phone = "", role = "user");

--- With db.insert()
yield app.insert(users, name = "Alice", age = 25) as saved;
```

**Namespace separation.** The left side of `=` is always the column name. The right side is an expression from the local scope. These are two independent namespaces — no conflict:

```xcx
s: name = "Alice";
users.add(name = name, age = 25);
--- left "name"  = column users.name
--- right "name" = local variable
```

**Evaluation order.** Right-hand expressions are evaluated left to right in the order written:

```xcx
users.add(name = get_name(), age = get_age());
--- get_name() is called before get_age()
```

### Mixing Positional and Named

Positional and named arguments can be mixed. **Positional arguments must precede named arguments.**

```xcx
--- OK — positional before named
users.add("Alice", age = 25, role = "admin");

--- COMPILE ERROR — named before positional
users.add(name = "Alice", 25, "admin");
```

**Assignment rule.** Positional arguments are assigned to columns left-to-right in declaration order, **skipping `@auto`**, until they run out. Named arguments fill the remaining columns by name.

```xcx
--- "Alice" → name, rest named
users.add("Alice", age = 25, role = "admin");
--- phone omitted → NULL (@optional)

--- "Alice", 25 → name, age; role named, phone omitted
users.add("Alice", 25, role = "mod");
```

Positional arguments assign sequentially **without skipping**. Skipping a middle column is only possible via a named argument or by omitting it entirely (if optional):

```xcx
--- COMPILE ERROR — compiler assigns: name="Alice", age="" — type mismatch
--- there is no way to "skip" age positionally
users.add("Alice", "", "user");
```

Providing the same column both positionally and by name is a **compile error**:

```xcx
--- COMPILE ERROR — name provided twice
users.add("Alice", name = "Bob", age = 25);
```

### Compile-Time Rules

| Rule | Behavior |
|------|----------|
| `@auto` column provided | compile error |
| Unknown column name | compile error |
| Duplicate column name | compile error |
| Required column omitted | compile error |
| Named arg before positional arg | compile error |

Which columns can be omitted: see [Column Omission Rules](#column-omission-rules-for-add-and-insert).

```xcx
--- OK — role has @default("user"), phone is @optional
users.add(name = "Alice", age = 25);

--- COMPILE ERROR — age is required
users.add(name = "Alice");
```

---

## 4. Result Capture (`as`)

`as` is a general XCX mechanism for capturing the result of a block operation:

```xcx
--- HTTP request
net.request { method = "GET", url = "..." } as resp;

--- DB operations
yield app.insert(users, name = "Alice", age = 25) as saved;
yield app.exec("DELETE FROM users WHERE id = ?", [5]) as res;
```

### Write/Delete Result Object

Operations `db.insert()`, `db.save()`, `db.push()`, and `db.exec()` return an object with two fields:

| Field      | Type | Description                                                         |
|------------|------|---------------------------------------------------------------------|
| `affected` | `i`  | Number of rows changed / inserted by the operation                  |
| `insertId` | `i`  | ID of the last inserted record (`@auto @pk`); for a `save()` update, the ID of the conflicting row; `0` if no insert |

```xcx
yield app.insert(users, name = "Alice", age = 25) as saved;
>! "New user ID: " + s(saved.insertId);

yield app.exec("DELETE FROM users WHERE id = ?", [5]) as res;
>! "Deleted: " + s(res.affected);
```

Using `as` is optional — if the result is not needed it can be omitted:

```xcx
yield app.save(users);
```

### `affected` and `insertId` Semantics

| Operation                  | `affected`                      | `insertId`                        |
|----------------------------|---------------------------------|-----------------------------------|
| `insert()` — single row    | `1`                             | ID of inserted row                |
| `push()` — multiple rows   | number of inserted rows         | ID of last inserted row           |
| `save()` — upsert (insert) | `1`                             | ID of inserted row                |
| `save()` — upsert (update) | `1`                             | ID of the conflicting (`@pk`) row |
| `exec(DELETE ...)`         | number of deleted rows          | `0`                               |
| `exec(UPDATE ...)`         | number of updated rows          | `0`                               |

When `save()` writes multiple rows, `affected` counts all written rows and
`insertId` identifies the last one. For a key stored as text or real, the ID
is the SQLite rowid when accessible, or `0` when no rowid is accessible.

> [!NOTE]
> In functions and fibers, including HTTP handlers, an operation failure
> (constraint violation, no connection, `readonly`) raises `halt.error`.
> Execution does not reach the code using the `as` result; a matching
> `on halt.error` arm may recover the failure.
>
> SQL write failures also raise `halt.error` at the top level of a script.
> The active transaction, if any, is rolled back. No result is assigned and
> subsequent statements do not execute unless an enclosing recovery arm
> handles the failure. Connection and read failures follow the same error model.

---

## 5. API Reference

### 5.1 DDL

```xcx
--- Creates the SQL table if it does not exist (based on XCX table schema)
yield app.sync(users);

--- Drops the SQL table
yield app.drop(users);

--- Checks if table exists in the database (no data touched — no yield)
b: exists = app.has(users);
```

SQLite enforces declared `@fk` constraints on each connection. `sync()` creates
the references on new tables and raises `R406` when an existing table lacks a
declared reference. Migrate the existing SQLite schema before calling `sync()`.

### 5.2 Write Operations

```xcx
--- INSERT all rows from a local XCX table into SQL
yield app.push(users);

--- INSERT OR UPDATE (upsert) requires an @pk column
--- On @pk conflict the existing row is updated (INSERT ... ON CONFLICT DO UPDATE)
yield app.save(users);

--- INSERT a single row — positional or named
yield app.insert(users, "Alice", 25) as saved;
yield app.insert(users, name = "Alice", age = 25) as saved;
```

`db.save()` raises `halt.error` with code `R410` at runtime if the table has no `@pk` column. Constraint violations and connection failures also trigger `halt.error`.

After `sync()` binds an XCX table to SQLite, `table.insert()`, `table.save()` and
row updates publish the local row change after SQLite accepts the statement.
A rejected statement leaves the local rows unchanged.

### 5.3 Read Operations

```xcx
--- SELECT * — returns a native XCX table
table: all_users = yield app.fetch(users);

--- SELECT with XCX-style filter (compiles to SQL WHERE)
table: adults = yield app.fetch(users).where(age > 18);

--- SELECT with raw SQL — requires schema hint as first argument
table: result = yield app.query(users, "SELECT * FROM users WHERE age > ?", [18]);

--- Raw SQL without schema — always returns a JSON array
json: raw = yield app.queryRaw("SELECT COUNT(*) as n FROM users");
--- raw = [{"n": 42}]

--- Get the first row
json: row = yield app.queryRaw("SELECT COUNT(*) as n FROM users").first();
--- row = {"n": 42}
--- halt.error if result is empty
```

Typed results follow the SQL projection order. Result column names that match a
declared column use its XCX type. For example, a SQLite `INTEGER` returned for a
declared `b` column becomes an XCX boolean. `queryRaw()` still returns that cell
as a JSON number. If SQLite fails while producing rows, the read raises `R403`
and discards the partial result.

#### `.first()` on `queryRaw` Result

`.first()` returns the first element of the JSON array as a single `json` object. It triggers `halt.error` if the query returned no rows. Typical use is for aggregate queries (`COUNT`, `SUM`, `MAX`) and lookups that return at most one row.

```xcx
json: row = yield app.queryRaw("SELECT COUNT(*) as n FROM users").first();
i: total; row.bind("n", total);
>! "Users: " + s(total);
```

If you are not certain the result will be non-empty, check the size before using `.first()`:

```xcx
json: results = yield app.queryRaw("SELECT * FROM users WHERE age > ?", [100]);
if (results.size() > 0) then
    json: row = results.get(0);
end
```

#### Supported Operators in `.where()`

The `.where()` filter compiles to a SQL `WHERE` clause. A limited subset of XCX expressions is supported:

| Category      | Supported                        |
|---------------|----------------------------------|
| Comparisons   | `==`, `!=`, `<`, `<=`, `>`, `>=` |
| Logical       | `AND`, `OR`, `NOT`               |
| Operands      | columns, scalar literals, captured scalar variables |
| Grouping      | nested comparisons and logical expressions |

SQLite-backed filters accept the subset above. A string method on a typed
column in a shorthand predicate for an explicit SQLite query is a compile
error. Unsupported predicates that reach SQLite-backed execution raise
`R414` before the filter runs.

```xcx
--- OK
table: r = yield app.fetch(users).where(age > 18 AND role == "admin");

--- Unsupported SQLite predicate
table: r = yield app.fetch(users).where(name.lower() == "alice");
```

Chaining `.where()` joins conditions with `AND`:

```xcx
table: r = yield app.fetch(users)
    .where(age > 18)
    .where(role == "admin");
--- SQL equivalent: WHERE age > 18 AND role = 'admin'
```

#### `db.fetch()` and Local `rows`

`db.fetch()` reads only data from the SQL database — local `rows` declared in the `table:` block are ignored. The local table definition serves only as a schema hint.

```xcx
table: users {
    columns = [ id :: i @auto @pk, name :: s ]
    rows = [ ("Alice") ]   --- these rows do NOT go into fetch
}

yield app.sync(users);

--- Returns only rows stored in app.db
table: all = yield app.fetch(users);
```

To insert local `rows` into the database, use `db.push(users)` before `db.fetch()`.

### 5.4 Delete Operations

```xcx
--- DELETE with filter — .where() is required (D401)
yield app.remove(users).where(age < 18);

--- Delete all rows
yield app.truncate(users);

--- Raw DELETE with parameters
yield app.exec("DELETE FROM users WHERE id = ?", [5]) as res;
```

> [!IMPORTANT]
> **`db.remove()` without `.where()` is a compile error (D401).** To delete all rows, use `db.truncate(users)` explicitly.
> The entire predicate must be valid for SQLite. An unsupported predicate raises
> `R414` before any rows are deleted.

### 5.5 Transactions

```xcx
app.begin();
yield app.save(users);
yield app.save(posts);
app.commit();
```

> [!NOTE]
> If any operation inside the transaction triggers `halt.error`, the transaction is **automatically rolled back** before the frame is aborted. The connection returns to the state before `begin()`.

`rollback()` is for explicitly cancelling a transaction in conditional logic before an error occurs:

```xcx
app.begin();
b: valid = validate_users(users);
if (NOT valid) then
    app.rollback();
end
yield app.save(users);
app.commit();
```

### 5.6 Other

```xcx
app.close();
b: alive = app.isOpen();
```

---

## 6. Type Mapping (XCX ↔ SQL)

| XCX Type | SQL Type (SQLite)              |
|----------|--------------------------------|
| `i`      | `INTEGER`                      |
| `f`      | `REAL`                         |
| `s`      | `TEXT`                         |
| `b`      | `INTEGER` (0 / 1)              |
| `date`   | UTC `TEXT` (`YYYY-MM-DD HH:mm:ss.SSS`) |

Date parameters preserve their instant and millisecond precision in raw
SQL writes and native table writes. Typed `fetch()` and `query()` restore
`date` values using the declared column schema. Reads also accept UTC SQL
date/time text without fractional seconds, date-only text, and RFC3339
timestamps with offsets. Invalid date text raises `R403`. `queryRaw()`
returns the stored text because it has no declared column schema.

---

## 7. Security Constraints

| Constraint                          | Behavior                                                   |
|-------------------------------------|------------------------------------------------------------|
| Path containing `..`                | `halt.fatal` — path traversal                              |
| Absolute path                       | `halt.fatal`                                               |
| Raw SQL with unvalidated input      | Developer is responsible for sanitization — use `?` params |
| `readonly = true` + DML operation   | `halt.error`                                               |
| `save()` on table without `@pk`     | `halt.error` at runtime (R410)                               |
| `remove()` without `.where()`       | compile error (D401)                                       |

Always use prepared statements with `?`:

```xcx
--- WRONG
app.exec("DELETE FROM users WHERE name = '" + name + "'");

--- CORRECT
app.exec("DELETE FROM users WHERE name = ?", [name]);
```

---

## 8. Full Example

```xcx
database: app {
    engine = "sqlite",
    path   = "data.db"
}

table: users {
    columns = [
        id    :: i @auto @pk,
        name  :: s @unique,
        email :: s @unique,
        age   :: i,
        phone :: s @optional
    ]
    rows = [EMPTY]
}

yield app.sync(users);

fiber handle_get_users(json: req -> json) {
    table: all = yield app.fetch(users);
    yield net.respond(200, all.toJson());
    return <<< {} >>>;
}

fiber handle_create_user(json: req -> json) {
    json: body;
    req.bind("body", body);

    s: name;  body.bind("name", name);
    s: email; body.bind("email", email);
    i: age;   body.bind("age", age);

    --- Named arguments — readable and order-independent
    yield app.insert(users, name = name, email = email, age = age) as saved;

    json: resp <<< {"ok": true, "id": 0} >>>;
    resp.set("id", saved.insertId);
    yield net.respond(201, resp);
    return <<< {} >>>;
}

serve: api {
    port   = 8080,
    routes = [
        "GET  /users" :: handle_get_users,
        "POST /users" :: handle_create_user
    ]
}
```
