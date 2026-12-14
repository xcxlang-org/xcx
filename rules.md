# rules.md — working rules beyond AGENTS.md (concise; AGENTS.md wins on conflict)

## Bug handling
1. Found a bug → docs check → logic analysis → minimal repro in `temp/`. Repro fails = compiler bug → REPORT + STOP generating code. Repro passes → recheck my syntax/logic → still broken → REPORT.
2. Record in `bugs/<date>_<name>/` (repro + neutral description). Internal only.
3. Fix only on explicit per-bug go-ahead ("dobra dawaj naprawiaj" covers THAT bug). Announce the target files before starting.

## Verification
- Any claim needs proof: repro, bytecode dump, VCode, trace — never theory alone. "Masz repro czy nie?" means show it.
- Temporary instrumentation (env-gated dumps/traces) allowed mid-investigation; remove before commit, confirm with rg.
- After every compiler change: full `cargo test --release` + differential parity + PAX battery + FULL benchmark suite (not just the target bench).
- Measurements: medians + IQR over protocol runs; regression confirmed by A/B of same binary same window. Memory-bound benches (sieve) swing 2× in noisy windows; interpreter drift vs baseline = machine-state check, not a regression.
- Protocols (workspace `benchmark/` ONLY — never other dirs e.g. xcx_benchmarks; `http/` not run): main_suite + main_suite_sink 20 warmup + 80 runs; loop suite 2+8 (8+10 when hunting); func_arith 20+80.

## Hygiene
- Probes/repros live in `temp/`, never committed.
- PAX edit flow: `pax_workspace/pax` → `--check` → byte-sync to `lib/pax/src` (cmp) → battery + selftest. Deployed copy is `lib/pax`.
- Work doc in `documentation/work/` after EVERY change; delete superseded docs same pass. Numbers: `baseline.md`; targets: `current-targets.md`.
- No git without per-operation permission this session; "commit" ≠ "push". Never revert/checkout anything beyond the explicitly named files.
- TUI/keys: harness cannot drive a real console — interactive checks stay with the maintainer.
- Stop immediately on: "poczekaj", "nie implementuj", "porozmawiaj" — discuss, no code. Context compaction is announced; work docs + this file are the memory.
- Reports: short, numeric, no filler. Conversation in Polish, artifacts in English.
