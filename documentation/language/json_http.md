# JSON and HTTP

## JSON

JSON objects are mutable.

A JSON variable can also be reassigned, including from `queryRaw()` or a
function result. `const json` variables cannot be reassigned. Names such as
`rows` and `data` follow the same assignment rules as other variable names;
the language's no-shadowing rule still applies.

### Creation

```xcx
json: config <<< {"port": 8080, "debug": false} >>>;
json: user   <<< {"name": "", "age": 0} >>>;
```

Values in the literal can be placeholders (`""`, `0`, `false`) to be filled later via `.set()`.

A `<<< ... >>>` literal produces a `json` value in **every** expression position — declarations, reassignments, and call arguments alike:

```xcx
json: config <<< {"port": 8080} >>>;
config = <<< {"port": 9090} >>>;      --- reassignment — produces a json value
array:json: items;
items.push(<<< {"id": 1} >>>);        --- call argument — produces a json value
```

The literal's content must be valid JSON (strict or relaxed, the same acceptance as `json.parse()`). Content that is not valid JSON — for example embedded expressions, which the language does not support — keeps plain-string behavior.

### Serialization from Collections
You can also create JSON objects and arrays directly from XCX collections using the `.toJson()` method. This is available for:
- **Maps**: Returns a JSON object.
- **Tables**: Returns a JSON array of objects.

See the [Collections Documentation](collections.md) for more details on mapping and behavior.

### Parsing

```xcx
json: parsed = json.parse(raw_string);
```

`json.parse()` reads one JSON value. Only JSON whitespace (space, tab,
line feed or carriage return) may follow it. Trailing text or a second
value raises `R305`.

Decimal numbers and numbers with an exponent are decoded as IEEE 754
binary64 values, rounded to the nearest representable value. Decoding
preserves the precision of the same decimal written as a float literal.

> [!CAUTION]
> **Invalid JSON (R305)**: A parsing failure raises recoverable `halt.error`
> on every call, including repeated identical input. Handle it with an
> `on halt.error` arm. Without recovery it fails the script or ends the
> HTTP request with 500; the server remains available.

`json.parse()` has no fixed nesting-depth check. Parsing and processing deeply
nested values still consume stack and heap memory. The command-line executor
uses a 64 MiB stack; nesting is not unlimited, and exhausting the stack is
not a recoverable `R305` parsing error.

### Mutability Pattern

Declare a schema with zero-values, then populate:

```xcx
json: resp <<< {"token": "", "role": "", "uid": 0, "ok": false} >>>;
resp.set("token", crypto.token(32));
resp.set("role",  "admin");
resp.set("uid",   42);
resp.set("ok",    true);
yield net.respond(200, resp);
```

### JSON Methods

| Method                    | Signature             | Returns | Description                                                    |
|---------------------------|-----------------------|---------|----------------------------------------------------------------|
| `.exists(path)`           | `(s) → b`             | `b`     | Checks if path exists, including a stored null                  |
| `.get(path/idx)`          | `(s/i) → json`        | `json`  | Gets element at path or index; a missing path/index returns json `false` (use `.exists(path)` to distinguish it from a stored `false`) |
| `.bind(path, var)`        | `(s, ref) → b`        | `b`     | Extracts value into a **pre-declared** XCX variable; raises `R404` when the path does not exist |
| `.set(path, val)`         | `(s, T) → json`       | `json`  | Mutates the value and returns the same JSON receiver for chaining |
| `.delete(path)`           | `(s) → b`             | `b`     | Removes the field/element at path; `false` when the path does not exist (no halt). Supports dotted fields and `[index]` elements, same as `.get`/`.set` |
| `.push(val)`              | `(json) → b`          | `b`     | Appends element to a JSON array node                           |
| `.size()` / `.count()` / `.len()` | `() → i`       | `i`     | Interchangeable aliases; number of keys (object) or elements (array) |
| `.keys()`                 | `() → array:s`        | `array:s`| Returns an array of keys for a JSON object                     |
| `.toStr()`                | `() → s`              | `s`     | Serializes to JSON string                                      |
| `.inject(path, map, tbl)` | `(s, map, table) → b` | `b`     | Bulk import of JSON array into XCX table                       |
| `.first()`                | `() → json`           | `json`  | Returns the first element of a JSON array; halt.error if empty |

