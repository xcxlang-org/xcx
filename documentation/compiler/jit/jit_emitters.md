# Native instruction emitters

The dispatcher in `src/jit/compiler_method/compiler_body.rs` maps bytecode to Cranelift IR. Helpers are split by operation family.

| Source | Responsibility |
|---|---|
| `emit_arith.rs`, `compiler_method/ops_arith_cmp.rs` | Arithmetic, comparisons and typed fast paths. |
| `emit_control.rs`, `emit_call.rs`, `compiler_method/ops_control.rs` | Branches, calls, return and native control flow. |
| `emit_load_store.rs`, `compiler_method/ops_load_store.rs` | Local and global access, structured members and string updates. |
| `emit_method_call.rs`, `emit_object.rs` | Method dispatch and object operations. |
| `emit_halt.rs` | Halt reporting and propagation. |
| `compiler_method/ops_json_net.rs`, `ops_mail.rs`, `ops_terminal.rs` | Calls into JSON, networking, mail and terminal services. |

Emitters use direct native operations where types and ownership permit. Otherwise they call registered Rust helpers. Method calls use the VM's receiver and argument layout. Native calls preserve the result's ownership and transfer failures through the executor halt protocol.
