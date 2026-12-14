# XCX 5.0a - Changelog (4.4.1 to 5.0a)
**Type: IN DEVELOPMENT**

---

## Highlights

XCX 5.0a adds pattern matching, SMTP mail, Docker deployment support,
recoverable runtime errors, HTTP middleware and parallel request handling,
and new PAX commands.
Upgrading also changes syntax, evaluation order, error exits and HTTP defaults;
review the breaking changes before migrating an existing application.

**[NEW]** marks new features, **[CHANGE]** marks changes to existing
features, **[BREAKING]** marks changes that may require migration, and
**[FIX]** marks corrections to behavior shipped in 4.4.1.

## Breaking changes

See the [migration guide](../migration_4_4_1_to_5_0a.md) for upgrade steps and examples.

- **[BREAKING]** Invalid `json.parse()` input and ordinary `store.read()`
  failures raise recoverable `halt.error`. Use `on halt.error` for recovery;
  path-policy violations remain fatal. Covered by `recoverable_operation_contracts.xcx`.
- **[BREAKING]** Empty array `.pop()` and random selection from an empty
  collection raise `halt.error` instead of returning `false`. A stored boolean
  `false` remains a valid result from a non-empty collection.
- **[BREAKING]** `for` over a fiber excludes its final `return` value,
  matching `yield from`. Direct `.next()` still returns the completion value.
  Covered by `fiber_iteration_completion.xcx`.
- **[BREAKING]** Bare `yield;` in a typed fiber raises `S209` instead of
  producing `false` on `.next()`. Use `yield expr;` for a typed value, or
  use a void fiber with `.run()` for a pause without a value. Covered by
  `typed_fiber_bare_yield.xcx`.
- **[BREAKING]** HTTP requests use isolated global and mutable collection
  state even with one worker. Use a database or files for persistent state.
  Hooks and their handler share one request session.
- **[BREAKING]** Bundled mathlib uses positive infinity for `INF` and signed
  64-bit limits for `INT_MIN`/`INT_MAX`, replacing the finite sentinel and
  32-bit limits. `abs_i`, `gcd`, `reverse_int` and `catalan` report
  unrepresentable integer results with `halt.error`.
- **[BREAKING]** mathlib rejects NaN in square/cube roots and nonfinite
  arguments to sine/cosine instead of returning NaN or failing to terminate.
  Hyperbolic functions report NaN inputs; `sinh_f` and `cosh_f` also reject
  infinities.
- **[BREAKING]** Block-closing braces and `then`, `do`, `else`, and `end`
  no longer accept decorative semicolons. Ordinary statements still require
  them. Remove block semicolons or use the migration tool described below.
- **[BREAKING]** Map keys are literal: dots, brackets and leading `/` are
  matched verbatim by `get`, `set`, `insert`, and `contains`. Use `json` for
  nested path access; `.inject(path, ...)` retains its explicit path argument.
- **[BREAKING]** `AND`/`&&` and `OR`/`||` short-circuit. The right operand
  runs only when needed to determine the result; move required side effects
  out of the right operand.
- **[BREAKING]** Invalid date literals fail compilation instead of producing
  an epoch date. `date()` accepts computed strings and an optional format
  string with the JIT enabled or disabled. Invalid computed dates raise a
  runtime error. Non-string arguments are type errors.
- **[BREAKING]** Unhandled `halt.error`, including built-in failures,
  propagates through function calls and manually resumed fibers. It stops
  the script with exit code 1 instead of resuming with a default result.
  Use `on halt.error` for explicit recovery.
- **[BREAKING]** JSON `.set()` returns the mutated JSON value, allowing
  chaining and direct response-body use. If your 4.4.1 code expects a boolean,
  call `.set()` as a standalone statement where you only need the mutation.
- **[BREAKING]** HTTP responses no longer grant wildcard CORS permissions
  or supply default allowed methods and headers. Configure cross-origin
  response headers and OPTIONS handlers explicitly.
- **[BREAKING]** On matched HTTP routes, an invalid non-empty JSON body
  returns 400 before middleware or the handler runs when the `Content-Type`
  header contains `application/json`.
