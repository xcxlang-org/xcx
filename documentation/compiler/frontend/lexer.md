# Lexer and interning

`src/frontend/lexer/lexer.rs` turns source text into tokens with spans. `cursor.rs` owns the byte cursor. `trivia.rs` skips whitespace and XCX comments, `number.rs` scans numeric literals, and `string_lit.rs` reads quoted strings and raw blocks.

`keyword.rs` classifies identifiers, and the lexer recognizes the Unicode set operators. `token_kind.rs` is the authoritative list of token forms. Some names are contextual. For example, the parser and semantic module resolver handle mail syntax where the surrounding expression permits it.

`src/intern/interner.rs` stores identifiers and literal text addressed by `StringId`. The interner travels with the syntax tree through expansion, checking and code generation. An interactive session preserves its interner between submissions.

The lexer records errors such as unsupported C-style comments and out-of-range integers. The parser collects those errors and reports them with the relevant source span. See [language syntax](../../language/syntax.md) for comment and literal notation.
