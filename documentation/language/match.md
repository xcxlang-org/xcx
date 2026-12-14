# Pattern Matching (match/when)

`match` routes a value through a list of patterns. It replaces long
`if/elseif` chains that all compare against the same value.

```xcx
match VALUE
    when PATTERN          --- arm body follows
    when PATTERN if (GUARD)
    else                  --- optional catch-all
end
```

Keywords: **`match`**, **`when`**. `match`, `when`, `else` and `end` take no
trailing `;` ([S112] — see [Syntax](syntax.md)). The arm body is closed by
the next `when`, `else`, or `end`, exactly like an `if` branch is closed
by `elseif`/`else`/`end`.

## Arms

An arm is `when PATTERN` with an optional `if (GUARD)` suffix. The first
matching arm runs; later arms are skipped. `else` runs when no arm matched
and is optional. The arm list needs at least one `when` arm — an empty
match or an `else`-only match does not parse.

```xcx
match method
    when "GET" | "HEAD"   yield net.respond(200, data);
    when "POST"           yield net.respond(201, resp);
    when "DELETE"
        >! "deleting...";
        yield net.respond(204, <<< {} >>>);
    else                  yield net.respond(405, <<< {"error": "method not allowed"} >>>);
end
```

A one-line arm keeps its body on the same line — a pattern is
self-terminating, so no separator is needed:

```xcx
match input.key() @wait
    when "UP"     y = y - 1;
    when "DOWN"   y = y + 1;
    when "LEFT"   x = x - 1;
    when "RIGHT"  x = x + 1;
    when "ESC"    break;
end
```

## Patterns

| Pattern        | Form                       | Matches when                    |
|----------------|----------------------------|---------------------------------|
| Literal        | `200`, `3.5`, `"GET"`, `true`, `-7` | value equals the literal |
| Alternatives   | `p1 \| p2 \| …`            | any alternative matches (single `\|`, distinct from logical `\|\|`) |
| Range          | `start,,end`               | value is inside the **inclusive** integer range (same `,,` as `set:N` / `for`) |
| Alias          | `x`                        | always — binds the matched value to `x` for the arm |

- Literals in patterns must be type-compatible with the matched value
  ([S103] otherwise); ranges are integer-only.
- Numeric literal patterns accept mixed `int`/`float` values and use the
  same exact numeric equality as `==`. An integer is not first rounded
  to float. Range patterns remain integer-only.
- An alias is a fresh binding visible in that arm's guard and body only;
  shadowing an existing name is a compile error ([S102]).

## Guards

`if (COND)` after a pattern adds a condition; the arm matches only when the
pattern **and** the guard hold. Guards use the same parenthesised condition
form as `if`/`while`.

```xcx
match age
    when x if (x < 0)    halt.error >! "invalid age";
    when x if (x < 18)   yield net.respond(403, <<< {"error": "underage"} >>>);
    when x if (x >= 65)  yield net.respond(200, <<< {"tier": "senior"} >>>);
    else                 yield net.respond(200, <<< {"tier": "adult"} >>>);
end
```

Inside an alias guard the alias refers to the matched value — `when x if (x < 18)`
is the matched value being under 18, evaluated before the arm body runs.
Guarded arms also accept multi-line statement bodies, terminated by the next
`when`, `else`, or `end`:

```xcx
match key
    when "UP" if (dy != 1)
        dx = 0;
        dy = -1;
    when "DOWN" if (dy != -1)
        dx = 0;
        dy = 1;
end
```

## match as an expression

On the right side of a declaration, every arm body is a **single expression**
and the match produces that value. The declaration closes at `end` and takes
no `;`:

```xcx
s: label = match role
    when "admin" | "superadmin"   "Administrator";
    when "mod"                    "Moderator";
    else                          "User";
end
```

Every declaration initialized by `match`, including `const`, requires an
`else` arm or an unguarded alias arm. Otherwise compilation fails with
[S113]; a missed match never silently initializes the variable to its
type default. A statement match may still omit a catch-all.

## Semantics

- The matched value is evaluated **exactly once**, before any arm runs.
- First match wins — later arms never run once an arm matched, even if
  their patterns would also match.
- Arm bodies accept every statement form without restriction: `yield`,
  `halt.*`, `return`, `break`/`continue` (inside enclosing loops), nested
  `match`, declarations.
- `match` behaves like an equivalent `if/elseif` chain: the first
  matching arm runs, with the same performance characteristics as
  ordinary compare-and-branch code.