- **[BREAKING]** `fetch`, `query` and `queryRaw` raise recoverable `halt.error`
  when SQL preparation fails. Errors executing the existence check in `db.has`
  or the `DELETE` in `db.remove(...).where(...)` also raise `halt.error`.
- **[BREAKING]** `crypto.hash` raises an error for an unknown algorithm or
  undecodable Base64 input instead of returning `false`.
- **[BREAKING]** Failure to bind the `serve:` listener raises `halt.fatal`
  and exits with code 1.
- **[BREAKING]** Defining functions named `i`, `f`, `s`, or `b` is rejected
  because those names are casts. Nested `func` and `fiber` definitions inside
  a function or fiber body are also rejected instead of failing when called.
  Definitions inside top-level control-flow blocks remain legal.
- **[BREAKING]** PAX command failures use distinct exit codes: 1 unclassified,
  2 usage, 3 registry/network, 4 integrity, 5 project run/test failure, and
  6 not found. `xcx doc` uses 2 for usage errors and 6 for unknown codes.
  Success remains 0.
- **[BREAKING]** The outbound HTTP client replaces invalid UTF-8 in
  response text with the Unicode replacement character.

## New features

### Pattern matching (match/when)

- **[NEW]** `match VALUE ... end` selects the first matching `when` arm
  and evaluates the value once. Patterns include literals, `|` alternatives,
  inclusive integer ranges with `,,`, aliases and guards. Numeric literals
  use the same exact mixed integer/float equality as `==`. Statement matches
  may omit the catch-all `else`.
- **[NEW]** Match supports statement bodies and expression results such as
  `s: label = match role ... end`, including `const` targets. Type mismatches,
  aliases that shadow existing names, and match initializers that can
  miss every arm are compile errors. Match blocks take no closing semicolon.

### Mail

- **[NEW]** `mail:` creates a typed, copyable mailer handle without opening
  a connection or reading credentials. Copies and repeated execution of
  one declaration share its hourly quota.
- **[NEW]** `mail.escape`, `mail.render` and `mail.render_text` return strings
  with HTML escaping, raw substitutions, JSON paths and single-level `each`.
  Invalid templates and expansion limits raise recoverable `R607`.
- **[NEW]** `mailer.send` submits plain-text or HTML messages with optional
  binary attachments through an SMTP relay. It supports implicit TLS and
  STARTTLS and returns a JSON receipt with the accepted recipient count and
  Message-ID. Authentication rejection raises recoverable `R605`; certificate
  and hostname verification failures remain fatal.
- **[NEW]** `dry_run = true` writes a local `.eml` for inspection. A write
  failure reports the operation and I/O error kind under `R612`.
- **[NEW]** Mail sending enforces hourly and daily quotas. Configured retries
  apply to temporary SMTP replies that confirm non-acceptance. An uncertain
  outcome raises `R610` without an automatic retry.

### Deployment

- **[NEW]** XCX HTTP applications can run in Linux containers using the
  Docker runtime image and a [Compose configuration](../deployment/docker/running-apps.md).
- **[NEW]** The deployment library API inspects an application and exports
  an offline Docker Compose bundle with a frozen source and asset snapshot.
  Supply a runtime image pinned by SHA-256, then build and start the bundle
  with Docker Compose.

### Error handling

- **[NEW]** Fibers can end with `on halt.error` and `on halt.fatal` recovery
  arms, optionally binding the message with `as e`. The first matching arm
  up the fiber call chain handles the halt. An error arm can recover the run;
  a fatal arm runs cleanup before termination.
- **[NEW]** Recovery arms catch built-in failures, including array bounds,
  missing map keys, string/JSON operations, database and terminal errors,
  division or modulo by zero, and recursion limits. Database recovery works
  with the JIT enabled or disabled.
- **[NEW]** `halt.fatal @code <expr>` gives scripts an explicit integer exit
  code from 1 through 255. Invalid literals fail compilation; invalid computed
  codes report a diagnostic and terminate with code 1. The default is 1.

### HTTP server

- **[NEW]** SIGTERM and console interrupts stop new requests and drain
  accepted work. `XCX_SHUTDOWN_GRACE_MS` sets the drain interval (default
  20000 ms), followed by 5000 ms for cancellation. Forced work exits nonzero.
