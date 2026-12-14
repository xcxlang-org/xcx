# Native compilation and ABI

XCX uses Cranelift to compile eligible bytecode chunks into native functions. The VM stores the JIT module and a chunk holds a native entry pointer. The VM attempts to compile a script or REPL entry chunk before running it. A function without a native entry can be compiled when its call count reaches the warmup threshold. Compiling a caller can also compile its statically referenced callees before they reach that threshold. Fiber bodies execute through the interpreter.

`src/jit/compiler_method/compile.rs` coordinates native compilation and tracks active compilations to prevent recursive dependency traversal. `compiler_body.rs` analyzes and emits a chunk. An ordinary callable has a VM-facing wrapper and an inner body that receives argument payloads and tags directly. `src/jit/argument_tags.rs` checks runtime tags when the native body relies on declared parameter types. If the wrapper's guard fails, it invokes the interpreter with the original argument values.

`src/jit/abi.rs` defines the native entry convention. It passes pointers to the result, local and global values, constants, VM, executor and shutdown flag. Status `0` signals a normal return and `1` propagates a halt. `src/jit/symbols/registry.rs` and `native.rs` expose the runtime helpers used by generated code.
