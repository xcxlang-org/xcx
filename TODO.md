
[ ] Generics
[ ] Higher-order functions / lambdas
- [ ] **[DESIGN → 5.1a candidate] Recovery arms (`on halt.level`) beyond fibers** — ratified as a deliberate non-goal for 5.0a (2026-09-26, maintainer): arms stay fiber-tail-only, as scoped in `xcx-ideas/error-recovery`. Main-level / function-level arms would change the language model (function-level = try/catch everywhere, main-level = re-ratify the boundary/tally contract pinned by the F14/F15 fixtures) — deferred to **5.1a** (maintainer: "raczej 5.1a", possibly 5.0b if demand appears). Requires its own concept document before any implementation.

---

## Design decision — pending maintainer (2026-09-09)

- [x] **JIT seed type-inference: sound version kept — RESOLVED (maintainer accepted 2026-09-09).**
  `infer_param_types` (`src/jit/type_inference.rs`) propagates an
  arithmetic op's destination type back onto its unknown source
  registers — it can theoretically poison a string register as Int/Float
  and let an unchecked JIT specialization consume it. A sound rewrite
  (derive destination from operands only) was benchmarked with a
  5-vs-5 interleaved protocol (2026-09-09 evening): sieve medians
  old 42.06 ms vs sound 44.60 ms — a possible ~6% cost that is **not
  statistically separable from the machine's ±8% noise** (spreads
  overlap; an earlier "+40%" claim was an artifact of a loaded machine).
  The sound version is kept in the code; fib/lcg/json/loop are in band.
  Sieve's true quiet-machine baseline is ~36–38 ms; re-measure there
  before drawing further conclusions. **Maintainer accepted the possible
  small sieve cost in exchange for closing the unsoundness.**