- **[NEW]** `max_body = N` sets the request body limit in bytes. Matched
  routes reject larger bodies with 413 before middleware and handlers run.
- **[NEW]** Global `before = [hook, ...]` and per-route `@before(hook, ...)`
  middleware run in declaration order. A hook calling `yield net.respond(...)`
  ends the chain without running the handler. Unknown hooks are compile errors.
  An uncaught hook error stops the chain and returns 500 if no response was sent;
  a recovered hook can pass the request through.
- **[NEW]** `workers = N` runs requests in parallel when `N` is at least 2.
  Every request uses isolated global bindings and mutable objects, including
  at `workers = 1`. Hooks and their handler share the request's state;
  aliases are preserved within that request.

### Language and standard library

- **[NEW]** `store.zipFiles(paths, target)` creates a ZIP from explicitly
  listed project files. It rejects links and preserves existing targets.
  Verified by `store_zip_files.xcx`.
- **[NEW]** `crypto.hash(data, "sha256")` returns 64 lowercase hexadecimal
  characters for integrity checks and deduplication. Use bcrypt or argon2
  for passwords.
- **[NEW]** `json.delete(path)` removes a field or array element, returning
  `true` on removal and `false` for a missing path. Paths use dotted fields
  and `[index]` elements, like `.get` and `.set`.
- **[NEW]** `for key, value in` iterates over JSON objects and maps in
  `.keys()` order. Parsed JSON objects start in alphabetical order and new
  keys added with `.set()` are appended. Maps use insertion order. JSON
  scalars have native types, and `@step` is rejected for this loop form.
- **[NEW]** Every value has `.type()`, returning a string such as `"int"`,
  `"string"`, `"date"`, `"array"`, or `"map"`. JSON containers report `"json"`;
  JSON scalars report their native type, and JSON null reports `"null"`.

### PAX and tools

- **[CHANGE]** `xcx pax` opens the interactive menu in a terminal. Select
  **Help** or run `xcx pax -h` or `xcx pax --help` to list commands.
  Redirected runs of `xcx pax` print the command list.
- **[NEW]** `pax test [file]` runs project tests. Exit code 0 passes a test.
  Any failed test fails the run.
- **[NEW]** `pax info <package>` shows registry metadata; `pax outdated`
  compares installed dependencies with registry versions. `pax update [name]`
  downloads the latest versions and refreshes `pax.lock`.
- **[BREAKING]** PAX projects use `project.toml` for package metadata and
  dependencies.
- **[NEW]** `xcx pax pack` creates a release ZIP from `project.toml` and
  its explicit file list, then reports its size and SHA-256.
- **[CHANGE]** `pax publish` indexes the ZIP produced by `pax pack` from a
  GitHub release. The registry verifies the manifest, file list and SHA-256.
  `--dry-run` shows the package, repository and tag.
- **[NEW]** PAX installs registry packages and GitHub release ZIPs. `pax.lock`
  pins the exact version, URL, byte count and SHA-256. PAX checks the digest
  before extracting a download. `project_manifest.xcx` checks the manifest
  round trip and byte-preserving ZIP install.
- **[NEW]** `tools/migrate_block_semicolons/` converts 4.4.1 block semicolons
  to the new syntax. It runs in dry-run mode by default.

### Release verification

- **[NEW]** Verify signed XCX releases with minisign and the SHA-256 and
  SHA-512 checksum sheets. The [verification guide](../tooling/release_verification.md)
  lists the commands for each operating system.

## Changes to existing features

- **[CHANGE]** A typed fiber can end with an `if` whose branches all return
  a value. `S210` identifies body paths that can finish without a value.
  Covered by `typed_fiber_branch_returns.xcx`.
- **[CHANGE]** HTTP servers use a bounded queue in both single-worker and
  parallel modes. Overload returns 503 with `Retry-After: 1`. A request with
  a declared body larger than `max_body` can still receive 413.
- **[CHANGE]** `xcx doc` covers the current diagnostic codes and removes
  retired entries. `xcx --help` lists the `pax` and `doc` tools.
- **[CHANGE]** The REPL command `!globals` is removed.
- **[CHANGE]** The interactive REPL shows JIT status at startup and uses
  colored prompts, syntax highlighting, and a compact `!help` with a runnable
  example. Set `NO_COLOR=1` for a monochrome REPL interface.