> [!NOTE]
> **`.push()` on JSON arrays**: `.push()` works exclusively on JSON nodes that are arrays (`[]`). Calling `.push()` on a JSON object (`{}`) results in a `halt.error`.
>
> **Receiver types** — `.keys()` accepts JSON objects. `.size()`, `.count()` and `.len()` accept JSON objects and arrays. Calling any of these methods on an unsupported JSON receiver raises `R308` (`halt.error`).
>
> **Stored null**: `.get()`, `.first()`, and `.bind()` preserve a stored
> null. Its `.type()` is `"null"`, it serializes as `null`, and it is
> distinct from the boolean `false` returned for a missing path.
>
> **Missing paths**: `.get()` of a path/index that does not exist returns json `false` — no halt. `.bind()` of a missing path raises `R404` (catchable `halt.error`). Use `.exists(path)` to tell a missing path apart from a stored `false`.
>
> ```xcx
> json: data <<< {"items": []} >>>;
> json: obj <<< {"id": 1} >>>;
> data.get("items").push(obj);   --- OK: "items" is an array
> data.push(obj);                --- halt.error: data is an object, not an array
> ```

> [!IMPORTANT]
> **`.bind()` syntax**: The second argument must be a **previously declared variable**. You cannot declare the type inline.
>
> ```xcx
> --- Wrong
> req.bind("ip", s: ip);
>
> --- Correct
> s: ip;
> req.bind("ip", ip);
> ```

### Path Notation

`.set()` changes the JSON object in place and returns it. Pass the result to
`net.respond()` or chain another `.set()` call. The change also applies if
you discard the result.

Both dot-notation and bracket notation are supported for nested access:

```xcx
--- Nested field
json: cfg <<< {"server": {"host": "localhost"}} >>>;
s: host;
cfg.bind("server.host", host);

--- Array index
json: resp <<< {"items": []} >>>;
resp.set("items[0]", first_item);
resp.set("items[1]", second_item);
```

### .inject() — Bulk Import

Import a JSON array directly into an XCX table:

```xcx
json: data <<< {"users":[{"id":1,"name":"Alice"},{"id":2,"name":"Bob"}]} >>>;
table: imported { columns=[uid::i, uname::s] rows=[EMPTY] }
map: mapping { schema=[s<->s] data=["uid"::"id", "uname"::"name"] }
data.inject("users", mapping, imported);
imported.show();
```

### JSON in HTTP Requests

Inside HTTP handlers, `json: req` has this structure:

```json
{
    "method":  "POST",
    "path":    "/api/login",
    "query":   { "page": "1" },
    "headers": { "authorization": "Bearer ..." },
    "body":    { ... },
    "ip":      "1.2.3.4"
}
```

Read a query parameter with dot notation, for example `req.query.page`.

```xcx
s: ip;
req.bind("ip", ip);

json: body;
req.bind("body", body);

json: headers;
req.bind("headers", headers);

s: auth;
headers.bind("authorization", auth);
```

---

## HTTP Client

### High-Level API

| Method                 | Signature          | Returns |
|------------------------|--------------------|---------|
| `net.get(url)`         | `(s) → json`       | `json`  |
| `net.post(url, body)`  | `(s, json) → json` | `json`  |
| `net.put(url, body)`   | `(s, json) → json` | `json`  |
| `net.delete(url)`      | `(s) → json`       | `json`  |

```xcx
json: resp = net.get("https://api.example.com/users");

json: body <<< {"name": "Alice"} >>>;
json: resp = net.post("https://api.example.com/users", body);
```

### Response Object

```json
{
    "status":  200,
    "ok":      true,
    "body":    { ... },
    "headers": { "content-type": "application/json" },
    "text":    "..."
}
```

| Field     | Type   | Description                                                       |
|-----------|--------|-------------------------------------------------------------------|
| `status`  | `i`    | HTTP status code, or `0` if the request could not complete        |
| `ok`      | `b`    | `true` when status >= 200 and < 300                               |
| `body`    | `json` | Parsed JSON when valid. Other bodies are returned as text.        |
| `headers` | `json` | Response headers                                                  |
| `text`    | `s`    | Response body as text, with replacement for invalid UTF-8        |
| `error`   | `s`    | Present when the client reports a request failure                 |

