# Bytecode and chunks

`src/vm/opcode/opcode.rs` defines `OpCode`, `MethodKind`, `TypeTag` and each instruction's register reads and writes. The instruction enum is the authoritative operand reference. `src/vm/opcode/chunk.rs` defines the unit of bytecode execution.

Each `Chunk` contains instructions, source spans, register count, arity and callable metadata. It also stores halt landing pads and can carry SQL predicate metadata. The JIT uses parameter types, invocation counts and a native entry pointer. The compiled program supplies constants and callable chunks.

| Instruction family | Responsibility |
|---|---|
| Loads, stores and arithmetic | Move values and compute within frame-relative registers. |
| Control flow | Branch, call, return and suspend. |
| Collections and methods | Construct values and dispatch operations. |
| Host services | Access filesystem, terminal, HTTP, cryptography and mail capabilities. |
| SQL and JSON | Prepare database objects, parse JSON and bind structured values. |

Register operands are eight-bit indices. `method_window.rs` validates method receiver and argument windows used by the emitter and VM. The JIT uses instruction register effects in its register and ownership analyses. `TypeTag` carries declared type information used by input conversion and native compilation.
