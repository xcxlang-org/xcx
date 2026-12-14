# Statement checks

`src/sema/check/check_stmt.rs` dispatches validation based on the statement form. `check_decl.rs` and `check_assign.rs` enforce declaration types, constness and name binding. `check_control_flow.rs` checks conditions, loop-control placement and iteration bindings.

`check_fn.rs` and `check_fiber.rs` validate callable definitions. Function parameter names must be distinct. A `func` cannot suspend. In fibers the checker validates yielded values, typed returns and recovery arms. `return_flow.rs` checks normal completion of a typed fiber body. It follows conditional branches and match arms, recognizes literal boolean conditions and treats `while (true)` as non-fallthrough when no reachable `break` exits it. An explicit error or fatal halt ends its path. A body with a remaining fallthrough path produces S210.

`check_net_stmt.rs` checks HTTP bindings and handler references. The checker allows one terminal `serve:` statement at script level. See [HTTP](../../language/json_http.md) for the public contract.

Database operations that require suspension must be yielded in a fiber. Calls in ordinary functions execute synchronously. An unfiltered database `remove()` is rejected while checking the statement or expression that would consume it. Mail configuration and send validation are described in [Mail implementation](../runtime/runtime_mail.md).
