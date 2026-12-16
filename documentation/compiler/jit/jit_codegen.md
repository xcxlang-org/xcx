# Register analysis and code generation

`src/jit/compiler_method/compiler_body.rs` prepares bytecode analysis and emits Cranelift blocks. `src/jit/codegen_ctx.rs` maps VM register slots to Cranelift state, tracks dirty values and coordinates spilling and reloading around calls and control-flow edges.

`src/jit/type_inference.rs` seeds parameter types from the chunk signature and propagates type information across bytecode. `src/jit/analysis` tracks local reads and initialization, heap-capable registers, scalar lifetimes, ranges and global accesses. The global analysis follows callable dependencies so native callers can account for the globals a callee may change.

`analysis/liveness.rs` computes live local registers across branches and loop
backedges. At a block transition, cached local-memory synchronization is
invalidated. Before a helper reads local slots, spilling synchronizes the
live values for the current instruction as well as newly written registers.
Stores emitted on a different control-flow path do not establish memory validity.

Known scalar types let the emitter use specialized operations. Heap-capable values follow the VM's explicit retain and release rules. Fallible operations preserve the executor's pending halt state across the native boundary. `analysis/loop_headers.rs` identifies native loop headers for alignment using Cranelift's emitted control-flow information.
