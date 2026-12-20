<p align="center">
  <img src="https://github.com/xcxlang-org/xcx-branding/blob/main/banner/webp/banner-transparent.webp" width="560">
</p>

![Rust](https://img.shields.io/badge/built%20with-Rust-orange)
![License](https://img.shields.io/badge/license-Apache%202.0-blue)
![version](https://img.shields.io/github/v/release/xcxlang-org/xcx)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey)
![GitHub Stars](https://img.shields.io/github/stars/xcxlang-org/xcx?style=flat)
![GitHub Issues](https://img.shields.io/github/issues/xcxlang-org/xcx)
![Last Commit](https://img.shields.io/github/last-commit/xcxlang-org/xcx)
![Repo Size](https://img.shields.io/github/repo-size/xcxlang-org/xcx)

XCX is a statically typed language for backend services and command-line tools.
It includes HTTP, SQLite, JSON, SMTP, cryptography, file I/O and cooperative fibers.

**XCX 5.0a is the current release (December 20, 2026).**
The `a` is the first letter in the release sequence, not an alpha label.
See the [versioning scheme](VERSIONING.md#letter-scheme-current).
Follow the [4.4.1 to 5.0a migration guide](documentation/migration_4_4_1_to_5_0a.md)
before upgrading an existing project.

## Getting started

Download the installer for your operating system and architecture from
[GitHub Releases](https://github.com/xcxlang-org/xcx/releases). After installing,
run `xcx --version`. On Windows, use `xcx-uninstall.exe` to uninstall.

Save this as `hello.xcx`.

```xcx
>! "Hello, world!";
```

Run it with `xcx hello.xcx`. Run `xcx` on its own to open the
[interactive shell](documentation/cli-reference/repl-shell.md).

## HTTP and SQLite example

Save this as `server.xcx` and run `xcx server.xcx`.

```xcx
database: app { engine = "sqlite", path = "app.db" }

table: users {
    columns = [ id :: i @auto @pk, name :: s @unique, age :: i ]
    rows = [EMPTY]
}

app.sync(users);

fiber handle_users(json: req -> json) {
    table: all = yield app.fetch(users);
    yield net.respond(200, all.toJson());
    return <<< {} >>>;
}

fiber handle_create(json: req -> json) {
    json: body; req.bind("body", body);
    s: name; body.bind("name", name);
    i: age;  body.bind("age", age);

    yield app.insert(users, name = name, age = age) as saved;

    json: resp <<< {"ok": true, "id": 0} >>>;
    resp.set("id", saved.insertId);
    yield net.respond(201, resp);
    return <<< {} >>>;
}

serve: api {
    host   = "127.0.0.1",
    port   = 8080,
    routes = ["GET /users" :: handle_users, "POST /users" :: handle_create]
}
```

---

Open `http://127.0.0.1:8080/users` to list the users. A new database starts
with an empty list. To add a user, send a `POST /users` request with a JSON
body such as `{"name":"Ada","age":36}`. The response includes the new user's ID.

---

## Performance

### XCX 5.0a benchmark results

| # | Language / runtime | FIB (30) | LCG (100M) | SIEVE | JSON |
| --- | --- | --- | --- | --- | --- |
| 01 | Zig [AOT] | 1.66ms | 5.28ms | 11.97ms | 0.04*ms |
| 02 | Rust [AOT] | 1.81ms | 21.36ms | 12.70ms | 0.06*ms |
| 03 | C [AOT] | 1.19ms | 85.34ms | 8.72ms | 0.07*ms |
| 04 | C++ [AOT] | 1.26ms | 86.33ms | 18.27ms | 0.09*ms |
| 05 | V [AOT] | 1.00ms | 189.00ms | 11.50ms | 0.10*ms |
| 06 | Crystal [AOT] | 2.69ms | 107.37ms | 22.59ms | 0.14*ms |
| 07 | Go [AOT] | 3.10ms | 242.37ms | 16.16ms | 0.17*ms |
| 08 | Java [JIT] | 2.64ms | 217.88ms | 24.38ms | 0.18*ms |
| 09 | Julia [JIT] | 3.48ms | 195.45ms | 22.91ms | 0.27*ms |
| 10 | XCX 5.0a [JIT] | 5.987ms | 103.675ms | 27.481ms | 0.462ms |
| 11 | Dart [AOT] | 4.92ms | 108.02ms | 19.78ms | 0.77ms |
| 12 | Nim [AOT] | 17.50ms | 193.00ms | 19.50ms | 0.31*ms |
| 13 | Bun [JIT] | 5.35ms | 400.84ms | 32.52ms | 0.40ms |
| 14 | PyPy [JIT] | 19.47ms | 119.28ms | 101.21ms | 0.32ms |
| 15 | LuaJIT [JIT] | 6.71ms | 378.47ms | 88.69ms | 0.46*ms |
| 16 | C# [JIT] | 5.66ms | 208.82ms | 15.94ms | 5.58ms |
| 17 | Node.js [JIT] | 6.70ms | 1363.96ms | 29.42ms | 0.63ms |
| 18 | Deno [JIT] | 7.20ms | 1456.83ms | 29.03ms | 0.57ms |
| 19 | PHP [INT] | 67.54ms | 1739.70ms | 387.66ms | 1.06ms |
| 20 | Lua [INT] | 69.00ms | 2346.00ms | 531.00ms | 3.33*ms |
| 21 | Python [INT] | 96.67ms | 16573.77ms | 1045.21ms | 0.49ms |
| 22 | Ruby [INT] | 59.27ms | 20938.24ms | 557.13ms | 1.39ms |
| 23 | Erlang [JIT] | 6.00ms | 4891.00ms | 12353.50ms | 5.39*ms |
| 24 | Gleam [JIT] | 7.01ms | 6086.81ms | 10581.50ms | 8.28*ms |
| 25 | Perl [INT] | 351.03ms | 4506.39ms | 2379.04ms | 11.75*ms |
| 26 | R [INT] | 560.00ms | 11220.00ms | 860.00ms | 13.26*ms |

The ranking uses the geometric mean across all four workloads. An asterisk
marks an estimated JSON score for a runtime without a standard-library parser.
See the [benchmark sources](https://github.com/xcxlang-org/xcx-benchmarks)
and [methodology](https://github.com/xcxlang-org/xcx-benchmarks/blob/main/METHODOLOGY.md).

---

## Verifying a release

For 5.0a downloads, use the [release verification guide](documentation/tooling/release_verification.md)
to check the minisign signatures and compare the downloaded files with their
signed checksums.

---

## Core features

**Static typing** covers primitive values, dates, JSON and typed collections.

**Fibers:** cooperative coroutines with `yield`, `yield from`, and typed return values. Every HTTP handler is a fiber.

**SQLite** uses `table:` schemas and `database:` connections. Use `sync()`
to create tables and database methods to query or write rows.

**JSON as a first-class type:** raw literals `<<< {} >>>`, `.bind()`, `.set()`, `.inject()`, `.keys()`. JSON is how you talk to the outside world.

**Built-in HTTP:** client (`net.get/post/put/delete`) and server (`serve:`). Routes, handlers, CORS, and status codes, all in the language.

**Crypto and file I/O:** `crypto.hash`, `crypto.verify`, `crypto.token`, `store.read/write/append/glob/zip`.

**Terminal + interactive input:** raw mode, cursor control, non-blocking key input. Enough to build games, editors, and CLI tools.

**Collections:** `array.slice(start, end)` for subarray extraction; `.size()`, `.len()`, `.count()` as interchangeable aliases. Multiple variables of the same type can be declared in a single statement: `i: a, b = 42, c;`.

**PAX package manager** uses `xcx pax add <package>` to add a dependency
and `xcx pax install` to install the declared project dependencies.

**Configurable JIT threshold:** `xcx script.xcx --threshold=100` controls how many calls before a function is JIT-compiled. Default is 50.

---

## Building from source

Requires **Rust 1.91+** (the crate uses edition 2024).

```bash
git clone https://github.com/xcxlang-org/xcx
cd xcx
cargo build --release
```

Binary: `target/release/xcx`

Installer and Docker image build recipes live under
[packaging/](packaging/README.md). Runtime-image checking tools are documented
under [tools/docker/runtime/](tools/docker/runtime/README.md).

---

## Editor support

VS Code extension: [xcxlang-org/xcx-vscode](https://github.com/xcxlang-org/xcx-vscode)

Syntax highlighting, snippets, `.xcx` and `.pax` support.

```bash
code --install-extension xcx-vscode-1.0.0.vsix
```

---

## Documentation

- [Documentation index](documentation/README.md) and [online docs](https://xcxlang.com)
- [CLI and interactive shell](documentation/cli-reference/README.md)
- [Docker and application export](documentation/deployment/README.md)
- [PAX package manager](documentation/tooling/pax_manual.md)
- [Offline error reference](documentation/tooling/explainer.md)
- [Changes by release](documentation/changelogs/README.md)

### Language

Start with the [language reference](documentation/README.md#language-reference).
[Translations](https://github.com/xcxlang-org/xcx-docs) cover XCX 3.1.

### Compiler internals

See the [compiler architecture](documentation/compiler/README.md) and
[contribution guide](CONTRIBUTING.md).

---

## License

Apache 2.0 - see [LICENSE.txt](packaging/windows/resources/LICENSE.txt)