- **[FIX]** A script argument such as `--version` reaches the script.
  `env.args()` excludes runner options, and `--` passes subsequent script
  arguments through verbatim.
- **[FIX]** `store.zip` includes source files with the same filename as the
  output archive when they occupy a different path.

### Outbound HTTP

- **[NEW]** `net.request { ..., binary = true }` exposes the response body
  as raw bytes for ZIP files and other binary content.
- **[CHANGE]** Outbound HTTP identifies itself as `XCX/<version>` by default.
  Request builders can still supply their own `User-Agent`.
- **[CHANGE]** Encoded request bodies over 50 MiB are rejected before
  connecting. Request encoding and response processing share 256 MiB per VM,
  with a limit of 128 MiB per operation. Workspace exhaustion returns
  `status = 0` with `HTTP workspace exhausted`.
- **[CHANGE]** A VM accepts up to eight concurrent outbound HTTP operations.
  Additional operations return `status = 0` with `HTTP operation capacity
  exhausted`.
- **[CHANGE]** The client follows up to five redirects, with at most six
  requests including the original. For 301, 302 and 303, methods other than
  GET and HEAD become GET. The client follows 307 and 308 only for GET and
  HEAD.
- **[CHANGE]** Outbound URLs are limited to 16 KiB, request headers to 100
  entries and 64 KiB combined, and request serialization to 128 levels.
  Exceeding these limits returns `status = 0` with an error.
- **[CHANGE]** One timeout covers the outbound request, its redirects and
  the final response body.

## Corrections

### Database, JSON and HTTP

- **[FIX]** An unhandled runtime error from a function called directly by
  an HTTP handler aborts the handler. The server returns 500 if the handler
  has yet to respond.
- **[FIX]** SQL execution errors from `exec`, `insert` and other database
  writes abort script-level execution, functions and fibers with `halt.error`.
  The error includes details if rollback of an active transaction also fails.
- **[FIX]** A SQLite error during row iteration aborts the read with `R403`
  and discards any rows already read.
- **[FIX]** A rejected insert into a SQLite-bound table raises `halt.error`
  without changing the local table.
- **[FIX]** `db.save()` returns the ID of the row it updates on a primary-key
  conflict.
- **[FIX]** Extracted JSON null and raw SQL NULL retain null identity through
  variable assignment, serialization and SQL parameters instead of becoming
  `false`.
- **[FIX]** SQL writes preserve `date.now()` and other date parameters
  instead of storing NULL. UTC text retains millisecond precision and typed
  reads restore dates.
- **[FIX]** SQL parameter binding accepts JSON arrays and native boolean
  arrays, including arrays built with `.push()`. A parameter-count mismatch
  in `queryRaw` raises a recoverable `halt.error`.
- **[FIX]** JSON query results can be reassigned, including to variables named
  `rows` or `data`, without spurious assignment errors.
- **[FIX]** Dot access reads JSON fields named `query`, including nested
  paths such as `req.query.page`. Covered by `JSON-008_query_member_access.xcx`.
- **[FIX]** JSON decimal decoding preserves binary64 precision, including
  values next to -1 and subnormal numbers. Covered by
  `json_decimal_precision.xcx`.
- **[FIX]** `json.parse()` accepts only JSON whitespace after the first
  complete value. Trailing text or a second value raises `R305`. Covered by
  `json_parse_trailing_input.xcx`.
- **[FIX]** A nested `.where()` over the same table preserves the outer scan.
- **[FIX]** In-memory table filters accept string methods such as
  `name.lower()`. SQLite filters still enforce the SQL predicate subset.
  Covered by `table_where_string_methods.xcx`.
- **[FIX]** Table `.size()` and `.len()` work as documented aliases of
  `.count()`.
- **[FIX]** `.keys()` on a non-object JSON value and `.size()`, `.count()`
  or `.len()` on a JSON scalar raise a runtime error. A missing `.bind()`
  path raises a recoverable `halt.error`.
- **[FIX]** `yield db.insert(...) as saved` and similar handler bindings
  receive the real result object instead of fields that always read `false`.
