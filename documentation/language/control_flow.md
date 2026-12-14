# Control Flow

## Conditional Statements (if/elseif/else)

```xcx
if (condition) then
    --- block
elseif (other_condition) then
    --- block
else
    --- block
end
```

When every branch compares against the same value, see
[pattern matching](match.md) (`match`/`when`). Alias: `elseif` may also be
written `elif`.

```xcx
i: score = 75;
if (score >= 90) then
    >! "A";
elif (score >= 75) then
    >! "B";
elseif (score >= 60) then
    >! "C";
else
    >! "F";
end
```

---

## Loops

### Range For

Range is **inclusive** on both sides.

```xcx
for i in 1 to 3 do
    >! i;
end
--- prints: 1, 2, 3
```

### Stepped For (`@step`)

```xcx
for j in 0 to 6 @step 2 do
    >! j;
end
--- prints: 0, 2, 4, 6
```

### Collection Iteration

Works on arrays, sets, and fibers. The loop variable receives the **element**, not the index.

```xcx
--- Array
array:i: nums {10, 20, 30}
for el in nums do
    >! el;
end

--- Set
set:N: primes {2, 3, 5, 7, 11}
for p in primes do
    >! p;
end

--- Fiber
fiber:i: f = gen(5);
for val in f do
    >! val;
end
```

### Key-Value Iteration

`for k, v in` iterates over JSON objects and maps in `.keys()` order. Parsed
JSON objects start in alphabetical order. New keys added by `.set()` are
appended. JSON keys are strings. Values follow `.get(k)` rules, including
path lookup for keys such as `"a.b"`.

Maps iterate in insertion order. At runtime, each key and value keeps its
map type. The compiler currently checks the loop key as `s`, so assigning a
non-string key directly to a variable of its declared map key type can
produce S103.

`break` and `continue` work in both forms. Adding `@step` or using key-value
iteration on an array is a compile error. Loop names follow the no-shadowing
rule (S102).

```xcx
json: cfg <<< {"host": "localhost", "port": 8080} >>>;
for key, val in cfg do
    >! key + " = " + s(val);
end

map: ages {
    schema = [s <-> i]
    data = ["zoe" :: 31, "adam" :: 22]
}
for name, age in ages do
    >! name + " is " + s(age);
end
```

### While Loop

The condition is checked before each iteration. Floating-point counters
retain the written `<`, `<=`, `>` or `>=` comparison; fractional bounds
are not converted to integer loop bounds.

```xcx
i: cnt = 0;
while (cnt < 3) do
    cnt = cnt + 1;
    >! cnt;
end
```

### Break and Continue

`break` exits the current loop. `continue` skips to the next iteration. Both affect only the **immediately enclosing loop**.

```xcx
for n in 1 to 5 do
    if (n % 2 == 0) then continue; end
    if (n == 5) then break; end
    >! n;
end
```

> [!NOTE]
> `break` inside a `for` loop over a fiber automatically calls `.close()` on that fiber.
