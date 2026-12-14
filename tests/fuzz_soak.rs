//! Deterministic panic soak: no input may panic the pipeline.
//!
//! Two targets, both in-process for speed, both fully seeded (a failure is
//! reproducible from the printed seed):
//!
//! 1. SOURCE — mutated corpus fragments go through parse → sema → compile
//!    (which routes through the HIR path). Execution is deliberately skipped:
//!    a mutated loop construct could hang the VM, and interpreter-level input
//!    hostility is the second target's job.
//! 2. VALUES — fixed, terminating programs call builtins with hostile literal
//!    values (i64 bounds, zero, negative, empty strings). A documented halt is
//!    fine; a panic or an undocumented process exit is a finding.
//!
//! A panic aborts the soak with the seed and the offending input.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;
use xcx::compiler::compiler::Compiler as XCXCompiler;
use xcx::frontend::parser::Parser;
use xcx::frontend::parser::expander::Expander;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::core::vm::VM;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    fn xorshift(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.xorshift() % n as u64) as usize
    }
}

const SOURCE_SEED: u64 = 0x5C_5A_00_01;

const CORPUS: &[&str] = &[
    "i: x = 1 + 2 * 3;",
    "s: name = \"world\" + s(42);",
    "b: ok = (1 < 2) AND NOT (3 == 4);",
    "f: pi = 3.14 / 0.0;",
    "array:i: nums = {5, 2, 8};\nnums.sort();\ni: v = nums.get(0);",
    "array:s: t = {\"a\", \"b\"};\nt.push(\"c\");\ns: u = t.pop();",
    "map:s: m = {\"k\": \"v\"};\nm.set(\"a\", \"b\");\ns: x = m.get(\"k\");",
    "set:i: s = {1, 2, 3};\ns.push(4);",
    "json: cfg <<< {\"a\": [1, 2, {\"b\": null}], \"c\": \"d\"} >>>;\n>! cfg.get(\"a\").get(1);",
    "json: j <<< [] >>>;\nj.set(\"[0]\", 7);",
    "for i in 1..10 step 2 {\n    >! s(i);\n}",
    "for k, v in {\"x\": 1, \"y\": 2} {\n    >! k + s(v);\n}",
    "i: n = 0;\nwhile n < 5 {\n    n = n + 1;\n    if n == 3 { continue; }\n}",
    "func add(a, b) { return a + b; }\n>! s(add(1, 2));",
    "func fib(n) { if n < 2 { return n; } return fib(n-1) + fib(n-2); }\n>! s(fib(10));",
    "match 5 { 1 => { >! \"one\"; } 5 => { >! \"five\"; } else => { >! \"other\"; } }",
    "date: d = date(\"2024-12-25\");\n>! s(d.year);",
    "date: n = date.now();\ndate: t = n + 9223372036854775807;",
    "table: users {\n    columns = [\n        id :: i @auto,\n        name :: s\n    ]\n    rows = [\n        (\"Alice\", 30)\n    ]\n}\ntable: adults = users.where(name == \"Alice\");",
    "s: txt = \"a,b,c\".split(\",\").get(1);",
    "i: idx = \"hello\".indexOf(\"l\");",
    "s: rep = \"ab\".replace(\"a\", \"c\", 2);",
    "fiber gen(-> i) {\n    yield 1;\n    yield 2;\n}\nfor v in gen.run() {\n    >! s(v);\n}",
    "const MAX = 100;\n>! s(MAX);",
    "i: big = 9223372036854775807 + 1;",
    "s: pad = \"x\".repeat(3);",
    ">! s(1) + s(2.5) + s(true) + s(nil);",
    "array:json: jarr = {<<< {\"x\": 1} >>>};\n>! s(jarr.size());",
];

fn run_pipeline(input: &str) -> Result<(), String> {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut parser = Parser::new(input);
        let mut program = parser.parse_program();
        let mut interner = parser.into_interner();
        let mut checker = Checker::new(&interner);
        let mut symbols = SymbolTable::new();
        let errors = checker.check(&mut program, &mut symbols);
        if !errors.is_empty() {
            return;
        }
        let mut compiler = XCXCompiler::new();
        let (_chunk, _constants, _functions) = compiler.compile(&program, &mut interner);
    }));
    match result {
        Ok(()) => Ok(()),
        Err(_) => Err(input.to_string()),
    }
}

fn run_program(input: &str) -> Result<(), String> {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut parser = Parser::new(input);
        let program = parser.parse_program();
        if parser.has_error {
            return Err("Parser rejected the value sample".to_owned());
        }
        let mut interner = parser.into_interner();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut program = Expander::new(&mut interner).expand(program, root)
            .map_err(|error| format!("Source expansion rejected the value sample: {error}"))?;
        let mut checker = Checker::new(&interner);
        let mut symbols = SymbolTable::new();
        let errors = checker.check(&mut program, &mut symbols);
        if !errors.is_empty() {
            return Err(format!("Semantic analysis rejected the value sample: {errors:#?}"));
        }
        let compiled = XCXCompiler::new().try_compile_owned(&program, &mut interner)
            .map_err(|error| format!("Compilation rejected the value sample: {error}"))?;
        let vm = Arc::new(VM::new());
        vm.run_compiled(compiled);
        Ok(())
    }));
    match result {
        Ok(result) => result,
        Err(_) => Err("Compiler or runtime panicked on the value sample".to_owned()),
    }
}

