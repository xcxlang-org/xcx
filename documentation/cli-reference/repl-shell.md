# REPL - Interactive Shell

The REPL is an interactive XCX session. It retains variables, declarations
and VM state across executed input blocks. Use it to try language constructs
without creating a program file.

## Start a session

```sh
xcx
```

JIT is enabled by default. To disable it for the session:

```sh
xcx --no-jit
```

The JIT threshold can also be selected at startup:

```sh
xcx --threshold=100
```

See [Flags and subcommands](flags-and-subcommands.md) for the executable
options. The welcome screen shows the JIT status, warmup threshold, and
shortcuts for running code and opening help. Set `NO_COLOR=1` for a
monochrome interface and input editor.

The multiline editor requires interactive input and output. With redirected
input or output, the REPL reads and evaluates one line at a time.

## Execute input

The first input line has the `xcx › ` prompt. Pressing Enter adds a line with
the aligned `│` continuation marker. Enter alone does not execute the buffer.

Write `!exec` on a new line and press Enter to execute the complete block:

```text
xcx › i: count = 2;
    │ >! count + 3;
    │ !exec
5
xcx › >! count;
    │ !exec
2
```

Semicolons follow the normal language syntax; they do not submit the editor
buffer. The editor starts a new buffer after execution while the session
retains its runtime and declaration state.

## REPL commands

Enter a session command at a fresh prompt and press Enter. These commands
do not need `!exec` or a trailing semicolon.

| Command | Behavior |
| --- | --- |
| `!help` | Show REPL help. |
| `!clear` | Clear the interactive terminal display while retaining session state. |
| `!jit` | Show whether JIT is enabled and the configured warmup threshold. |
| `!reset` | Reset compiler and VM session state while retaining JIT settings. |
| `!exit` | Leave the REPL. |

`!exec` is the editor's submission command for a code buffer. REPL commands
are distinct from executable flags and the `pax`/`doc` subcommands, which are
invoked from the operating system's terminal.

## Editor keys

| Key | Behavior |
| --- | --- |
| Enter | Insert a new input line; submit a `!` command when entered as described above. |
| Left / Right | Move within the current input buffer, crossing line boundaries. |
| Up / Down | Move between lines in the current buffer. |
| Home / Ctrl+A | Move to the start of the current line. |
| End / Ctrl+E | Move to the end of the current line. |
| Tab | Insert four spaces. |
| Backspace / Delete | Delete input; join adjacent lines at a line boundary. |
| Ctrl+D | Leave the session when the input buffer is empty. |
| Ctrl+C | Leave the session while editing input. |

Up and Down edit the current block; they do not browse saved command history.

## Session state

Definitions and values from a successful evaluation remain available to
later evaluations. `!clear` clears the display. `!reset` clears definitions
and bindings and preserves the selected JIT mode and threshold. `!exit`
ends the session.

See the [language reference](../README.md#language-reference) for syntax and semantics.
