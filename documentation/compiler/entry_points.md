# Compiler entry points

`src/cli_args.rs` parses the command line. The runner recognizes help and version aliases before the entry name. For an ordinary script, execution flags can appear before the script path or after it, up to the first argument that is not a runner flag. A standalone `--` ends flag parsing and passes the remaining arguments through.

`src/main.rs` selects the REPL when no entry is given. The names `pax` and `doc` select bundled XCX scripts. The runner looks for those scripts relative to the working directory and then in the executable's ancestor directories. Arguments after a tool name go directly to that tool. An argument-free `xcx pax` adds `--help` when standard input or output is not a terminal.

## Script compilation and execution

The file entry point loads and parses the source, expands includes, and runs semantic analysis and bytecode compilation. `--no-inline` applies to this compilation path. The owned compilation result contains the entry chunk, callables and constants the VM needs.

| Mode | Result |
|---|---|
| `--check` | Compiles the script and reports diagnostics, including bytecode compilation errors such as register exhaustion. Stops before execution. |
| `--bytecode` | Prints the emitted bytecode and constants. Stops before execution. |
| Ordinary execution | Runs the compiled program on the executor thread. `--no-jit` disables native execution and `--threshold=N` configures the JIT threshold. |

See [source loading](frontend/source_loading.md), [bytecode compilation](compiler/README.md) and [REPL session state](repl/repl.md).
