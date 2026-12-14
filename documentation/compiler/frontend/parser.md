# Parsing and include expansion

`src/frontend/parser/parser.rs` manages the token stream and parses a file into a `Program`. Statement parsing uses recursive descent. Expressions use Pratt parsing in `pratt.rs`, with precedence in `precedence.rs` and prefix, postfix and infix rules in `parse_expr`.

| Source | Responsibility |
|---|---|
| `parse_stmt.rs`, `parse_decl.rs` | Statements, assignments and declarations. |
| `parse_control.rs`, `parse_match.rs` | Branches, loops and match arms. |
| `parse_fn.rs`, `parse_fiber.rs` | Callable signatures, coroutine definitions and recovery arms. |
| `parse_mail.rs` | Mail declarations and message field syntax. |
| `parse_type.rs` | Declared types and nested type parameters. |
| `recovery.rs`, `token_stream.rs` | Diagnostics, recovery and lookahead. |

Statement and expression parsing share a nesting counter with a limit of 128. A malformed statement can trigger synchronization so subsequent statements can be checked. Block terminators and flat statements follow different semicolon rules. See the [syntax reference](../../language/syntax.md) for accepted programs.

`expander.rs` resolves includes after parsing, detects cycles among active includes and splices expanded statements into the importing program. It suppresses repeated unaliased expansion of the same canonical path. Aliased imports prefix selected top-level declarations and references. When the importing program calls `alias.name(...)`, the expander rewrites that expression into a call by qualified name before semantic checking. The expander keeps each included source's identity and spans for diagnostics. See [source loading and inspection](source_loading.md) for file policies and budgets.