Check `ok` and `status` before accessing `body`. A completed 4xx or 5xx
response retains its HTTP status and body. A truncated response body or a
timeout returns `status = 0` and `ok = false`, even if the response headers
have already arrived. The `error` field reports the failure. A client
failure may omit `body`, `headers` or `text`.

```xcx
json: resp = net.get("https://api.example.com/data");
if (resp.ok) then
    --- working with resp.body
else
    s: err;
    if (resp.exists("error")) then
        resp.bind("error", err);
    end
    >! "Error: " + s(resp.get("status")) + " | " + err;
end
```

### Low-Level Builder (`net.request`)

```xcx
net.request {
    method  = "POST",
    url     = "https://api.example.com/data",
    headers = ["Authorization" :: "Bearer xyz", "X-App" :: "XCX"],
    body    = my_json,
    timeout = 5000
} as resp;
```

`as resp` stores the response in an existing binding or declares a new
name in the current scope. Distinct names retain independent responses.
A binding at script level is available to functions declared after it;
a new binding inside a function or fiber is local to it.

| Field     | Type        | Required | Default  | Description                           |
|-----------|-------------|----------|----------|---------------------------------------|
| `method`  | `s`         | No       | `"GET"`  | `"GET"`, `"POST"`, `"PUT"`, `"DELETE"`, `"PATCH"` or `"HEAD"` |
| `url`     | `s`         | Yes      | —        | Full URL with scheme                  |
| `headers` | map or pairs | No      | empty    | Additional request headers            |
| `body`    | text or JSON | No      | absent   | Optional outbound body                |
| `timeout` | `i`         | No       | `5000`   | One timeout in milliseconds for all redirect hops and the final response body |
| `binary`  | `b`         | No       | `false`  | Preserve response bytes in `body` and skip text and JSON decoding |

With `binary = true`, a received HTTP response contains `status`, `ok`,
`headers` and `body`. Bind `body` to an `s` value to hash or save its
bytes. Transport failures still use the standard error response.

```xcx
net.request { url = "https://example.com/package.zip", binary = true } as response;
if (response.ok) then
    s: archive;
    response.bind("body", archive);
    if (NOT store.write("package.zip", archive)) then
        halt.fatal >! "Could not save package.zip";
    end
end
```

The client uses HTTP/1 and supports gzip responses. Proxy environment
variables do not affect outbound requests. The default `User-Agent` is
`XCX/<version>` and can be overridden through `headers`.

The client follows up to five redirects. For `301`, `302` and `303`, it
keeps `GET` and `HEAD` and switches other methods to `GET`. It follows
`307` and `308` only for `GET` and `HEAD`. A followed request drops the
original body and the `Authorization`, `Cookie` and `Proxy-Authorization`
headers, even on the same origin. A redirect to `file://` raises
`halt.fatal`.

---

## HTTP Server

### serve Directive

```xcx
serve: app {
    port    = 8080,
    host    = "0.0.0.0",
    workers = 4,
    max_body = 10485760,
    routes  = [
        "POST   /api/login"     :: handle_login,
        "GET    /api/user"      :: handle_user,
        "DELETE /api/users"     :: handle_delete,
        "OPTIONS *"             :: handle_options,
        "*"                     :: handle_404
    ]
}
```

