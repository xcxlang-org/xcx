# Bytecode compilation

`src/compiler/compiler.rs` owns compilation from the checked AST. `globals.rs` assigns global slots and callable indices before emission. The compiler emits the script entry from the AST and normally emits functions and fibers from [HIR](../hir/README.md). The compilation result supplies the entry chunk, constants and callable chunks.

`Compiler::try_compile_owned` returns a `CompiledProgram` for `VM::run_compiled`. `constant_pool.rs` deduplicates strings and numeric constants. The entry and callable chunks share a `ProgramValues` owner for the constants and callable return defaults. Keeping a chunk alive therefore also keeps those heap references alive. Callable compilation attaches parameter types, source spans and recovery landing pads to the chunk.

`FunctionCompiler` builds an individual chunk. It tracks local registers, names and control-flow patch sites. `CompileContext` exposes the constant pool, callable registry, global declarations and interner to emitters. [Register allocation](compiler_registers.md) describes the frame layout and capacity check.

`SubmissionCompiler` uses the same entry compilation pipeline for incremental REPL input. It stages the existing tables before compiling and discards new constants and callables if emission fails. Successful submissions extend the tables so earlier chunks keep valid indices. Each submission owns the constants and return defaults added by that submission.
