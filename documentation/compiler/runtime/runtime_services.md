# Runtime services

User-facing contracts are in [JSON and HTTP](../../language/json_http.md) and [Mail](../../language/mail.md).

## Inbound HTTP

`src/runtime/builtin/net/server.rs` binds a `tiny_http` listener and creates the configured worker pool. The listener rejects an oversized declared body before queueing it. Requests otherwise enter a bounded queue of 256 jobs. A full queue returns HTTP 503 with `Retry-After: 1`.

Workers match the route before reading the body. An unmatched route returns 404. For a matched route, the worker enforces the body limit while reading, decodes query parameters, normalizes header names and constructs the JSON request object. The body limit defaults to 10 MiB and can be set with `max_body`. An oversized body returns 413. Malformed input declared as JSON returns 400.

The worker then forks a request session. Global hooks run before route hooks, which run before the handler. Those stages share the session. A response or an unhandled halt stops the chain. A matched request that terminates without a response returns 500.

`respond.rs` consumes the request handle when sending a response. It serializes values according to their runtime kind and honours explicit response headers.

## Outbound HTTP

The interpreter and native code both enter through `src/runtime/builtin/net/client.rs`. After admission, `request.rs` and `encode.rs` prepare owned request data. The VM's `HttpTransport` uses asynchronous Reqwest on the shared Tokio driver while the calling XCX code waits for the result. The calling thread then decodes and materializes the response value.

`transport.rs` manages bounded reusable clients by origin and handles redirects explicitly. The transport deadline covers the exchange, including redirects and reading the response body. Request encoding and response value construction occur outside that deadline. `address_policy.rs` and `resolver.rs` validate targets and resolved addresses.

`response.rs` enforces the 50 MiB body limit while reading, including after gzip decompression. `workspace.rs` accounts for request and response processing allocations, including JSON decoding, with 128 MiB per operation and 256 MiB shared per VM. These limits apply to accounted workspace. Admission allows up to eight concurrent HTTP operations per VM.

## Date, cryptography and storage

- `src/runtime/builtin/date/ops.rs` implements calendar operations and formatting with Chrono. `sql.rs` handles SQL date encoding and decoding.
- `src/runtime/builtin/crypto` owns hashing, verification, token generation and byte encodings. `hash.rs` implements the algorithm dispatch, and `token.rs` generates tokens.
- `src/runtime/builtin/store` owns filesystem operations. `read_write.rs` reads and writes byte strings using the basic path checks in `fs_ops.rs`. `store.zipFiles()` uses a separate path traversal in `archive_paths.rs`, opening entries relative to a capability rooted at the working directory. `zip_files.rs` streams the selected files into a staging archive. `archive_output.rs` publishes the finished ZIP without replacing an existing target. See the [storage reference](../../language/library_modules.md#store-file-io) for operation-specific rules.
