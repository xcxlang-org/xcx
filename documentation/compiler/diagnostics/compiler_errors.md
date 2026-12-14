# Compiler and runtime diagnostics

## Source diagnostics

`src/error/span.rs` identifies the source file, line, column and span length. A `Diagnostic` carries a message, span and severity. `Reporter` formats source excerpts. `DiagnosticCollector` supports bounded diagnostics for callers that inspect source without executing it.

`src/frontend/lexer` records lexical errors such as unsupported C-style comments and out-of-range literals. `src/frontend/parser` reports syntax diagnostics and synchronizes at statement boundaries. `src/frontend/parser/expander.rs` resolves includes after parsing, detects cycles and preserves spans for included files. See [source loading](../frontend/source_loading.md) for admission policies.

`src/sema/error/error_kind.rs` turns semantic errors into diagnostics. Bytecode emission can also fail, for example with S119 if a callable requires more than the available registers. `src/compiler/error.rs` carries compilation errors with optional source spans.

## Runtime failures

`src/vm/core/executor.rs` owns failure propagation and finds the active frame's halt landing pads. Runtime helpers record failures on the active executor, including failures from machine code. A recoverable fault propagates until a matching `on halt.error` arm handles it or the execution boundary reports it. A fatal arm can run cleanup before termination. The HTTP server contains request failures at the request boundary and returns 500 if a response has yet to be sent.

The call-depth limit is 800 frames. An unhandled failure makes CLI execution exit with a failure status. See [Errors and halt](../../language/errors_halt.md) for the public error codes and recovery rules.
