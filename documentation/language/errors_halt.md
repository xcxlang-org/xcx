# Error Handling and the Halt Instruction

XCX uses a structured `halt` system to manage runtime errors and semantic (compiler) errors detected during compilation.

## Halt Levels

| Level          | Behavior | Use Case |
|----------------|----------|----------|
| `halt.alert`   | Prints a warning to stderr; continues execution. | Auxiliary logging, non-critical alerts. |
| `halt.error`   | Prints an error to stderr; unwinds calls to a matching recovery arm. Without an arm, the script stops with exit code `1`. | Recoverable business/logical errors. |
| `halt.fatal`   | Terminates the virtual machine with an error code. Under `serve:`, a fatal raised while serving a request surfaces at the request boundary: the message is printed and the server keeps running (see the `on halt.fatal` rules below). The exit code is `1` by default; `@code N` overrides it (see below). | Security violations, data corruption, critical inconsistencies. |

---

## Recovering from Halts: `on halt.level` Arms

A fiber can carry recovery arms at the **tail of its body** (after the
last statement, before the closing `}`). When a `halt` is raised anywhere
in the call tree under that fiber — in its own body, in a function it
calls, or deeper — the first fiber up the call chain that has a matching
arm catches it and runs the arm's body.

```xcx
fiber create_user(json: req -> json) {
    json: body; req.bind("body", body);
    s: name; body.bind("name", name);

    yield app.insert(users, name = name);
    yield net.respond(201, <<< {"ok": true} >>>);
    return <<< {} >>>;

on halt.error as e;
    >! "insert failed: " + e;
    yield net.respond(409, <<< {"error": "user already exists"} >>>);
end
}
```

### Rules

- **Syntax:** `on halt.error;` / `on halt.error as e;` /
  `on halt.fatal;` — each arm is its own block closed by `end`, with no
  trailing `;` ([S112]). Arms come strictly after the fiber body;
  each level may appear at most once (duplicate is a compile error).
- **`on halt.alert` does not exist** — `halt.alert` never aborts
  execution, so there is nothing to recover from (compile error).
- **Payload binding:** `as e` declares a fresh string `e` holding the
  halt's message (the string form of the expression after `>!`), visible
  in that arm only. The bare form discards the payload.
- **Stop rule:** an arm that runs to its end RECOVERS the halt — for
  `on halt.error` execution continues normally (the fiber finishes; in an
  HTTP handler that means the arm's own `net.respond` is the client's
  answer instead of a `500`). Calling `halt.error` inside the arm
  re-raises — the halt propagates onward from that fiber.
- **`on halt.fatal` cannot swallow the halt:** the arm runs (cleanup,
  logging) and the process terminates afterwards with the halt's message.
  The exception is the `serve:` request boundary: a fatal raised while
  serving a request (in a hook or a handler) surfaces there — the message
  is printed, the request is answered with the automatic `500`, and the
  server keeps serving; the arm runs first, exactly as in a script.
  `return` is not allowed inside any arm — the arm's terminator is
  implicit and always applies.
- **Uncaught halts** behave exactly as without arms: an HTTP handler ends
  with the automatic `500` (at every halt level — `halt.fatal` included:
  one request can never kill the server), a script terminates.
  An uncaught `halt.error` leaving a manually resumed fiber without a
  matching recovery arm also fails the script with a nonzero exit code.
  Recovery arms that finish normally clear the failure, even if the arm
  suspends and resumes first. An explicit re-raise from an arm propagates
  without adding a new error tally; it retains any existing builtin tally.
- Arms never run for halts raised outside the fiber's call tree.

Ordinary function calls do not recover an error implicitly. If a callee
raises `halt.error`, its callers stop executing until a matching recovery
arm is reached. The failed call supplies no default return value, and an
assignment waiting for that result does not complete. This applies to
explicit halts and built-in runtime failures.

### Which failures can be caught

Runtime errors listed in the registry below (array bounds,
missing map keys, invalid string operations, JSON path errors, database
errors, division by zero, the recursion limit, and so on) raises
`halt.error` internally and can be caught by an `on halt.error` arm
exactly like a user-raised halt — the arm's `as e` binding receives the
failure's message. A caught failure does not fail the process: the run
continues and exits normally. An uncaught failure prints the message and
terminates the script with a nonzero exit code.

