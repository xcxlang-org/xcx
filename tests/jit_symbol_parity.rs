//! JIT FFI symbol parity: every helper declared in the `SymbolRegistry`
//! must be registered as a native symbol in the JIT builder, and every
//! registered symbol must be declared. A missing registration fails at
//! JIT finalize time (the silent-fallback class of bug fixed in cbca907);
//! an undeclared registration hides drift. The two source files are the
//! single source of truth for the names, so the test reads them directly
//! instead of maintaining a third list.

const BUILDER_SRC: &str = include_str!("../src/jit/builder.rs");
const REGISTRY_SRC: &str = include_str!("../src/jit/symbols/registry.rs");

/// Collect the string literal that follows `marker` on each line of `src`.
fn extract_names(src: &str, marker: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in src.lines() {
        if let Some(pos) = line.find(marker) {
            let rest = &line[pos + marker.len()..];
            if let Some(end) = rest.find('"') {
                names.push(rest[..end].to_string());
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

#[test]
fn jit_symbols_registered_and_declared_match() {
    let registered = extract_names(BUILDER_SRC, "builder.symbol(\"");
    let declared = extract_names(REGISTRY_SRC, "declare_function(\"");

    assert!(
        registered.len() > 100 && declared.len() > 100,
        "extraction came up suspiciously small (registered={}, declared={}) — \
         the marker strings no longer match the source layout",
        registered.len(),
        declared.len()
    );

    let missing: Vec<&String> = declared.iter().filter(|n| !registered.contains(n)).collect();
    assert!(
        missing.is_empty(),
        "declared in SymbolRegistry but never registered in builder.rs \
         (JIT finalize would fail if the call site were emitted): {missing:?}"
    );

    let undeclared: Vec<&String> = registered.iter().filter(|n| !declared.contains(n)).collect();
    assert!(
        undeclared.is_empty(),
        "registered in builder.rs but not declared in SymbolRegistry \
         (dead registration or missing registry field): {undeclared:?}"
    );
}