| Field     | Type         | Required | Default       | Description                               |
|-----------|--------------|----------|---------------|-------------------------------------------|
| `port`    | `i`          | Yes      | —             | Port number (1–65535)                     |
| `host`    | `s`          | No       | `"127.0.0.1"` | `"0.0.0.0"` = all interfaces              |
| `workers` | `i`          | No       | `1`           | Worker-pool size (`1`–`256`). One worker serializes requests; additional workers allow parallel requests. Every request has isolated state — see [Request Isolation](#request-isolation-and-workers) |
| `max_body`| `i`          | No       | `10485760`    | Maximum accepted request body in bytes. Oversize requests are rejected with `413` before the handler runs; must be a positive integer |
| `before`  | hook list    | No       | —             | Global before-hooks — run on every matched route, ahead of route hooks (see below) |
| `routes`  | route list   | Yes      | —             | Checked top-to-bottom, first-match wins   |

> [!NOTE]
> `serve:` is a **terminal statement**. No code after this directive will execute.
> Wildcard `*` matches any method or path — always place it last.

### Handler Fibers

Every handler must be a fiber with the signature `fiber name(json: req -> json)`:

```xcx
fiber handle_health(json: req -> json) {
    yield net.respond(200, <<< {"status": "ok"} >>>);
    return <<< {} >>>;
}
```

The handler uses `net.respond()` to send the HTTP response. The typed fiber
still requires a JSON return value on every normal completion path (S210).
If a matched request finishes without sending a response, the server sends
`500 Internal Server Error`.

### Request Isolation and Workers

`workers = 1` (the default) processes requests one at a time. Values from
`2` through `256` allow parallel requests through a bounded queue.

Every request, regardless of worker count, runs against a **fresh isolated
snapshot of the initial global state**. Global reassignments, mutations of
arrays, sets, maps, tables and JSON, and changes to captured fiber state
are private to the request and discarded when it completes. Aliases within
the snapshot continue to refer to the same copied object. Hooks and their
handler share one request session and the same request object.

Use the database or files for state that must persist across requests.
Changing `workers` does not change this persistence rule.

- When the queue is momentarily full, new requests are answered immediately
  with `503 Service Unavailable` and a `Retry-After: 1` header — the server
  never buffers unbounded work. A request whose declared body exceeds
  `max_body` is answered `413` even when the queue is full.
- A `workers` value outside `1`–`256` (like an invalid `max_body` or a
  port that cannot be bound) raises `halt.fatal`: the diagnostic is
  printed and the process terminates with exit code 1.

> [!CAUTION]
> **No terminal I/O inside handlers.** `.terminal !raw`, `input.key()`
> and similar calls drive the process-wide terminal — a shared, global
> resource. They are main-thread-only and must never run inside a
> handler (or a hook), where they would corrupt the terminal state of
> the whole application.

> [!NOTE]
> **A handler calling its own server.** An outbound call occupies the
> calling handler's worker until the call completes or times out. With
> `workers = 1`, a request to the same server cannot receive an inner
> response while that worker is waiting. With multiple workers, the
> inner request can run if another worker is available.

### Before-Hooks

Hooks are middleware fibers with the same signature as handlers. They run
**before** the handler and can implement auth, logging, rate limiting and
similar cross-cutting concerns once, instead of repeating them in every
handler.

A hook is attached in one of two ways:

```xcx
fiber log_request(json: req -> json) {
    s: method; req.bind("method", method);
    s: path;   req.bind("path", path);
    >! "[REQ] " + method + " " + path;
    return <<< {} >>>;
}

fiber check_auth(json: req -> json) {
    json: h; req.bind("headers", h);
    if (h.exists("authorization")) then
        return <<< {} >>>;                  --- pass through
    end
    yield net.respond(401, <<< {"error": "unauthorized"} >>>);
    return <<< {} >>>;                      --- responded: chain stops here
}

serve: api {
    host = "127.0.0.1",
    port = 8080,
    before = [log_request],                 --- every matched route
    routes = [
        "GET /public" :: handle_public,
        "GET /users"  :: handle_users @before(check_auth),
        "POST /admin" :: handle_admin  @before(check_auth, require_admin)
    ]
}
```

- `before = [...]` — global hooks, run on every matched route.
- `@before(...)` — per-route hooks, appended to the route entry after the
  handler name. Listed hooks run in declaration order.
- Execution order: **global `before` hooks → the route's `@before` hooks →
  the handler**. Hooks never run for unmatched requests (the `404` path).
- **Stop rule:** if a hook calls `yield net.respond(...)`, the chain stops
  and the handler never runs. A hook that returns without responding passes
  the request through. (Detection is based on the respond call itself — the
  hook's return value carries no meaning.)
- **Hook failure:** an uncaught `halt.error` or `halt.fatal` stops the chain,
  skips remaining hooks and the handler, and produces automatic 500 if no
  response has been sent. A matching `on halt.error` arm may recover: finishing
  without responding passes the request through; responding ends the chain.
  An already sent response is never replaced with a second response.
- **Shared request object:** every hook and the handler receive the same
  `req`, so a hook can write data for later stages with `req.set(key, val)`
  and downstream hooks or the handler read it back with `req.bind(key, var)`.
  Use `req.exists(key)` before binding an optional value. Binding a missing
  key raises `R404`.

> [!NOTE]
> `after` hooks (running after the handler, with access to the response)
> do not exist. The `after` field has no meaning.

### net.respond()

```xcx
yield net.respond(200, my_json);
yield net.respond(201, my_json, ["Location" :: "/users/42"]);
yield net.respond(204, <<< {} >>>);
yield net.respond(404, <<< {"error": "not found"} >>>);
```

| Parameter | Type        | Required | Description                          |
|-----------|-------------|----------|--------------------------------------|
| status    | `i`         | Yes      | HTTP status code                     |
| body      | `json \| s` | Yes      | JSON object or raw string; use `<<< {} >>>` for empty JSON |
| headers   | `map:s<->s` | No       | Additional response headers          |

### CORS and Preflight

XCX adds no CORS permission headers by default. This applies to ordinary
responses, unknown routes and automatic error responses. Explicit headers
passed to `net.respond()` are preserved; the engine does not supplement
them with wildcard origins, additional methods or additional headers.

For cross-origin access, configure response headers explicitly for the
intended client origin. For preflight (`OPTIONS`), register a dedicated
handler and set the permitted origin, methods and request headers:

```xcx
fiber handle_options(json: req -> json) {
    yield net.respond(204, "", [
        "Access-Control-Allow-Origin" :: "https://client.example",
        "Access-Control-Allow-Methods" :: "GET, OPTIONS",
        "Access-Control-Allow-Headers" :: "X-Client",
        "Vary" :: "Origin"
    ]);
    return <<< {} >>>;
}
```

The actual resource response must also include its explicit allowed-origin
header. Request `Origin` values are not reflected automatically. CORS
headers control browser access and do not replace request authentication.

### Outbound Calls and Fibers

Each outbound call waits for its result on the calling VM execution thread.
In this example, advancing `f1` completes its request before `f2` starts
its request. Parallel `serve:` workers can make outbound requests from
their separate VM execution contexts.

```xcx
fiber fetch(s: url -> json) {
    yield net.get(url);
    return <<< {} >>>;
}

fiber:json: f1 = fetch("https://api.example.com/users");
fiber:json: f2 = fetch("https://api.example.com/posts");
json: r1 = f1.next();
json: r2 = f2.next();
```

### Security Constraints

| Constraint                      | Behavior                                           |
|---------------------------------|----------------------------------------------------|
| `localhost` / `127.0.0.1` / `::1` | Allowed                                          |
| IPv4 and IPv6 link-local addresses | `halt.fatal`                                      |
| `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `fc00::/7` | `halt.error` |
| `file://` URLs                  | `halt.fatal`                                       |
| Max outbound request body size  | 50 MiB after encoding. A larger body returns `status = 0`, `ok = false`, and `error = "HTTP request body too large"` before connecting. |
| Max response body size          | 50 MiB (52,428,800 bytes) after decompression. For every HTTP status, an oversized body returns `status: 413`, `ok: false`, `error: "Body too large"`. |
| Concurrent outbound HTTP        | Up to eight operations per VM. When all slots are occupied, new operations immediately return `status = 0`, `ok = false`, and `error = "HTTP operation capacity exhausted"`. |
| Outbound HTTP workspace         | 128 MiB per operation, with 256 MiB shared per VM for request snapshots, response buffers and JSON construction. Exhaustion returns `status = 0`, `ok = false`, and `error = "HTTP workspace exhausted"`. |
| Incoming request body           | Capped by `serve:` `max_body` (default 10 MiB) — oversize requests are rejected with `413` before the handler runs |

Outbound address checks apply before connecting, including to resolved
addresses and redirect destinations. IPv4-mapped IPv6 addresses follow
the IPv4 rules. The 50 MiB limit also applies to text after invalid UTF-8
is replaced.

The workspace includes temporary buffers used when growing an allocation.
An HTTP response within the body size limit can still exhaust the workspace
while it is decoded as JSON. Once returned, the result is held by the
program and no longer occupies the client's workspace.

Outbound URLs are limited to 16 KiB. Request headers allow at most 100
entries and 64 KiB of names and values in total. Request serialization
allows 128 value levels. Exceeding these limits returns `status = 0`,
`ok = false` and an `error` message.
