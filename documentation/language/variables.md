# Variables and Constants

## Variable Declarations

Variables are declared using the `type: name = value;` syntax.

```xcx
i: age = 25;
f: pi = 3.14159;
s: name = "XCX";
b: is_ready = true;
```

Variables can also be declared without an initial value, in which case they take the default value for their type (e.g., `0` for `i`, `""` for `s`).

### Multiple Variable Declarations

Basic types support declaring multiple variables of the same type in a single statement, separated by commas. Each variable can optionally have its own initializer:

```xcx
i: x, y, z;          --- Declares x, y, z as integers (default 0)
f: a = 1.0, b, c;    --- Declares a (1.0), b (0.0), and c (0.0)
s: first, middle, last = "Doe";
```

> [!NOTE]
> **A trailing initializer binds only to the last declared name.** In the
> example above, `first` and `middle` take the type default (`""`) and only
> `last` receives `"Doe"`. To set several variables in one statement, give
> each its own initializer: `s: a = "x", b = "y";`.


## Reassignment

Once declared, variables can be reassigned using the `=` operator.

```xcx
i: count = 0;
count = count + 1;
```

## Constants

Constants are declared using the `const` keyword. They must be initialized at declaration and cannot be changed afterwards.

```xcx
const i: MAX_CONNECTIONS = 1024;
const s: VERSION = "2.0.0";
```

## No Variable Shadowing

XCX does **not** support variable shadowing. Declaring a variable with the same name in any scope — including a nested block — is a **compile-time error** (`RedefinedVariable`).

```xcx
i: x = 10;
if (true) then
    i: x = 20;   --- COMPILE ERROR: RedefinedVariable
end
```

If you need to change a value inside a block, use reassignment instead of redeclaration:

```xcx
i: x = 10;
if (true) then
    x = 20;      --- OK: reassignment to existing variable
    >! x;        --- 20
end
>! x;            --- 20 (the global variable was modified)
```

`if`, `while`, and `for` blocks introduce their own lexical scope. A variable declared inside a loop body is scoped to that block, re-initializes cleanly on each iteration without triggering `RedefinedVariable` (`S102`), and goes out of scope when the block ends — provided no enclosing or global scope already declares that name:

```xcx
i: n = 0;
while (n < 3) do
    i: step = n * 10;   --- OK: declared once in loop scope, re-initialized per iteration
    >! step;
    n = n + 1;
end
```
