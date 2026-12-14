# Migrate from XCX 4.4.1 to 5.0a

Use this guide to update an XCX 4.4.1 project for 5.0a.

Back up the project and its writable data, including SQLite databases. Run
the application with 4.4.1 to record its expected output, exit codes and
HTTP responses. Use the 5.0a binary as `xcx` in the following commands.

```powershell
xcx_4.4.1 --version
xcx --version
xcx_4.4.1 src/main.xcx
xcx --check src/main.xcx
xcx src/main.xcx
```

## Migration tools

- Get the block semicolon scripts from the XCX 5.0a source tree. Use the
  [PowerShell script](../tools/migrate_block_semicolons/migrate_block_semicolons.ps1)
  on Windows or the [POSIX script](../tools/migrate_block_semicolons/migrate_block_semicolons.sh)
  on Linux, macOS or FreeBSD.
- `xcx --check <file>` parses, checks and compiles a file without running it.
- `xcx --no-jit <file>` runs through the interpreter. Use it to compare
  behavior with the default 5.0a execution mode.
- `xcx doc <CODE>` explains a diagnostic code, and `xcx doc list` lists the
  available codes. See the [offline error reference](tooling/doc_manual.md).

## 1. Block semicolons (`S112`)

Decorative semicolons after `then`, `do`, `else`, `end`, and after the closing `}` of definitions and block declarations are no longer accepted. Ordinary statement semicolons inside blocks, after assignments, `return`, `yield`, standalone calls, `<<< ... >>>`, and expressions such as `mailer.send { ... };` remain required.

**4.4.1 source**

```xcx
func greet(s: name) {
    if (name != "") then;
        >! "Hello, " + name;
    else;
        >! "Hello";
    end;
};
```

**5.0a source**

```xcx
func greet(s: name) {
    if (name != "") then
        >! "Hello, " + name;
    else
        >! "Hello";
    end
}
```

Run the following commands from the XCX source checkout, passing the path to
your project. The first command previews the changes. Review the reported
lines before running the apply command. The scripts preserve strings and
comments and flag spaced or ambiguous cases for manual review.

**Windows**

```powershell
powershell -NoProfile -File tools/migrate_block_semicolons/migrate_block_semicolons.ps1 -Roots path/to/project
powershell -NoProfile -File tools/migrate_block_semicolons/migrate_block_semicolons.ps1 -Roots path/to/project -Apply
```

**Linux, macOS and FreeBSD** (use project paths and filenames without whitespace)

```sh
sh tools/migrate_block_semicolons/migrate_block_semicolons.sh /path/to/project
sh tools/migrate_block_semicolons/migrate_block_semicolons.sh --apply /path/to/project
```

Run `xcx --check` on every entry point after conversion. See [Syntax basics](language/syntax.md).

## 2. Functions, definitions, and compiler checks

- **Reserved cast names (`S114`)**: Functions named `i`, `f`, `s`, or `b` are rejected because those names are reserved for type casts. Rename any such functions.
- **No nested definitions (`S115`)**: `func` and `fiber` definitions inside another `func` or `fiber` body fail compilation. Move them to file level (or top-level control-flow blocks) and pass required values as arguments.
- **Strict parameter and argument checking (`S102`, `S103`)**: Function and fiber parameters require `type: name` with unique names. Function calls enforce declared parameter types in both standalone statements and expressions.
- **No `yield` in functions (`S208`)**: Remove `yield` from inside `func` bodies (including database calls, which execute synchronously in functions).
- **Comments and compilation limits.** Use XCX comments and fix syntax
  errors in each included file. If `S119` reports that a callable exceeds
  the 256-register frame budget, split the callable or reduce the number
  of locals and temporaries it needs. Statement and expression parsing
  share a limit of 128 nesting levels.

## 3. Fibers and iteration

- **`for` over a fiber excludes `return`.** `for val in f do` delivers only values produced by `yield`, matching `yield from`. Direct `.next()` calls still receive the final `return` value. If a loop depended on the `return` value as its last item, emit it with `yield` before returning. If you advance a fiber manually, check `.isDone()` after `.next()` to distinguish a yielded item from the final value.
- **No bare `yield;` in typed fibers (`S209`)**: Typed fibers (`fiber name(... -> T)`) must use `yield expr;`. Use a void fiber with `.run()` to suspend without yielding a value.
- **Exhaustive returns (`S210`).** Both releases require a return value
  from a typed fiber. In 5.0a, the compiler checks normal completion paths
  and accepts a final `if` or `match` when each possible branch returns.

