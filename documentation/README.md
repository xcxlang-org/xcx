# XCX documentation

Documentation for XCX 5.0a. Start with [installation and a first program](../README.md#getting-started).

Upgrading an existing project? See [Migrate from XCX 4.4.1 to 5.0a](migration_4_4_1_to_5_0a.md).

## CLI reference

- [Overview and command syntax](cli-reference/README.md).
- [Flags and subcommands](cli-reference/flags-and-subcommands.md).
- [REPL shell](cli-reference/repl-shell.md).

## Deployment

- [Deployment overview](deployment/README.md).
- [Deploy with `xcx deploy docker`](deployment/docker/README.md).
- [Run an application with Docker Compose](deployment/docker/running-apps.md).
- [Export a bundle from Rust](deployment/export/README.md).

## Language reference

Unless a section explicitly states an execution-specific limitation, these
language rules apply both with the JIT enabled and with `--no-jit`.
See [Known issues](known_issues.md) for confirmed defects affecting valid programs.

- [Syntax Basics](language/syntax.md): Comments, identifiers, and blocks.
- [Variables & Constants](language/variables.md): Declarations, reassignment, and shadowing.
- [Data Types](language/types.md): Simple types, complex types, and casting.
- [Operators](language/operators.md): Arithmetic, string, logic, comparison, and sets.
- [Control Flow](language/control_flow.md): Conditionals and loops.
- [Pattern Matching](language/match.md): Match statements and expressions.
- [Functions & Fibers](language/functions_fibers.md): Subroutines, coroutines, and delegation.
- [Collections](language/collections.md): Arrays, Sets, Maps, and Tables (Relational).
- [JSON & HTTP](language/json_http.md): Data interchange, networking, and safety.
- [SQLite](language/database.md) for schemas, queries and transactions.
- [SMTP mail](language/mail.md) for mailers, templates and message limits.
- [Date & Time](language/dates.md): Creation, fields, and formatting.
- [I/O & Terminal](language/io_terminal.md): Input, output, delays, and system commands.
- [String Methods](language/string_methods.md): Comprehensive list of string utilities.
- [Error Handling](language/errors_halt.md): Halt levels (alert, error, fatal).
- [Standard Library](language/library_modules.md): Built-in modules (`crypto`, `store`, `env`).

## Compiler internals

Technical descriptions of the XCX frontend, compiler, JIT and VM.

- **[Compiler Architecture Index](compiler/README.md):** Main entry point for the XCX compiler technical documentation.
  - [Frontend Syntax](compiler/frontend/): Lexing, parsing, and AST specifications.
  - [Source Loading](compiler/frontend/source_loading.md): Shared source admission, include provenance and project inspection.
  - [Semantic Analysis](compiler/sema/): Type checking and scoping validators.
  - [Compiler Code Gen](compiler/compiler/): Register mapping and VM bytecode translation.
  - [HIR Pipeline](compiler/hir/): High-level IR lowering, inlining, and compiler passes.
  - [JIT Engine](compiler/jit/): Cranelift method (per-function) compilation and NaN-boxing.
  - [Virtual Machine](compiler/vm/): Bytecode execution interpreter loop and heap values.
  - [Runtime Services](compiler/runtime/): Linked collection APIs and FFI linkages.
  - [Diagnostics Gutter](compiler/diagnostics/): Spans, Severity types, and formatted errors.
  - [Interactive Shell](compiler/repl/): Persistent REPL workspace logic.

## Tooling

Guides for the XCX ecosystem tools.

- [PAX Manual](tooling/pax_manual.md): Package management and project structure.
- [Explainer](tooling/explainer.md): Offline error code reference utility.
- [Release Verification](tooling/release_verification.md): Signed checksums for distributed XCX artifacts, separate from application deployment.

---
*Documentation Version: 5.0a*
