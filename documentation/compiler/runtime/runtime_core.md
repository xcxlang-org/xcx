# Runtime dispatch and lifecycle

`src/runtime/builtin/mod.rs` declares native services. The bytecode interpreter dispatches operations through `src/vm/core/step` and `src/vm/core/dispatch.rs`. The latter selects method implementations from the receiver's runtime tag. See [runtime services](runtime_services.md), [collections and databases](runtime_collections.md) and [mail](runtime_mail.md).

## Native calls

`src/jit/symbols` declares the symbols available to Cranelift. `src/runtime/ffi_helpers` and `src/vm/core/jit_helpers.rs` implement native entry points. Several services also expose their own FFI entry points. Helpers pass the two words of a VM `Value` as payload and tag or pass pointers to value slots. Operations with known primitive return types may return the primitive directly.

Runtime failures use the active executor's halt state. Native fallible paths poll that state before continuing or returning to the VM. Frame recovery and diagnostics use the [executor's halt protocol](../vm/vm_executor.md).

## VM-owned services

`src/runtime/network.rs` starts a single-threaded Tokio driver on demand on a dedicated thread for each VM. The interpreter and JIT use synchronous entry points that submit owned work and wait for its result. Separate HTTP and SMTP permit pools reject work immediately when their respective limits are reached. Synchronous submissions from the driver thread are rejected to prevent self-waiting. VM shutdown stops and joins the driver. HTTP connection pools and mail quota, file and memory state are held by the VM.

## Shutdown and process resources

`src/runtime/shutdown.rs` stops accepting HTTP requests after the first shutdown signal. Active servers have 20 seconds by default to drain admitted work. `XCX_SHUTDOWN_GRACE_MS` configures that interval. When the grace period expires, the runtime cancels execution and discards queued requests. A second signal or expiration of the five-second cancellation window forces process exit.

`src/runtime/child_process.rs` manages captured and terminal-attached subprocesses and their cleanup. The terminal entry inherits stdin and drains stdout and stderr separately, forwarding both streams while retaining their captured bytes. On Unix, `src/runtime/child_process/foreground.rs` transfers foreground terminal ownership to the child process group and restores it afterward. The Windows path uses a job object for process lifetime management.

`src/runtime/memory.rs` exposes private committed bytes on Windows and peak resident memory on Linux, macOS and FreeBSD.