```xcx
fiber pick(b: flag -> i) {
    if (flag) then
        return 1;
    else
        return 2;
    end
}
```

See [Functions and fibers](language/functions_fibers.md).

## 4. Short-circuit logical operators

`AND` (`&&`) and `OR` (`||`) now short-circuit. The right operand is evaluated only when needed to determine the result.

Move any required side effects out of the right operand so they execute before the condition:

```xcx
--- Before (4.4.1): save_state() always ran
if (is_ready AND save_state()) then
    >! "done";
end

--- After (5.0a): evaluate before the condition if always required
b: saved = save_state();
if (is_ready AND saved) then
    >! "done";
end
```

Guard conditions such as `if (arr.size() > 0 AND arr.get(0) == 5) then` are now safe. See [Operators](language/operators.md).

## 5. Error propagation and recovery (`halt.error`)

Unhandled `halt.error` (including built-in runtime failures) propagates through function calls and manually resumed fibers and terminates scripts with exit code `1`, instead of resuming with a default result.

| Operation | 4.4.1 behavior | 5.0a behavior and migration |
|---|---|---|
| `json.parse()` | Raised a fatal error when value decoding failed. Accepted a complete value followed by extra text. | Invalid JSON, trailing non-whitespace text and extra JSON values raise recoverable `R305` |
| `store.read()` | Could return a fallback on an ordinary read failure | Handle ordinary failures as `halt.error`. Path violations remain `halt.fatal`. |
| Empty `.pop()` / `random.choice` | Returned `false` | Raises `halt.error`. Check `.size() > 0` or `.isEmpty()` when emptiness is expected. |
| `crypto.hash()` | Returned `false` on unknown algorithm or invalid Base64 | Raises `R412` |
| SQLite `fetch`, `query`, `queryRaw`, `has`, filtered `remove` | Could signal failure without propagating it as a halt | Handle failed SQL reads, existence checks and filtered deletions with `on halt.error` (`R403`, `R413`, `R414`) |
| `date()` | Invalid literals produced Unix epoch (`1970-01-01`) | Correct invalid literals for `S116`. Handle invalid computed date strings as `R411`. |

Add `on halt.error` to a fiber to recover from expected failures. Use
`on halt.fatal` for cleanup before the fatal reaches the script or HTTP
request boundary. End an arm with `end`.

```xcx
fiber load_config(s: raw) {
    json: cfg = json.parse(raw);
    >! cfg.toStr();
on halt.error as err;
    >! "Invalid configuration: " + err;
end
}

fiber: loader = load_config("[1] trailing");
loader.run();
```

See [Error handling](language/errors_halt.md) and [SQLite](language/database.md).

## 6. JSON, maps, SQLite, dates, and `mathlib`

- **`json.set()` return value**: `.set(path, val)` now returns the mutated `json` receiver instead of `b`. Call `.set()` as a standalone statement when you only need the mutation, and update any code branching on or returning the old boolean result.
- **JSON `null` and SQL `NULL`.** Extracted JSON null and SQL NULL returned
  by `queryRaw()` preserve null identity. Use `.exists(path)` to check
  presence and `.type()` to distinguish a stored null. Typed SQLite reads
  still substitute the column type's default for NULL. Missing `.bind()`
  paths raise `R404`. `.keys()` accepts JSON objects, and `.size()` accepts
  objects and arrays. Unsupported receivers raise `R308`.
- **Literal map keys**: Map keys containing `.`, `[`, or leading `/` are stored and matched verbatim in `get`, `set`, `insert`, and `contains`. Use `json` for nested path access (`.inject(path, ...)` keeps its explicit path argument).
- **`db.save()` `insertId`**: On primary-key conflict updates, `saved.insertId` now returns the ID of the updated row instead of `0`.
- **Raw SQL parameters.** `queryRaw()` accepts JSON arrays held in variables
  and native boolean arrays. If you rewrote queries to keep parameters in
  inline literals, you can now pass the array you built in the program.
  An empty parameter array also works for a statement without placeholders.
- **Mixed numeric comparisons**: Mixed `int`/`float` comparisons use exact numeric values for all six comparison operators without rounding integers above `2^53` to float.
- **Dates**: Date arithmetic uses local calendar days across DST transitions, and SQL date writes preserve millisecond UTC precision.
- **`mathlib` (`mathlib@5.0.0`)**: `INF` is positive infinity and `INT_MIN`/`INT_MAX` are signed 64-bit bounds (replacing the finite sentinel and 32-bit limits). `abs_i`, `gcd`, `reverse_int`, and `catalan` raise `halt.error` on unrepresentable results, and root, trigonometric, and hyperbolic functions reject invalid or nonfinite inputs.