R442 is a warning alert rather than a recoverable error: `input.key()`
outside raw mode returns an empty string and execution continues.

---

## Exit Code Modifier: `@code`

A `halt.fatal` terminates the script with exit code `1`. The `@code`
modifier chooses the code from any int expression, so callers (shell
scripts, CI pipelines, other programs) can tell failure classes apart
without parsing stderr:

```xcx
if (NOT store.exists("config.json")) then
    halt.fatal @code 2 >! "missing config.json";
end
if (NOT has_network) then
    halt.fatal @code 3 >! "network unreachable";
end
i: severity = lookup_failure_class(err);
halt.fatal @code severity >! "run failed";
```

Rules:

- **Syntax:** `halt.fatal @code <expr>;` or
  `halt.fatal @code <expr> >! "message";`. The expression is any
  expression that evaluates to an `i`; the message operator `>!` becomes
  optional when `@code` is present (the halt message is then an empty
  string, which is what an `on halt.fatal as e` binding receives).
- **Static typing:** the expression is type-checked at compile time; a
  non-int expression is a compile error ([S103]).
- **Value semantics:** every explicit code must be between `1` and `255`,
  giving the same nonzero status on supported Windows and Unix systems.
  Validation occurs before narrowing the integer to an OS exit code.
- **Literal guard:** an integer *literal* outside `1`–`255` is rejected
  at compile time ([S117]) — a constant outside the portable range is
  almost always a mistake. Computed values outside the same range produce
  an `Invalid halt exit code` diagnostic and terminate with code `1`.
  Fatal cleanup still runs; invalid codes never wrap or signal success.
- **Default unchanged:** `halt.fatal` without `@code` exits `1`, exactly
  as before.
- **Recovery arms:** an `on halt.fatal` arm still runs for cleanup; the
  process then terminates with the code. The arm cannot change it.
- **`serve:` request boundary:** a fatal raised while serving a request
  never terminates the process, so `@code` plays no role there; the
  request is answered with the automatic `500` and the server keeps
  serving. `@code` applies to script termination.
- **Fatal only:** `@code` exists on `halt.fatal`; `halt.error` and
  `halt.alert` do not take it ([S118]).

---

## XCX Error Codes Registry

