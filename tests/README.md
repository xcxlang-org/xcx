# Tests

The XCX compiler test corpus. Run everything with:

```sh
cargo test --release
```

A single suite: `cargo test --release --test <name>` (e.g. `--test e2e`,
`--test spec_scenarios`).

## Layout

- **`e2e/`** — end-to-end tests: every test spawns the real `xcx` binary and
  asserts on exit codes, stdout/stderr, or real network/HTTP behavior.
  `main.rs` declares the modules; add a file here and a `mod` line.
- **`cli_tests/`** — numbered `.xcx` scenario fixtures grouped by area
  (`collections`, `database`, `fibers`, `diagnostics`, …). Discovered
  automatically by `spec_scenarios.rs`; fixtures that must fail to compile
  carry a `--- Runner: expect_compile_error` header. `runner.py` is the
  legacy Python driver, kept for reference only.
- **`rust_harness/`** — `.xcx` fixture trees (`edge_cases`, `features`,
  `core`, `sql`, …) executed by `xcx_runner.rs`, which parses, checks,
  compiles and runs each fixture in-process.
- **`parity/`** — JIT vs interpreter behavioral parity (`lang_parity.rs`).
- **`contracts/`** — runtime behavior contracts (`json_contract.rs`).
- **`perf/`** — performance guards (`perf_guards.rs`).
- **`common/`** — helpers shared by the Rust suites.

Top-level suites: `spec_scenarios.rs` (CLI scenarios), `xcx_runner.rs`
(harness aggregation), `differential_parity.rs`, `jit_symbol_parity.rs`,
`halt_top_level_exit.rs`, `span_attribution.rs`, `docs_consistency.rs`
(guards that claims in `documentation/language/*.md` have a real
implementation — each test names the document it protects), `zz_summary.rs`
(suite totals).

## Rules

- Existing `.xcx` fixtures are frozen: add new files, never edit existing
  ones. A failing fixture means the compiler is wrong.
- Database fixtures write into a temporary `tests_tmp/` directory created by
  the harness.
