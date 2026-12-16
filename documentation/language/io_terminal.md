# I/O and System Commands

## Console Output (`>!`)

The `>!` operator prints values to `stdout`, followed by a newline.

```xcx
>! "Hello";
>! 42;
>! "Path: " + path;
```

**Escape sequences** like `\n` (newline), `\t` (tab), and `\r` (carriage return) are supported.

## User Input (`>?`)

The `>?` operator reads a line from `stdin` and attempts to parse it into the target variable.

```xcx
i: age;
>! "Enter age:";
>? age;
```

## Delay (`@wait`)

Pauses VM execution for a specified number of milliseconds.

```xcx
@wait 1000; --- Waits for 1 second
```

> `@wait` is a **blocking** operation. It does not yield the fiber.

## Raw Input (`input`)

The `input` module allows reading single keys without waiting for Enter.

### Methods

| Call                | Returns | Description                                             |
|---------------------|---------|---------------------------------------------------------|
| `input.key()`       | `s`     | Returns key if available, `""` if not                   |
| `input.key() @wait` | `s`     | Waits for a key and returns it                          |
| `input.ready()`     | `b`     | `true` if a key is waiting in the buffer                |

### Key Constants

| Value           | Key             |
|-----------------|-----------------|
| `"UP"`          | Arrow Up        |
| `"DOWN"`        | Arrow Down      |
| `"LEFT"`        | Arrow Left      |
| `"RIGHT"`       | Arrow Right     |
| `"ENTER"`       | Enter           |
| `"ESC"`         | Escape          |
| `"BACKSPACE"`   | Backspace     |
| `"TAB"`         | Tab             |
| `"F1"` ... `"F12"` | F1–F12 |
| `"KEY_CTRL_C"`  | Ctrl+C          |
| `"KEY_CTRL_Z"`  | Ctrl+Z          |
| `"KEY_CTRL_S"`  | Ctrl+S          |

Regular characters are returned directly: `"a"`, `"Z"`, `"5"`, `" "`.

### Example

```xcx
s: k = input.key();
if (k == "UP") then
    y = y - 1;
end

--- wait for specific key
s: confirm = input.key() @wait;
if (confirm == "q") then
    return;
end
```

## Terminal Commands (`.terminal`)

Directly interact with the system environment or current process.

| Directive              | Description                                      |
|------------------------|--------------------------------------------------|
| `.terminal !clear`     | Clears the screen and moves the cursor to the top-left (`\x1b[2J\x1b[H`) |
| `.terminal !exit`      | Terminates the VM process                        |
| `.terminal !run s`     | Runs a child process. Returns captured stdout or a boolean status — see Error Handling and Constraints |
| `.terminal !raw`       | Raw mode — no echo, no buffering                 |
| `.terminal !normal`    | Restores normal terminal mode, including line input and echo |
| `.terminal !cursor on` | Shows the cursor                                 |
| `.terminal !cursor off`| Hides the cursor                                 |
| `.terminal !move x y`  | Moves the cursor to 0-based position `x` (column), `y` (row) (`i`); top-left is `0, 0` |
| `.terminal !write expr`| Prints `expr` without a trailing newline         |

### Example — Game Loop

```xcx
.terminal !raw;
.terminal !cursor off;
.terminal !clear;

while (true) do
    s: k = input.key();
    if (k == "ESC") then break; end
    if (k == "UP") then y = y - 1; end
    .terminal !move x y;
    .terminal !write "@";
    @wait 16;
end

.terminal !cursor on;
.terminal !normal;
```

## Error Handling and Constraints

- **`input.key()` in normal mode**: Returns `""` and prints warning alert `R442`. This also applies to `input.key() @wait`; execution continues without waiting.
- **`@wait` on `input.ready()`**: Compilation error.
- **`.terminal` results**: Display and mode directives return `true` on success. `.terminal !exit` ends the process. `.terminal !run` has the result rules below.
- **`.terminal !move`**: Arguments must be integers (`i`) and are 0-based (`0, 0` is the top-left cell: `x` is the column, `y` is the row). Coordinates outside `0..=32767` (or a failed terminal write) raise `R441` (`halt.error`). Physical terminal window dimensions are not checked or exposed (there is no directive to query terminal width or height); coordinates inside `0..=32767` that exceed the visible window are passed through to the terminal, which normally clamps the cursor to the last visible row or column.
- **Terminal mode**: If the operating system cannot enable raw mode or restore normal mode, the directive raises `R440` (`halt.error`).
- **`.terminal !run`**: Runs the argument as a child process and is usable in expressions. When the first argument is a `.xcx` file, it is executed directly by the currently running `xcx` executable (extra arguments are forwarded to the script). Any other command goes through the OS shell (`cmd /C` on Windows, `sh -c` elsewhere). The child inherits standard input. Its stdout and stderr are displayed as they arrive, so a prompt is visible while the child waits for input. On Unix, an attached terminal is assigned to the child process group during execution and returned to the parent afterward. The result is the captured stdout as `s` when the child succeeds with output, `true` when it succeeds without stdout, or `false` when it fails or cannot be started.
- **Child lifetime**: Child commands are managed by the runtime. On Unix,
  ordinary descendants remain in the command's process group and residual
  group members are terminated before the command scope finishes. On Windows,
  inherited job membership ends descendants when the runtime exits. Surviving
  background/daemon processes are not a supported result of `.terminal !run`;
  deliberately escaping a Unix process group is outside this guarantee.

## Process Shutdown

SIGINT, SIGTERM, and SIGHUP request shutdown on Unix. Ctrl+C and Ctrl+Break
request shutdown on Windows; an external forced process kill is different.

An HTTP server stops admitting new work and drains already admitted requests.
`XCX_SHUTDOWN_GRACE_MS` sets that interval in unsigned milliseconds, default
20000. After grace, the runtime requests cancellation and permits a further
5000 ms before forced nonzero termination. A second signal forces nonzero
termination immediately. Invalid grace values fail before application
execution. Normal help/version output does not require this runtime setting.

Non-server work requests cancellation immediately. Computation that cannot
be interrupted and blocking operations may run until the final process
deadline and require forced termination.
These paths do not promise frame destructors or language recovery arms after
an OS signal. A fully drained server exits successfully unless execution
reported an error; cancelled or forced work exits nonzero.

The runtime does not commit or migrate database state during shutdown.
Handlers finishing within grace retain normal commit/rollback behavior;
uncommitted work is subject to SQLite's rollback/recovery on closure.
Native kernel/filesystem stalls are outside an unconditional userspace
timing guarantee. Container/host stop deadlines must exceed the configured
drain interval plus the 5000 ms cancellation budget.