### Semantic Errors (Semantic / Compiler) — Block Compilation
*   **S101** – Undefined variable
*   **S102** – Redefined variable (declared multiple times in the same scope)
*   **S103** – Type mismatch (on assignment or operation)
*   **S104** – Invalid binary operation for the given type
*   **S105** – Const reassignment (attempt to assign a new value to a constant)
*   **S106** – Break outside loop (the `break` keyword used outside a loop context)
*   **S107** – Continue outside loop (the `continue` keyword used outside a loop context)
*   **S108** – Index access not supported (bracket indexing used on a type that does not support `[]`)
*   **S109** – Property not found on type (accessing a field that does not exist on the value)
*   **S110** – Method not found on type (calling a method missing from the type's method table)
*   **S111** – Incorrect number of arguments (call does not match the function/method signature)
*   **S112** – Block keywords take no semicolon (a `;` written after `then`/`do`/`else`/`end` or after the closing `}` of a definition or `{ }`-shaped declaration)
*   **S113** – Match without a definite value (a variable initialized from `match` needs an `else` arm or an unguarded alias arm)
*   **S114** – Reserved cast name (a function definition using the name `i`, `f`, `s` or `b`, reserved by the type casts)
*   **S115** – Nested definition (a `func`/`fiber` declared inside another `func`/`fiber` body — declare definitions at the top level of a file)
*   **S116** – Invalid date literal (a `date("...")` literal that does not match `YYYY-MM-DD` or the given format)
*   **S117** – Halt code out of range (a `@code` integer literal outside `1`–`255`)
*   **S118** – `@code` on a non-fatal halt (the modifier exists only on `halt.fatal`)
*   **S119** – Function complexity limit exceeded (too many simultaneously live local values and intermediate results; split the function or reduce simultaneous values)
*   **S208** – Yield used outside a fiber, except for supported script-level database calls
*   **S209** – Invalid yield form for the fiber: a bare `yield;` in a typed fiber, or an ordinary value-yield in a void fiber
*   **S210** – A typed fiber uses bare `return;` or can reach the end of its body without returning a value
*   **S211–S212** – Iterating a void fiber or calling `.run()` on a typed fiber
*   **S401** – Code after `serve:` (a statement trailing a `serve:` declaration is dead code — `serve:` must be the terminal statement)

### Runtime Errors (Runtime) — Raise `halt.error` or `halt.fatal`
*   **R103** – Input type mismatch (type mismatch on stream input, e.g., expected int, got string)
*   **R303** – Index out of bounds (array or string bounds exceeded)
*   **R305** – Invalid JSON syntax (malformed JSON data passed to parser — raises recoverable `halt.error`)
*   **R306** – Invalid push or finished fiber (attempt to call `.next()` on a fiber that has already finished)
*   **R307** – Empty replace pattern (attempt to call `.replace()` on a string with an empty search query)
*   **R308** – Method call on an unsupported value. For JSON, `.keys()` requires an object, while `.size()`, `.count()` and `.len()` accept objects and arrays.
*   **R401** – DB table or connection error (SQLite) (missing table or error opening database file)
*   **R403** – DB query compiler/execution error (SQL syntax error or query execution failure)
*   **R404** – JSON path not found for `.bind()`, or DB delete error (record deletion failure, or JSON path not found in structure)
*   **R405** – Sync argument error (expected Table object on `db.sync` call)
*   **R406** – Sync failed (error creating database SQL table)
*   **R407** – Method argument error (expected table name or Table object on DDL call)
*   **R408** – Drop table failed (failed to drop table from database)
*   **R409** – Insert argument error (the first parameter of insert must be a Table)
*   **R410** – Save requires primary key (attempt to save/upsert on a SQL table without a defined `@pk`)
*   **R411** – Invalid date string (a computed date string does not match the expected format; invalid literals are caught at compile time as [S116])
*   **R412** – Hash failure (`crypto.hash` received an unknown algorithm or input it cannot process)
*   **R413** – `db.has` failed (the existence check could not be executed against the database)
*   **R414** – Invalid SQLite filter or failed removal (a required SQL predicate is missing or unsupported, or the `DELETE` behind `remove()` could not be executed)
*   **R440** – Terminal mode error (failed to enable raw mode or restore normal mode)
*   **R441** – Cursor out of bounds (`x` or `y` cursor coordinate outside `0..=32767`, or terminal positioning failure; physical window dimensions are not checked)
*   **R442** – Input outside raw mode (`input.key()`, including its `@wait` form, prints a warning alert and returns `""`; execution continues)
*   **R443** – Failed to read input (hardware/stream error when reading input)
*   **R501** – Invalid method kind index (invalid header for dynamic method call)
*   **R502** – Method dispatch aborted (a method call aborted without a result — internal VM error, report it with the source file)

### Database Static Errors (Database Static)
*   **S301** – Parameter and column clash (parameter name conflicts with a column name in a table's `where` expression)
*   **S302** – DB Columns count mismatch (column count mismatch when inserting structures)
*   **D401** – Remove without where clause (attempt to perform `db.remove()` / `table.remove()` without a filtering clause)

---

## Diagnostic Usage Examples

```xcx
--- Typical bounds check
if (divisor == 0) then
    halt.error >! "Division by zero!";
    return 0;
end
```


## Semantic and Runtime Panics

Certain invalid operations terminate through the halt system:

- **Division by zero** (arithmetic) — `halt.error`, catchable.
- **JSON Parse Failure**: Invalid string in `json.parse()` raises catchable `halt.error`.
- **Rejected file paths** raise `halt.fatal`. An `on halt.fatal` arm can run for cleanup. See [file path rules](library_modules.md#store-file-io) for `store` and [fatal exit codes](#exit-code-modifier-code) for termination behavior.
- **Recursion Depth**: Exceeding 800 active call frames after inlining raises `halt.error`. See [Recursion](functions_fibers.md#recursion) for how inlining affects this limit.


## Offline Error Reference Tool (`xcx doc`)

XCX includes Explainer in `lib/explainer/`. Run `xcx doc <CODE>` to read a diagnostic explanation and example, or `xcx doc list` to list the registered codes.

### Usage

```sh
# Lookup a specific error code's explanation and example
xcx doc S103
xcx doc R305

# List all registered compile-time and runtime error codes
xcx doc list
```

