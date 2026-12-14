# Operators

## Arithmetic Operators

| Operator | Description                   | Example    | Result  |
|----------|-------------------------------|------------|---------|
| `+`      | Addition                      | `10 + 3`   | `13`    |
| `-`      | Subtraction / Unary Negation  | `10 - 3`   | `7`     |
| `*`      | Multiplication                | `10 * 3`   | `30`    |
| `/`      | Division (truncates for `i`)  | `10 / 3`   | `3`     |
| `%`      | Modulo (Remainder)            | `10 % 3`   | `1`     |
| `^`      | Exponentiation                | `2 ^ 10`   | `1024`  |
| `++`     | Integer Digit Concatenation   | `48 ++ 77` | `4877`  |

## String Operators

| Operator | Description           | Example                  | Result           |
|----------|-----------------------|--------------------------|------------------|
| `+`      | Concatenation         | `"Hi " + "User"`         | `"Hi User"`      |
| `HAS`    | Substring search      | `"Search" HAS "ear"`     | `true`           |

String concatenation automatically converts numbers and booleans to strings (e.g., `"Value: " + 42` → `"Value: 42"`).

## Logical Operators

| Operator | Alias | Description |
|----------|-------|-------------|
| `AND`    | `&&`  | Logical AND |
| `OR`     | `||`  | Logical OR  |
| `NOT`    | `!!`  | Logical NOT |

`AND` and `OR` short-circuit: the right operand is evaluated only when
the left operand cannot decide the result. `false AND right` never
evaluates `right`; `true OR right` never evaluates `right`. This makes
guard chains safe — the indexed read below runs only on a non-empty
array:

```xcx
if (arr.size() > 0 AND arr.get(0) == 5) then
    >! "first is 5";
end
```

Both operands must be `b` (bool) and the result is always a bool.

## Comparison Operators

Comparisons accept values of the same type and mixed `int`/`float`
operands. Mixed numeric operands compare by their numeric value for all
six operators, without first rounding the integer to a float.

| Operator | Description              |
|----------|--------------------------|
| `==`     | Equal to                 |
| `!=`     | Not equal to             |
| `<`      | Less than                |
| `>`      | Greater than             |
| `<=`     | Less than or equal to    |
| `>=`     | Greater than or equal to |

Both expressions below are true:

```xcx
>! 1 == 1.0;
>! 9007199254740993 > 9007199254740992.0;
```

Positive and negative zero compare equal. In a mixed `int`/`float`
comparison involving NaN, `!=` is true and the other five operators are
false.

## Set Operators

| Word                   | Symbol | Description         |
|------------------------|--------|---------------------|
| `UNION`                | `∪`    | Set Union           |
| `INTERSECTION`         | `∩`    | Set Intersection    |
| `DIFFERENCE`           | `\`    | Set Difference      |
| `SYMMETRIC_DIFFERENCE` | `⊕`    | Symmetric Difference|

## Operator Precedence (Highest to Lowest)

1. Function calls, method calls, indexing `[]`
2. Unary negation `-`, `!!` (NOT)
3. Exponentiation `^`
4. Multiplication `*`, Division `/`, Modulo `%`
5. Set operations `UNION`, `INTERSECTION`, `DIFFERENCE`, `SYMMETRIC_DIFFERENCE`
6. Addition `+`, Subtraction `-`, Concatenation `++`
7. Comparisons `HAS`, `>`, `<`, `>=`, `<=`
8. Equality `==`, `!=`
9. Logical `AND`, `&&`
10. Logical `OR`, `||`