- **[FIX]** `halt.fatal` in a `serve:` handler aborts that request and lets
  the server continue. Its cleanup arm runs, and the server sends 500 if
  the handler has yet to respond. Repeated malformed JSON raises R305 on
  every request, covered by `http_json_parse_cache.xcx`.

### HTTP client

- **[FIX]** Distinct `net.request { ... } as name` responses inside functions
  and fibers retain independent values. Script-level bindings are available
  to subsequent function definitions. Covered by `http_request_bindings.xcx`.
- **[FIX]** POST requests to URLs containing `api/publish` preserve the
  `contents_json` field.
- **[FIX]** Outbound requests to `httpbin.org` use the requested host.
  HEAD requests to `httpbun.com` preserve the supplied `/get` path.
- **[FIX]** Responses over 50 MiB after decompression stop reading and
  return `status = 413` and `ok = false`, including 4xx and 5xx responses.
- **[FIX]** If a response body is truncated or its read times out, the
  client returns `status = 0` and an error. Previously it could report the
  original HTTP status with an empty body.
- **[FIX]** Outbound HTTP blocks connections to forbidden private and
  link-local addresses reached through redirects or DNS resolution, including
  IPv6 unique-local and link-local addresses. Loopback remains available.
- **[FIX]** An outbound redirect to `file://` raises `halt.fatal`.
- **[FIX]** Followed redirects drop the request body and strip
  `Authorization`, `Cookie` and `Proxy-Authorization`, including on the same
  origin.

### Compiler and language

- **[FIX]** Mixed `int`/`float` comparisons use numeric values for all six
  comparison operators, preserving integer precision beyond 2^53 and at
  the int64 boundaries. Covered by `mixed_numeric_comparisons.xcx`.
- **[FIX]** Bundled mathlib corrects logarithms, large negative exponentials,
  inverse trigonometric endpoints and zero roots. `combinations` preserves
  exact int64 results and reports overflow. Covered by `numeric_contract.xcx`.
- **[FIX]** mathlib roots, norms, trigonometric reduction and hyperbolic
  functions preserve tiny and large finite results. Weighted means,
  correlation and remapping no longer reject valid small scales. Unit
  conversions use international and US liquid-unit definitions.
- **[FIX]** mathlib preserves subnormal negative powers and supports the
  full signed exponent range. Catalan numbers and decimal digit helpers
  preserve representable int64 results. Covered by `complete_numeric_matrix.xcx`.
- **[FIX]** Floating-point `while` conditions retain their strict or inclusive
  comparison instead of using integer-adjusted bounds. Covered by
  `fractional_while_conditions.xcx`.
- **[FIX]** Nested loops preserve the outer iteration when an inner loop
  reads a local collection or range start, including when it uses `break`
  or `continue`.
- **[FIX]** Non-inlined single-argument function calls evaluate their argument
  once, preserving side effects and evaluation order.
- **[FIX]** Inlining preserves loop and branch condition evaluation and
  operand order. A loop retests its condition on each iteration, skipped
  branches stay unevaluated, and earlier operands retain their original
  values.
- **[FIX]** `yield` is rejected inside `func`, including database result
  initializers, assignments and returns. Functions call database methods
  synchronously. Void fibers reject ordinary value-yields and allow I/O
  yields for database, HTTP and mail. Fibers with recovery arms can yield
  values without a return annotation.
- **[FIX]** Bare map initializers infer key and value types from function
  results instead of defaulting to `map:int<->int` and reporting a type error.
- **[FIX]** Empty `[]` literals parse in declarations and call arguments,
  including `exec(sql, [])`.
- **[FIX]** Void fiber declarations such as `fiber: f = take(items)` recognize
  the name correctly. Helpers accepting `array:json` work with native and JSON
  arrays, including parameters named `f`, `i`, `s`, or `b`.
- **[FIX]** Date arithmetic uses local calendar days across daylight-saving
  changes. Day additions beyond the calendar range stop at its bounds.
- **[FIX]** Malformed collection literals, `halt` statements, overflowing
  integer literals, and unsupported `//` or `/* */` comments produce compile
  errors instead of hanging, crashing, or silently changing the program.
