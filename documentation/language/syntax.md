# Syntax Basics

## Comments

```xcx
--- Single-line comment
i: price = 100;  --- inline comment

---
Multi-line
comment block.
*---
```

## Identifiers

Identifiers are **case-sensitive** and must match the pattern `[a-zA-Z][a-zA-Z0-9_]*`.

| Valid         | Invalid     | Reason                       |
|---------------|-------------|------------------------------|
| `userData`    | `1stUser`    | Cannot start with a digit    |
| `user_data`   | `user-data`  | Hyphen is a minus operator    |
| `counter1`    | `user name`  | Spaces are not allowed       |

Avoid control-flow keywords such as `if` as names. Type symbols `i`, `f`,
`s` and `b` are accepted in variable and parameter name positions. For
example, `fiber: f = logger("init");` declares a void fiber named `f`,
whereas `fiber:f: task = generator();` declares a float-valued fiber.
Function definitions cannot reuse the cast names `i`, `f`, `s` or `b`
([S114]).

## Instruction Terminals

Statements terminate with a semicolon `;`. This applies to variable declarations, function calls, assignments, and directives.

```xcx
i: x = 10;
>! "Hello";
```

## Blocks

Blocks are opened by a keyword (e.g., `then`, `do`, `{`) and closed by `end`.

```xcx
if (x > 0) then
    >! "Positive";
end
```

> [!IMPORTANT]
> **Block keywords and closing braces take no semicolon.**
> `then`, `do`, `else`, `end` and the closing `}` of `func`/`fiber`
> definitions and `{ }`-shaped declarations (`array:`/`set:` literals,
> `map:`, `table:`, `database:`, `mail:`, `serve:`) must not be followed by `;` —
> a `;` in these positions is a compile error ([S112]). Statement
> semicolons inside block bodies are still required.

A [mail `send`](mail.md#sending-a-message) block is an expression. A statement
that ends with that expression still takes a semicolon.