fn mutate(rng: &mut Rng, bytes: &[u8], soup: &[u8]) -> Vec<u8> {
    let mut v = bytes.to_vec();
    if v.is_empty() {
        v.push(b'i');
    }
    let pos = rng.below(v.len());
    match rng.below(8) {
        0 => v[pos] = (rng.xorshift() & 0xFF) as u8,
        1 => v.insert(pos, (rng.xorshift() & 0xFF) as u8),
        2 => {
            v.remove(pos);
        }
        3 => {
            let len = 1 + rng.below(32.min(v.len()));
            let start = rng.below(v.len().saturating_sub(len) + 1);
            let chunk: Vec<u8> = v[start..start + len].to_vec();
            let at = rng.below(v.len());
            for (i, b) in chunk.iter().enumerate() {
                v.insert(at + i, *b);
            }
        }
        4 => {
            let other = rng.below(v.len());
            v.swap(pos, other);
        }
        5 => v.truncate(pos),
        6 => {
            let n = 1 + rng.below(16);
            for _ in 0..n {
                v.insert(rng.below(v.len() + 1), soup[rng.below(soup.len())]);
            }
        }
        _ => {
            let n = 1 + rng.below(8);
            for _ in 0..n {
                let p = rng.below(v.len());
                v[p] = soup[rng.below(soup.len())];
            }
        }
    }
    v
}

const SOUP: &[u8] = b"{}()[]<>;:,.\n\t \"'`0123456789abcxyzABCXYZ+-*/%=!&|~^_?#@$\\<<<>>>..";

const HOSTILE: &[&str] = &[
    "0",
    "1",
    "-1",
    "2",
    "9223372036854775807",
    "-9223372036854775807",
    "4611686018427387904",
];

const VALUE_TEMPLATES: &[&str] = &[
    "date: d = date(\"2024-01-01\") + A;\ndate: e = d - B;\n>! s(e.year);",
    "s: t = \"abcdefgh\";\ns: r = t.slice(A, B);",
    "s: t = \"abcdefgh\";\ni: position = t.indexOf(s(A));",
    "s: t = \"abcdefgh\";\ns: r = t.replace(\"cd\", s(A));",
    "s: t = \"abcdefgh\";\narray:s: p = t.split(\",\");\n>! s(p.size());",
    "array:i: a = {1, 2, 3};\ni: v = a.get(A);",
    "array:i: a = {1, 2, 3};\na.insert(A, 9);",
    "array:i: a = {1, 2, 3};\na.update(A, 9);",
    "array:i: a = {1, 2, 3};\nb: d = a.delete(A);",
    "array:i: a = {1, 2, 3};\ni: v = a.find(B);",
    "json: j <<< {\"a\": 1, \"b\": [1, 2]} >>>;\n>! s(j.get(\"A\"));",
    "json: j <<< {\"a\": 1} >>>;\nj.set(\"A\", B);",
    "json: j <<< {\"a\": 1, \"b\": 2} >>>;\nb: d = j.delete(\"A\");",
    "i: q = A / B;",
    "i: r = A % B;",
    "f: x = A * 1.5 + B;",
    "include \"lib/mathlib/src/math.xcx\" as math;\ni: lower = math.min_i(A, B);",
    "include \"lib/mathlib/src/math.xcx\" as math;\ni: upper = math.max_i(A, B);",
    "f: rv = random.float(f(A), f(B));",
    "i: ri = random.int(A, B @step 1);",
    "s: t = \"abc\";\ni: n = t.length * A + B;",
    "f: h = A / (B + 1);",
];

#[test]
fn source_fuzz_no_panics() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let seed = SOURCE_SEED;
    let mut rng = Rng::new(seed);
    let mut failures: Vec<String> = Vec::new();
    for iteration in 0..30_000 {
        if iteration % 5_000 == 0 {
            eprintln!("[source-fuzz] iteration {iteration}");
        }
        let base = CORPUS[rng.below(CORPUS.len())];
        let mutated = match rng.below(10) {
            0 => base.as_bytes().to_vec(),
            _ => mutate(&mut rng, base.as_bytes(), SOUP),
        };
        let text = String::from_utf8_lossy(&mutated).into_owned();
        if let Err(found) = run_pipeline(&text) {
            failures.push(found);
            if failures.len() >= 5 {
                break;
            }
        }
    }
    std::panic::set_hook(default_hook);
    assert!(
        failures.is_empty(),
        "pipeline panicked on {} input(s); first:\n---\n{}\n---",
        failures.len(),
        failures[0]
    );
}

#[test]
fn hostile_values_no_panics() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut failures: Vec<String> = Vec::new();
    'tpl: for tpl in VALUE_TEMPLATES {
        for a in HOSTILE {
            for b in HOSTILE {
                let src = tpl.replace("A", a).replace("B", b);
                if let Err(error) = run_program(&src) {
                    failures.push(format!("{error}\n{src}"));
                    if failures.len() >= 5 {
                        break 'tpl;
                    }
                }
            }
        }
    }
    std::panic::set_hook(default_hook);
    assert!(
        failures.is_empty(),
        "Value soak failed on {} input(s); first:\n---\n{}\n---",
        failures.len(),
        failures[0]
    );
}
