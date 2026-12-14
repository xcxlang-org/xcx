# Standard Library and Modules

## Built-in Modules

### crypto

Cryptography utilities.

| Method                              | Returns | Description                                    |
|-------------------------------------|---------|------------------------------------------------|
| `crypto.hash(data, "bcrypt")`       | `s`     | Hashes password using bcrypt                   |
| `crypto.hash(data, "argon2")`       | `s`     | Hashes password using argon2 (recommended)     |
| `crypto.hash(data, "base64_encode")`| `s`     | Encodes binary data/string to Base64 string    |
| `crypto.hash(data, "base64_decode")`| `s`     | Decodes Base64 string back to binary/string    |
| `crypto.hash(data, "sha256")`       | `s`     | SHA-256 digest as 64 lowercase hexadecimal characters |
| `crypto.verify(password, hash, algo)` | `b`   | Returns `true` if password matches hash        |
| `crypto.token(length)`              | `s`     | Random hex token; `length` is the byte length, so the result is `2 * length` hexadecimal characters |

An unknown algorithm or input that cannot be processed raises a runtime error (`R412`).
`crypto.verify` never raises: a malformed or undecodable hash simply does not match (`false`).

```xcx
s: hash  = crypto.hash(password, "bcrypt");
s: hash2 = crypto.hash(password, "argon2");
b: valid = crypto.verify(password, hash2, "argon2");
s: token = crypto.token(32);   --- 64 hexadecimal characters
```

### mail

Declare SMTP mailers with `mail:` and send messages with their `send`
operation. The `mail` module provides HTML escaping and HTML/plain-text
templates. See [Mail](mail.md) for configuration, sending, attachments,
limits and error handling.

### store (File I/O)

Use paths relative to the process working directory. Basic file operations
reject path strings containing `..` and generally reject absolute paths.
Some installation operations accept absolute paths under the XCX installation.
Path rejection raises `halt.fatal`. The basic path checks do not provide
filesystem isolation. Archive operations apply additional rules described below.

| Method              | Signature                 | Returns | Description                                  |
|---------------------|---------------------------|---------|----------------------------------------------|
| `store.write(p, c)` | `(s, s) → b`              | `b`     | Overwrites file. Creates directories if needed. |
| `store.read(p)`     | `(s) → s`                 | `s`     | Returns file contents; raises recoverable `halt.error` if the file cannot be read. |
| `store.append(p, c)`| `(s, s) → b`              | `b`     | Appends to file. Creates if missing.         |
| `store.exists(p)`   | `(s) → b`                 | `b`     | Checks existence. No side effects.           |
| `store.delete(p)`   | `(s) → b`                 | `b`     | Removes file or directory (recursive).       |
| `store.list(p)`     | `(s) → array:s`           | `array:s`| Returns list of files and folders.          |
| `store.isDir(p)`    | `(s) → b`                 | `b`     | `true` if path is a directory.               |
| `store.size(p)`     | `(s) → i`                 | `i`     | File size in bytes, or `0` if metadata cannot be read. |
| `store.mkdir(p)`    | `(s) → b`                 | `b`     | Creates directory (recursive).               |
| `store.glob(pat)`   | `(s) → array:s`           | `array:s`| Returns files matching glob pattern.         |
| `store.zip(s, t)`   | `(s, s) → b`              | `b`     | Archives source to target zip. `false` on failure. |
| `store.zipFiles(p, t)` | `(array:s, s) → b`    | `b`     | Writes a new ZIP containing exactly the listed files. |
| `store.unzip(z, d)` | `(s, s) → b`              | `b`     | Extracts zip to destination. `false` on failure. |

`store.read`, `store.write` and `store.append` preserve the string's raw
bytes, including embedded NUL and non-UTF-8 data, in both execution modes.
Decoded Base64 payloads can be written and read without text conversion.

When archiving a directory, `store.zip` excludes the output archive and its
staging file if they are inside the source tree. Files elsewhere in the tree
with the same name are included.

`store.zipFiles` takes a non-empty array of regular file paths and a target
path. Paths are relative to the execution root, use `/` as the separator and
are limited to 4,096 UTF-8 bytes each. The listed paths become ZIP entry names
in the supplied order. Encountering invalid paths, symbolic links or Windows
reparse points raises `halt.fatal`. An empty list, missing files,
directories in the list, paths that collide after case folding and Unicode
normalization, and I/O failures return `false`.

