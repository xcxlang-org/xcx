# Data Types

## Simple Types

| Symbol        | Type         | Default      | Example                    |
|---------------|-------------|--------------|----------------------------|
| `i` / `int`   | Integer     | `0`          | `42`, `-7`, `0`            |
| `f` / `float` | Float       | `0.0`        | `3.14`, `-0.5`, `2.0`      |
| `s` / `str`   | String      | `""`         | `"hello"`, `""`            |
| `b` / `bool`  | Boolean     | `false`      | `true`, `false`            |
| `date`        | Date        | `1970-01-01` | `date("2024-12-25")`       |
| `json`        | JSON Object | `null`       | `<<< {"key": "value"} >>>` |

## Complex Types

| Symbol       | Type                     | Declaration Example                          |
|--------------|-------------------------|----------------------------------------------|
| `array:i`    | Array of integers       | `array:i: nums {1, 2, 3}`                    |
| `array:f`    | Array of floats         | `array:f: vals {1.0, 2.5}`                   |
| `array:s`    | Array of strings        | `array:s: words {"a", "b"}`                  |
| `array:b`    | Array of booleans       | `array:b: flags {true, false}`               |
| `array:json` | Array of JSON objects   | `array:json: items`                          |
| `set:N`      | Set of Natural numbers  | `set:N: s {1,,10}`                           |
| `set:Z`      | Set of Integers         | `set:Z: s {-2, 0, 2}`                        |
| `set:Q`      | Set of Rational (float) | `set:Q: s {0.5, 1.0, 1.5}`                   |
| `set:S`      | Set of Strings          | `set:S: s {"a", "b"}`                        |
| `set:B`      | Set of Booleans         | `set:B: s {true, false}`                     |
| `set:C`      | Set of Characters       | `set:C: s {"A",,"Z"}`                        |
| `map`        | Key-Value Map           | `map: m { schema = [s <-> i] data = [...] }` |
| `table`      | Relational Table        | `table: t { columns = [...] rows = [...] }`  |
| `database:`  | Database Connection     | `database: db { engine = "sqlite", path = "app.db" }` |
| `mail`       | Configured SMTP Mailer  | `mail: copied = out`                        |
| `fiber:T`    | Typed Fiber             | `fiber:b: f = my_fiber(arg)`                 |
| `fiber:`     | Void Fiber              | `fiber: f = my_void_fiber(arg)`              |

### array:json

`array:json` is an array storing elements of type `json`. Used primarily when working with HTTP responses that return arrays of JSON objects.

```xcx
--- Declare an empty JSON array
array:json: items;

--- Iterate over a JSON array (e.g. from a network response)
i: size = resp.body.size();
i: idx = 0;
while (idx < size) do
    json: item = resp.body.get(idx);
    s: name; item.bind("name", name);
    >! name;
    idx = idx + 1;
end

--- Add an element
json: obj <<< {"key": "value"} >>>;
items.push(obj);
```

Methods on `array:json` are identical to other array types (`.push()`, `.pop()`, `.get(i)`, `.size()`, etc.).

### database:

`database:` represents a connection to a relational database. Declared with a configuration block and used through its built-in methods. See [Database Documentation](database.md) for the full API.

```xcx
database: app {
    engine = "sqlite",
    path   = "app.db"
}

yield app.sync(users);
table: all = yield app.fetch(users);
```

## Default Values

The `mail` type has no empty default. Initialize it with a configuration
block or an existing handle. It supports function/fiber parameters and
returns, copies and `array:mail`; see [Mail](mail.md#mailer-handles).

```xcx
int:   def_int;     --- 0 (alias for i)
float: def_float;   --- 0.0 (alias for f)
str:   def_str;     --- "" (alias for s)
bool:  def_bool;    --- false (alias for b)
```

> [!NOTE]
> **Full type names are valid in every declaration position**, not only
> simple variables: complex types (`array:str: words {"a"}`,
> `array:int: nums {1, 2}`), map schemas (`schema = [str <-> int]`),
> function parameters and return types (`func add_one(int: v -> int)`),
> and casts (`str(42)`). The short symbols and the full names are
> interchangeable.

## Type Casting

```xcx
f: x = 3.7;
i: n = i(x);       --- 3 (truncate toward zero)

i: m = 42;
f: y = f(m);       --- 42.0

i: num = 99;
s: str = s(num);   --- "99"
```

`b(value)` returns `false` only when the input is the boolean `false`.
Every other value converts to `true`, including numeric zero and empty
strings. The result always has type `bool`.

> [!NOTE]
> `b → i` conversion is blocked: `true + 1` is a type error.

## Runtime Type Introspection — `.type()`

Every value carries a `.type()` method — as with `.toStr()`, it works on
any receiver. It returns the value's
**runtime type name** as a string:

| Value | `.type()` result |
|---|---|
| integer | `"int"` |
| float | `"float"` |
| boolean | `"bool"` |
| string | `"string"` |
| date | `"date"` |
| `array:*` (incl. `array:b`) | `"array"` |
| `set:*` | `"set"` |
| `map` | `"map"` |
| `table` | `"table"` |
| row (fetched table row) | `"row"` |
| fiber | `"fiber"` |
| database connection | `"database"` |
| mailer | `"mail"` |
| json **object or array** | `"json"` |
| json **null** | `"null"` |
| json **scalar** (materialized) | `"int"` / `"float"` / `"bool"` / `"string"` |

For `json` values: `.get()` materializes scalars
as raw `bool`/`int`/`float`/`string` values, and objects/arrays stay
`"json"`. Discriminate with `.type()` instead of probing container
methods — probing raises `R308` on scalars:

```xcx
json: d <<< {"tls": true, "tags": [1, 2]} >>>;

func describe(json: v -> s) {
    if (v.type() == "json") then
        return "container with " + s(v.size()) + " children";
    end
    return "scalar of type " + v.type();
}

>! describe(d.get("tls"));    --- scalar of type bool
>! describe(d.get("tags"));   --- container with 2 children
```

> [!NOTE]
> A json `null` remains null when extracted, bound, serialized or passed as
> an SQL parameter. `.type()` reports `"null"`; a stored `false` reports
> `"bool"`. Independently extracted nulls compare equal. Null remains a
> value of the `json` type, rather than a standalone declaration type.
> `.exists()` on the parent tests presence, including a stored null.