See [Collections](language/collections.md), [JSON and HTTP](language/json_http.md#json), and [Math library](language/mathlib.md).

## 7. HTTP server (`serve:`) and client (`net.*`)

### Server (`serve:`)

- **Isolated per-request state**: Every matched request runs against a fresh snapshot of initial globals and mutable collections, even with `workers = 1` (hooks and their handler share one request session). Move persistent state to SQLite (`database:`) or files (`store.*`).
- **No default CORS headers**: XCX no longer adds wildcard CORS headers or default allowed methods/headers. Configure explicit CORS headers in `net.respond(...)` and register an `OPTIONS` handler when browser cross-origin access is needed.
- **Body validation and limits**: Matched routes with `Content-Type` containing `application/json` and an invalid non-empty body return `400` before middleware and handlers run. Bodies exceeding `max_body` return `413`. Bounded queues return `503` with `Retry-After: 1` under overload. Failed listener binding raises `halt.fatal` (exit code `1`).
- **Typed handler returns.** Use `yield net.respond(...)` to send the HTTP
  response. Every normal completion path also requires a JSON return value
  (`S210`). Use `return <<< {} >>>;` if the path needs no meaningful result.

### Outbound client (`net.*`)

- **Error and timeout handling**: Check `resp.ok` and `resp.status` before accessing `resp.body`. Transport failures, timeouts, truncated response bodies, and exhausted workspace or concurrency limits return `status = 0`, `ok = false`, and `error`. A single `timeout` (default `5000` ms) covers redirects (up to 5 hops) and the final response body.
- **Redirects and security**: Followed redirects drop the request body and strip `Authorization`, `Cookie`, and `Proxy-Authorization` headers, even on the same origin. Redirects to `file://` raise `halt.fatal`.
- **Body encoding and size limits**: Invalid UTF-8 in `text` is replaced with the Unicode replacement character; responses over 50 MiB after decompression return `status = 413` and `ok = false`; outbound bodies over 50 MiB are rejected before connecting. Use `net.request { ..., binary = true }` to preserve raw response bytes.

See [JSON and HTTP](language/json_http.md).

## 8. PAX projects and CLI arguments

- **`project.pax` replaced by `project.toml`**: Migrate each `project.pax` manifest to TOML format:

  ```toml
  [package]
  name = "my_app"
  version = "1.0.0"
  main = "src/main.xcx"
  files = ["src/main.xcx"]

  [dependencies]
  mathlib = "5.0.0"
  ```

  Transfer each dependency requirement into `[dependencies]`. In a project
  with dependencies, run `xcx pax install` to resolve them and review the
  resulting `pax.lock` with SHA-256 digests. Verify the entry point with
  `xcx pax run` and run the project's tests with `xcx pax test`.
  Publishers attach the ZIP made by `xcx pax pack` to a matching GitHub
  Release and register it with `xcx pax publish`. See the
  [PAX manual](tooling/pax_manual.md) for registry setup.
- **PAX and `doc` exit codes**: Update shell scripts that inspect exit codes. PAX uses `0` (success), `1` (unclassified/I/O), `2` (usage/manifest/auth), `3` (registry/network), `4` (integrity), `5` (project run/test failure), and `6` (not found). `xcx doc` uses `2` for usage errors and `6` for unknown codes.
- **PAX help in scripts**: Running `xcx pax` in an interactive terminal opens the interactive menu; use `xcx pax -h` or `xcx pax --help` to print the command list (redirected runs print the command list automatically).
- **Passing script flags**: `env.args()` excludes runner options. If a script expects arguments that match XCX flags (such as `--version`), pass `--` before the script arguments:

  ```sh
  xcx src/main.xcx -- --version
  ```

- **REPL**: The `!globals` command has been removed. Set `NO_COLOR=1` if monochrome output is required.

## Verify the migrated project

1. Run `xcx --check` on each entry point. Run the application and its tests
   under the default execution mode, and compare with `--no-jit` when
   investigating a discrepancy.
2. Verify failure paths and exit codes using malformed input, missing files
   and empty collections relevant to the application.
3. If the application serves HTTP, check valid and malformed requests, CORS
   preflight and state across successive requests. If it uses SQLite, verify
   writes and reads against a copy of the database.
4. If the application uses PAX, verify installation from the upgraded
   manifest and run the declared entry point.

See the [5.0a changelog](changelogs/xcx_5.0a_changelog.md) for the full release
changes, including pattern matching, SMTP mail and Compose export.
