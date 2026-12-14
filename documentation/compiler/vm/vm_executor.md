# VM execution

`src/vm/core/vm.rs` owns the global value slots, JIT, pooled register stacks and VM-scoped services. A `SharedContext` supplies constants, callable chunks and an optional HTTP request handle. `VM::run_compiled` takes the compiler's owned program product.

## Interpreter frames

`src/vm/core/executor.rs` owns execution of a frame, including its register stack, call depth, source spans and pending halt. Each chunk's register requirement determines the frame size. The call-depth limit is 800 and applies to physical frames. Call dispatch uses native code when a suitable compiled entry is available. The interpreter dispatches other instructions through `src/vm/core/step`.

The executor also tracks the active interpreter and JIT context through guards so runtime services can report a failure against the correct frame. When entering native code, it provides the constant pool, registers, global storage and execution state described by the [JIT ABI](../jit/jit_core.md).

## Failure and isolation

`OpResult` distinguishes continuation, return, suspension and halt. A pending halt can transfer execution to a matching landing pad recorded in the chunk. Entering the landing pad clears the pending signal so the arm can execute while retaining the halt payload. `HaltRecover` clears the payload and removes the recovered error from the VM's error count. An unhandled failure reaches the script or request boundary.

An HTTP request that reaches execution forks a snapshot of the VM globals. The hooks and handler run in one `ExecutionSession` using that snapshot. `src/vm/core/request_snapshot.rs` copies mutable collections, rows and fibers while preserving their aliases within the snapshot. Strings and database and mail handles are retained. SQL-backed table copies still use the same SQLite connection. Compiled native code and VM services are shared across sessions. See [runtime services](../runtime/runtime_services.md) for the request pipeline.

`src/runtime/shutdown.rs` coordinates shutdown. Interpreter execution polls the VM shutdown flag, and native execution observes it through its ABI.