- [x] **Fiber iteration protocols are divergent — RESOLVED (2026-09-11, maintainer chose Option A: the asymmetry is intentional, no unification).**
  `for` over a fiber delivers the fiber's `return` value as the final
  iteration item (codified by `tests/parity/lang_parity.rs::parity_fibers`,
  rationale: functions_fibers.md's `while (!isDone()) { next() }`
  equivalence). The `yield from` desugaring instead SKIPS the sub-fiber's
  completion value (post-`Next` `isDone` guard in
  `src/compiler/compile_fiber.rs`; matches the functions_fibers.md
  yield-from example where `count`'s `return 0` never surfaces).
  Consequence: `fiber limited(...) { ... return 99; }` iterated with `for`
  prints `99` as a last item. Both behaviors are now explicitly documented
  in `documentation/language/functions_fibers.md` (notes in the
  "for Loop over a Fiber" and "yield from (Delegation)" sections); the
  divergence mirrors Python's `yield from` semantics. No code or test
  changes.
  See changelog 4.4 `[WONTFIX → design decision]`.

---

## Carried over — 4.5 / 5.0a candidates

- [x] **[PERF] `array:b` fast-path (sieve)** — RE-AUDITED (2026-09-11): the "full MethodCall dispatch per element" premise is **outdated** — `sieve.get` / `sieve.update` on `array:b` already take the JIT-inline bounds-check + direct byte load/store paths (BoolArray arms in `emit_method_call`, FFI only on OOB). Phase-measured sieve 10M: push (10M×FFI) ~29 ms — outside official timing; update+get sieve phase ~30 ms (good mode) / ~51 ms (bad mode — the loop-layout lottery); count phase ~10.2 ms ≈ 1 ns/get. Remaining gap to Java (26.8 ms) = per-element MethodCall shape + push phase + layout bimodality — the full fix (dedicated fused opcodes) stays **4.5 / 5.0a** as deferred.
- [ ] **[PERF] Interprocedural parameter typing in JIT** — candidate for **4.5 / 5.0a**: propagate argument types from call sites into callee chunks so the type lattice starts with real facts instead of `Unknown`. Would remove the need for the seed's intentional fact-invention (see resolved decision above) and may unlock additional int/float specializations. Deferred by maintainer (2026-09-09).
- [ ] **[BENCH] Diagnozować dryf między-sesyjny benchmarków** (fib 10.56 oficjalnie vs 10.94–11.2 przy spokojnej maszynie; sieve 64–92 ms w późniejszych runach) — wykluczyć termikę/plan zasilania/Defender skanujący świeże binarki po rebuildzie.
- [x] **[DESIGN → PLAN RATIFIED 2026-09-18] HTTP concurrent handler state — sync-code / async-run (fibers M:N over isolated VM workers).**
  Kierunek zatwierdzony przez maintainera: XCX nie kopiuje PHP-FPM ani
  Go — docelowo **kod synchroniczny, wykonanie współbieżne**: request =
  fiber w puli izolowanych instancji VM (shared-nothing, per-request
  świeży globals-snapshot), blokujące builtiny (`net.call`, `database:`,
  `wait`) są punktami zawieszenia fibera, jawnie współdzielony stan
  tylko przez zaprojektowane builtiny (`database:`, `store:`, przyszły
  `cache:`), structured concurrency dla jawnego fan-outu. Fazy: P1 pula
  workerów (kandydat do 5.0a, `workers` = rozmiar puli, default 1), P2
  fiber-per-request + suspend w builtinach (5.0b), P3 `cache:` + scoped
  spawn, P4 pełne async I/O (IOCP/epoll).
  - **P1 ZROBIONE (2026-09-25, 5.0a):** `workers` = realny rozmiar puli
    (default 1 = ścieżka legacy 1:1), requesty równolegle na forkach
    globals per request, kolejka 256 z backpressure `503` +
    `Retry-After`.
  - **P2 (fiber-per-request + punkty zawieszenia) — KANDYDAT DO 5.0A
    (maintainer, 2026-09-25).** Zero nowej składni (suspendy są
    niewidoczne dla użytkownika), więc dopuszczalna w oknie 5.0a pod
    warunkami: (1) wyłącznie profesjonalna implementacja — protokół
    zawieszenia (`suspend`/`resume`) zaprojektowany na papierze z
    regułami interakcji (halt w zawieszonej fiberze, tally przez
    wznowienia, timeout jako suspend z deadline, user-fibry w
    handlerze, shutdown) i testy kontraktowe PISANE PRZED kodem;
    (2) decyzja o trybie wykonania request-fibr: (a) interpretowane
    (mieści się w oknie; handler CPU-heavy wolniejszy 10–50× —
    udokumentowane i zmierzone) vs (b) JIT-safepoints (projekt
    miesięczny, odkleja release); (3) ratyfikacja polityki stacków
    request-fiber. Bez decyzji (a)/(b) P2 zostaje w 5.0b.

---

## in xcx 5.0
- [x] **[DESIGN/BREAKING] Map path-key semantics — ZROBIONE (ratyfikacja (a) 2026-09-16, implementacja tego samego dnia).**
  Klucze mapy SĄ ZAWSZE LITERALNE — gałąź path usunięta z runtime map,
  zagnieżdżony dostęp pozostaje w typie `json`, `inject(path, ...)`
  zostaje (jawny parametr API). Fixture MIN-28, finalna reguła w
  `collections.md`, wpis [BREAKING] w changelogu 5.0a.
- [x] **[RAM] Wyciek pamięci `json.parse` w trybie JIT — NAPRAWIONE (2026-09-17, JIT ownership Option A: `release_local` + per-ip pointer gate; worklista analizy była ślepa za pierwszą niezmienioną krawędzią, pętle nie były analizowane).** Regresja przypięta testem `tests/e2e/json_parse_loop_ram.rs` (2000 × ~1 MB, sufit 200 MB, peak < 120 MB). Reweryfikacja 2026-09-18 na release buildzie: peak 51 MB JIT / 27 MB `--no-jit` (przed naprawą ~2.3 GB). Szczegóły: `bugs/2026-09-06_json_parse_memory_leak.md`.
- [x] **[DESIGN/BREAKING] Średniki blokowe znikają w 5.0 — ZROBIONE (2026-09-18).** Parser twardy ([S112], `reject_block_semicolon`), korpus zmigrowany, oficjalny skrypt `tools/migrate_block_semicolons/` w 5.0a, negatywne fixtury MIN-26/MIN-28, dokumentacja językowa i kompilatorowa dosprzątnięta do stylu bare (2026-09-18, commit `ca13ecb`). Zasada R2 „klamra nigdy nie bierze średnika"; średnik wyłącznie separatorem instrukcji płaskich i deklaracji z `=` (bez ASI — zamknięte).
- [x] `serve:` block: configurable request body limit (`max_body`, bytes; default 10 MB) — **ZROBIONE.** Limit czytany z bloku `serve:` i egzekwowany przed handlerem (413 na Content-Length i na chunked). Testy istnieją i pokrywają ścieżkę konfigurowalną: `tests/e2e/serve_max_body.rs` (3 testy: serwer z `max_body = 64`, odrzucenie 413 obiema ścieżkami, kontrola poniżej limitu).
- [ ] **PRAWIE GOTOWE (2026-09-18, per maintainer)** Release security: checksums (nie tylko SHA-256) + podpisywanie wydań — weryfikowalność zanim będzie marketing. Pozostaje wykonanie kroku release'owego: faktyczne wygenerowanie sum i podpisów przy każdym wydaniu (proces po stronie maintainera).

---

## Docker deployment — remaining 5.0a phase 6 (2026-10-30)

Phases 1–5 are implemented. Phase 6 has library command orchestration and
local Windows generated-application evidence; the release gate remains open.
The executable does not yet expose `xcx deploy docker`.

- [x] **Runtime archive builders.** Native PowerShell/Bash builders under
  `packaging/docker/runtime/` build, save/compress, import and qualify an image
  before publishing its `.tar.gz`. Local amd64 checks are implemented;
  native ARM64 execution and the revised GitHub workflow remain pending.
- [ ] **Release archive integration.** Adapt runtime selection and generated
  builds to use images distributed through the existing GitHub Release,
  without requiring a registry. Implement and test archive import, content
  identity and platform verification in the generator. Artifact names:
  `xcx-runtime-5.0a-linux-amd64.tar.gz` and
  `xcx-runtime-5.0a-linux-arm64.tar.gz`. Archive creation and standard Docker
  import are implemented; generator integration remains unfinished.
- [ ] **Public CLI integration.** Connect native argument dispatch, help,
  diagnostics and exit behavior to the existing deployment library only
  when the runtime distribution and qualification gates are satisfied.
- [ ] **Remaining platform qualification.** Verify native macOS ARM64
  generator/runtime behavior, Linux ARM64 images, Apple Silicon Docker
  Desktop and the complete Linux container workflow. Record actual native
  architecture, engine versions and image identities; emulation is not
  qualification. Recheck the final release images on the required hosts.
- [ ] **Native Linux ARM64 release gate.** Run the architecture matrix in
  `.github/workflows/build-linux.yml` and qualify the matching installer.
  Linux installer archives now carry `amd64`/`arm64` in their filenames.
  PAX binary self-upgrade still chooses a Linux asset by OS only; add explicit
  architecture selection before enabling ARM64 self-upgrade. Workflow/package
  preparation does not change the PAX implementation.
- [ ] **Release acceptance and packaging.** Complete release-mode checks
  and the maintainer-run benchmark comparison with `baseline.md`. Produce
  the qualified runtime archives, include them in the existing SHA-256 and
  SHA-512 sheets, and sign the sheets with the existing release process.
  Update operator instructions and CLI documentation to the final workflow.

Relevant files:

- [Deployment design](xcx-ideas/deployment/docker-design.md) and
  [implementation architecture, including the six phases](xcx-ideas/deployment/docker-implementation.md).
- [Current export API and CLI availability](documentation/deployment/export/README.md).
- [Runtime image contents and build inputs](documentation/deployment/docker/runtime-image.md).
- [Runtime archive builders and release upload steps](packaging/docker/runtime/README.md).
- [Platform checks and recorded qualification](documentation/deployment/docker/qualification.md).
- [Release checksums and signatures](documentation/tooling/release_verification.md).
- [Current executable flags and subcommands](documentation/cli-reference/flags-and-subcommands.md).

The design and application-export pages still describe registry-based image
selection. Those sections must be revised when generator integration with
release archives is implemented; runtime package creation is documented above.

---

## 5.0b — hardening po audycie z 2026-10-07

- [ ] **[HARDEN] Komunikaty niezmienników w JIT** — 176 miejsc
  `declare_function`/flag `.set()` na stałych literałach
  (`symbols/registry.rs`, `builder.rs`) + 2 redundantne unwrapy
  (`emit_call.rs:86,194`) + `compiler_body.rs:101` → przejście
  `expect("invariant: …")`. Zero pracy behawioralnej (audyt: wszystkie N).
- [ ] **[HARDEN] Komunikaty niezmienników frontendy/hir/compiler** — 38
  miejsc N (loop_stack pop pushujących w tej samej wizycie,
  Some-guardowane arm, gwarancje parsera) + 1 C (repl flush).
- [ ] **[DESIGN] row_cache przeprojektowanie** — cache kluczowany
  `Arc::as_ptr` przeżywa swoje tabele (staleness/ABA bezpieczne od fazy 1,
  ale mogą serwować wartości martwej tabeli); redesign na id/Weak-keyed.
- [ ] **[SEMA] Diagnostyka zduplikowanych kolumn w table literal** —
  `position()` cicho rozwiązuje duplikat na pierwszy indeks
  (zapisane w audycie, panic-safe, cicha błędna semantyka).
- [ ] **[TOOLING] Pokrycie + fuzzing w CI** — llvm-cov jako pomiar
  pokrycia; docelowo cargo-fuzz na lexer/parser/sema obok deterministycznego
  soaka `tests/fuzz_soak.rs` (który zostaje na stałe w gate).
- [ ] **[REPO] Decyzje pre-release** — co z internal plikami w publicznym
  repo (AGENTS.md z kryptonimem, `bugs/`, `GITHUB_ISSUES_DRAFT.md`),
  pierwszy git tag dla 5.0a, sprzątnięcie `src/probeA.xcx` / `temp/`.

---

## Do przemyślenia — pakiet ergonomiki (2026-10-09, dyskusja o finalnym zakresie 5.0a)

Maintainer ocenił 5.0a jako za lekki na porządny major; pakiet ma dospęść
wagą bez łamania kompatybilności. Pełne propozycje:
`PRIVATE/xcx-ideas/ergonomics-package/` (po jednym pliku na featur,
z regułami do decyzji).

- [ ] **`halt.fatal @code N`** — atrybut kodu wyjścia; zatwierdzone
  koncepcyjnie, implementacja później. Testy kontraktowe już napisane
  i stagowane (NIEpodpięte): `tests/e2e/halt_exit_code.rs`. Otwarte
  kwestie: zakres N (propozycja 1..=255), `@code` na `halt.error`
  (propozycja: nie), computed expressions (propozycja: tylko literały).
- [ ] **Interpolacja stringów** `s"Hello {name}"` — największa ściana
  ergonomiki; parser + lowering do konkatenacji.
- [ ] **`for item in json_array`** — domyka iterację tablic json
  (dziś while + get); rozszerzenie maszynerii `for k, v`.
- [ ] **Ternary** `cond ? a : b` — sprawdzić kolizję `?` w lexerze;
  short-circuit jak AND/OR.
- [ ] **`defer`** — sprzątanie na wyjściu z funkcji (normalne, return,
  unwind przez halt); LIFO; scope = funkcja w pierwszej wersji.
- [ ] **Paritet metod json↔array:T** — `find`/`contains`/`sort`/
  `reverse`/`insert`/`update` na jsonowych tablicach; semantyka
  porównań json do decyzji (deep equality = osobna większa decyzja).
