# Functions and Fibers

> [!IMPORTANT]
> Function and fiber names have global scope. Declare them directly at file
> level or inside a top-level `if`, `while`, `for` or `match` block.
> A definition inside a function or fiber body raises [S115].

## Functions

Functions run synchronously. `yield` is a compile error (`S208`) anywhere
inside a `func`, including a database result initializer, assignment or
return expression. Call database operations directly in a function; inside
a fiber, database I/O requires `yield`. A script's top-level database call
may retain the explicit `yield` spelling and still blocks synchronously.
Call [mail `send`](mail.md#functions-fibers-and-error-handling) directly in
a function. In a fiber, put a direct mail send under `yield`.

### Definition Styles

Parameters follow the `type: name` pattern (e.g., `i: count`). Each
parameter name in a function signature must be unique. A repeated name
produces `S102`.

```xcx
--- No parameters, no return value
func hello() {
    >! "Hello!";
}

--- No parameters, with return value
func get_pi(-> f) {
    return 3.14159;
}

--- With parameters, no return value
func greet(s: who) {
    >! "Hello, " + who + "!";
}

--- With parameters and return value
func add(i: x, i: y -> i) {
    return x + y;
}
```

### Calling Functions

```xcx
hello();
f: pi = get_pi();
greet("Alice");
i: result = add(3, 4);
```

### Scope and Global Variables

Top-level variables are visible inside `func` and `fiber` bodies. Functions and fibers can read and mutate global variables directly using `=`; declaring a new variable with the same name as an existing global raises [S102] (see [No Variable Shadowing](variables.md#no-variable-shadowing)).

```xcx
i: score = 0;

func add_points(i: pts) {
    score = score + pts;
}

add_points(10);
>! score;   --- 10
```

### Recursion

The runtime allows at most **800 active call frames after inlining**.
Calls expanded by the compiler's inlining pass do not create separate frames,
so this is not a fixed limit on recursive calls in the source program.
Exceeding the frame limit raises `halt.error`.

```xcx
func factorial(i: n -> i) {
    if (n <= 1) then
        return 1;
    else
        return n * factorial(n - 1);
    end
}
>! factorial(5);   --- 120
```

---

## Fibers (Coroutines)

Fibers can suspend execution with `yield` and be resumed. There are two variants: **typed** (yield returns a value) and **void** (yield without a value).

### Definition

```xcx
--- Typed Fiber: each yield returns a value of type T
fiber generator(i: max -> i) {
    for i in 1 to max do
        yield i;
    end
    return 0;
}

--- Void Fiber: yield without a value
fiber logger(s: msg) {
    if (msg == "") then return; end
    >! msg;
    yield;
}
```

### Instantiation

```xcx
fiber:i: gen  = generator(10);   --- typed
fiber:  log   = logger("init");  --- void
```

The name before `=` may also be a type symbol: `fiber: f = logger("init");`
is a void fiber named `f`, not a declaration of a float-valued fiber.
An explicit result type precedes a second colon, as in `fiber:f: task`.

### Fiber Methods

| Method      | Works on   | Returns | Description                              |
|-------------|------------|---------|------------------------------------------|
| `.next()`   | `fiber:T`  | `T`     | Resumes; returns next yielded value      |
| `.run()`    | `fiber:`   | `b`     | Resumes void fiber one step              |
| `.isDone()` | both       | `b`     | `true` when fiber has finished           |
| `.close()`  | both       | `b`     | Forcefully terminates the fiber          |

Calling `.next()` or `.run()` on a finished fiber raises `halt.error` (R306).

### yield

Use `yield expr;` to produce a value compatible with a typed fiber's
declared type. Use `yield;` to suspend a void fiber for the next `.run()`.
A bare `yield;` in a typed fiber reports S209.

```xcx
fiber numbers(-> i) {
    yield 7;
    return 0;
}

fiber pause_once() {
    yield;
}
```

Ordinary void fibers cannot yield values: `yield expr;` and a
value-producing `yield` initializer report S209. Database, HTTP and mail
I/O accept `yield` calls with result captures in void fibers.

An unannotated fiber with `on halt` arms may yield status or recovery
values from its body and arms. An explicitly typed fiber still checks
the yielded value against its declared type.

### return in Fibers

A typed fiber (`fiber ... -> T`) must return a compatible value on any path
that completes its body normally. A bare `return;` or a path that falls
through the end of the body reports S210. A return can sit inside any
branch. For example, an `if` with a return in each branch can end the body.
In a `match`, an `else` arm or an unconditional alias handles the values
the previous arms leave unmatched. If execution can skip a loop, that
path also needs a return. A void fiber can use `return;` to exit early.

```xcx
fiber choose(b: preferred -> i) {
    if (preferred) then
        return 99;
    else
        return 0;
    end
}

fiber logger(s: msg) {
    if (msg == "") then
        return;          --- Valid for void fiber
    end
    >! msg;
}
```

### for Loop over a Fiber

```xcx
fiber:i: f = generator(5);
for val in f do
    >! val;
end
```

The loop resumes the fiber and runs its body only for values produced by
`yield`. It checks for completion after each resume. `break` inside the
loop automatically calls `.close()`.

> [!NOTE]
> **The fiber's `return` value is not an iteration item.** Both `for` and
> `yield from` deliver only yielded values. Direct `.next()` calls still
> return the final `return` value and then mark the fiber done. A fiber
> that returns without yielding produces zero loop iterations.

### Fiber as Function Parameter

Fiber parameters also accept collection types such as `array:json: items`.
An `array:json` parameter can receive a native JSON-element array or a JSON
array value, including one built dynamically with `.push()`.

```xcx
func run_checks(fiber:b: f) {
    while (f.isDone() == false) do
        b: result = f.next();
        if (result == false) then
            halt.alert >! "Step failed";
            return;
        end
    end
}

fiber:b: checks = login_pipeline(user, pass);
run_checks(checks);
```

### yield from (Delegation)

Delegates execution to a sub-fiber: every value the sub-fiber yields is yielded in order.

> [!NOTE]
> **The sub-fiber's `return` value is not re-yielded.** Delegation runs the
> sub-fiber to completion and yields only its yielded values (in the example
> below, `count`'s `return 0` never surfaces). A direct `for` over the same
> fiber follows the same rule.

```xcx
fiber count(i: n -> i) {
    i: x = 0;
    while (x < n) do
        yield x;
        x = x + 1;
    end
    return 0;
}

fiber delegator(-> i) {
    fiber:i: sub = count(3);
    yield from sub;   --- yields: 0, 1, 2
    yield 100;        --- then yields: 100
    return 0;
}
```

### Manual Delegation

```xcx
fiber pipeline(s: user, s: pass -> b) {
    fiber:b: step1 = check_user(user);
    yield step1.next();

    fiber:b: step2 = check_pass(user, pass);
    yield step2.next();

    return false;
}
```