The target's parent directory must exist and support hard links. The target
must be new. XCX writes the archive before publishing it under the target
name, and a competing creator cannot cause an existing target to be overwritten.

```xcx
array:s: files {"project.toml", "src/main.xcx"}
b: packed = store.zipFiles(files, "release.zip");
```

```xcx
store.write("log.txt", "First line");
store.append("log.txt", "\nSecond line");
s: content = store.read("log.txt");
if (store.exists("lock.pid")) then
    >! "Already running";
end
```

### env

| Method          | Signature      | Returns    | Description                                               |
|-----------------|----------------|------------|-----------------------------------------------------------|
| `env.get(name)` | `(s) → s`      | `s`        | Returns env variable value; `halt.error` if not set       |
| `env.args()`    | `() → array:s` | `array:s`  | Returns CLI arguments passed to the program as an array   |

For a script, the first two entries are the executable and the script path.
For built-in tools, the second entry is the command name, such as `pax` or `doc`. XCX
removes its execution options from the array. Put execution options before
the script path or immediately after it, before the first script argument.
Use `--` after the script path if its first argument matches an XCX
execution option. Every argument after that marker is passed through as-is.
Built-in tools receive every argument following the command name.

```xcx
s: db_url = env.get("DATABASE_URL");

array:s: args = env.args();
for arg in args do
    >! arg;
end
```

### random

| Method                            | Signature           | Returns | Description                                                                 |
|-----------------------------------|---------------------|---------|-----------------------------------------------------------------------------|
| `random.choice from col`          | `(set/array) → T`   | `T`     | Picks a random element from the provided set or array.                      |
| `random.int(start, end @step num)` | `(i, i, @i) → i`    | `i`     | Samples between the bounds, inclusive. The default step is `1`. |
| `random.float(min, max @step num)`| `(f, f, @f) → f`    | `f`     | Picks a random float in range `[min, max]`. Default step: `0.5`.            |

Integer bounds can span the full signed 64-bit range. Values advance from
the first bound toward the second in steps of the supplied magnitude.
A zero step uses a step of `1`.

```xcx
set:N: pool {1,,10}
i: picked = random.choice from pool;

--- Works on arrays too
array:s: words {"hello", "world"}
s: w = random.choice from words;

--- Picks 1, 3, 5, 7, or 9
i: odd = random.int(1, 10 @step 2);

--- Picks 0.0, 0.5, 1.0, 1.5, or 2.0
f: weight = random.float(0.0, 2.0);

--- Picks 0.0, 0.25, 0.5, 0.75, 1.0
f: precision = random.float(0.0, 1.0 @step 0.25);
```

### date (module)

```xcx
date: now = date.now();
```

### perf

Provides a monotonic, high-resolution timer for performance benchmarking. Unlike `date.now()`, `perf` values never go backward and are not affected by system clock adjustments.

| Method      | Signature | Returns | Description                                                        |
|-------------|-----------|---------|--------------------------------------------------------------------|
| `perf.ms()` | `() → i`  | `i`     | Elapsed time in milliseconds since the VM started                  |
| `perf.us()` | `() → i`  | `i`     | Elapsed time in microseconds since the VM started                  |
| `perf.ns()` | `() → i`  | `i`     | Elapsed time in nanoseconds since the VM started                   |

```xcx
i: start = perf.ms();
--- Code to benchmark
i: elapsed = perf.ms() - start;
>! "Elapsed: " + s(elapsed) + " ms";
```

#### Error Handling and Halts

| Scenario | Behavior / Error |
|---|---|
| Complete lack of OS monotonic timer support | `halt.fatal` raised on the first method invocation |
| Calling `perf` methods with arguments (e.g. `perf.ms(10)`) | Compile-time signature mismatch error |
| Assigning `perf` values directly to `date` variables | Compile-time type mismatch error |
| Counter overflow (`perf.ns()` after ~292 years) | No `halt.error` (wrap-around to negative value) |
| Platform lacks native microsecond/nanosecond timer | Auto-fallback to next lower precision, scaled (never fails) |

---

## Module System

### include

Merges code from another file into the current namespace.

```xcx
include "utils.xcx";
include "math.xcx" as m;

m.PI;
m.sqrt_f(16.0);
```

Without an alias — all symbols are available directly in the current namespace. With an alias — all top-level symbols are prefixed: `alias.symbol`.

Cyclic dependencies are detected and rejected at compile time.

The bundled [math library](mathlib.md) provides numerical functions and
constants through this include mechanism.
