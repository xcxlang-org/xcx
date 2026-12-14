# HIR inlining

`src/hir/pass.rs` builds an `InlinePlan` for up to three rounds. Each round expands eligible calls in the previous version of a function. `inline_policy.rs` checks call-site context, callee cost and direct recursion. Calls in loop bodies and calls involving fiber definitions are excluded. Loop conditions and range expressions are considered in the enclosing context. Directly recursive functions have a smaller cost limit and fewer expansion rounds.

`inline.rs` remaps the substituted body's local indices. Argument initializers are evaluated in the original call order. A substituted call becomes an `InlineBlock` at the original call site, so branch conditions and short-circuit evaluation retain their execution order.

The emitter first tries the complete inline plan. If it exceeds the register budget, it tries groups of call sites and splits groups that do not fit. A site that cannot fit remains an ordinary call. Capacity probes discard temporary constants and callable entries. Other compilation errors propagate.

`--no-inline` disables the plan. It does not change the inliner's eligibility rules or the bytecode register limit.