- **[FIX]** Function and fiber parameters require `type: name`. Malformed
  signatures and declarations with unknown types fail at compilation instead
  of producing confusing later errors or silently disappearing. Repeated
  parameter names in a function signature produce `S102`
  (`DIAG-07_duplicate_function_parameters.xcx`).
- **[FIX]** Function calls enforce declared parameter types and report
  `S103` for a mismatch in both standalone calls and expressions.
- **[FIX]** JIT calls preserve compatible argument types. Passing `2` to
  an `f` parameter and adding `0.5` returns `2.5` in both execution
  modes.
- **[FIX]** Function definitions require a closing brace. An invalid
  included file stops both `--check` and execution with exit code 1.
- **[FIX]** `.indexOf()` and `.lastIndexOf()` return zero-based Unicode code
  point indices in both execution modes.
- **[FIX]** Errors inside included modules identify the module file and line
  instead of showing the main file's unrelated statement.
- **[FIX]** Nesting deeper than 128 statement levels reports a compile error
  instead of overflowing the stack. Repeated failed parses do not spuriously
  trigger the limit.
- **[FIX]** Excessive simultaneous locals and temporaries produce `S119`
  at compile time, including under `--check`.

### Memory use

- **[FIX]** Repeated `json.parse` calls under the JIT and array/set iteration
  no longer retain unused values and accumulate memory.
- **[FIX]** HTTP requests release request data, handler results and execution
  state with the JIT enabled or disabled, including handlers that ignore
  `req`.
- **[NEW]** Linux, macOS and FreeBSD now enforce the `XCX_MAX_RAM_MB`
  memory limit using peak resident memory. Set it to `0` to disable the limit.

### Runtime and JIT

- **[FIX]** Program output and runtime diagnostics stay enabled when the XCX
  executable is renamed or the environment contains `XCX_IN_TEST_HARNESS`.
- **[FIX]** `store.read` reports unreadable files with a source-positioned
  `halt.error` in both execution modes. Matching error arms can recover;
  an uncaught read failure exits with code 1.
- **[FIX]** `store.write` creates missing parent directories with the JIT
  enabled, matching the interpreter.
- **[FIX]** Boolean casts return boolean values with the JIT enabled,
  matching the interpreter.
- **[FIX]** Strings built with `+` across loop iterations and integer `++`
  results agree with the JIT enabled or disabled: `48 ++ 77 == 4877`.
- **[FIX]** Negative values modulo `4294967296` retain the signed remainder
  under the JIT, matching execution with the JIT disabled.
- **[FIX]** Deep recursion no longer crashes when JIT-compiled functions
  require large amounts of stack space.
- **[CHANGE]** The JIT compiles `^`, `input()`, `input.key()`, `input.ready()`,
  JSON table injection, table initialization and `store` operations such as
  `list`, `mkdir` and `zip` without falling back to the interpreter.
- **[FIX]** A failed method dispatch under the JIT raises a runtime error
  instead of silently writing `0` and continuing.
- **[FIX]** Division and modulo by zero report line and column with the JIT
  enabled or disabled.
- **[FIX]** `random.int` samples across the full signed 64-bit range without
  crashing on wide bounds or the smallest signed step. Interpreter and JIT
  behavior is covered by `random_integer_bounds.xcx`.

### PAX

- **[FIX]** `pax remove` deletes lockfile entries directly instead of retaining
  stale formatting.

## Presentation and installation

- **[NEW]** PAX shows a download status and file installation progress in
  interactive terminals. Set `"anim": false` in `.pax_config` to use plain
  output.
- **[CHANGE]** Linux and macOS installers and uninstallers use plain terminal
  prompts without requiring `whiptail`, `dialog`, or Homebrew installation.

### Performance

| Benchmark | 4.4.1 (ms) | 5.0a (ms) |
|---|---:|---:|
| Fibonacci (30) | 6.32 | 6.54 |
| LCG (100M) | 104.51 | 103.83 |
| Sieve | 28.74 | 29.82 |
| JSON | 0.52 | 0.47 |
| Cross-function calls (1M) | 7.62 | 5.70 |
| Inline arithmetic (1M) | 0.421 | 0.419 |
| Loop suite total | 1544.30 | 1490.08 |
