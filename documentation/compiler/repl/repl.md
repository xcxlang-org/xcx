# REPL session and input

`src/repl/repl.rs` runs each submission with a persistent VM, symbol table, callable signatures, string interner and submission compiler. The parser and checker stage changes for the submission. After compilation succeeds, the REPL commits its new definitions and executes the new entry chunk. Existing globals and callable indices remain available to later submissions, including a fiber that has been suspended.

A parse, semantic or bytecode compilation failure discards the proposed definitions. Execution starts after definitions are committed. A runtime halt can interrupt the submission with earlier mutations and I/O already applied.

`src/repl/repl.rs` passes the parsed submission directly to the checker. The file runner invokes include expansion between those stages.

`src/repl/input.rs` provides the multiline editor. `!exec` submits the buffer. `src/repl/presentation.rs` chooses interactive or redirected presentation, and `highlighter.rs` handles styling. Non-interactive input is read one line at a time.

`!help` shows commands, editor controls and an example. `!jit` reports native compilation settings. `!reset` replaces the VM and clears definitions while carrying over script arguments and JIT settings. `!clear` clears an interactive terminal and `!exit` ends the REPL.
