# Flags and Subcommands

This reference describes the current `xcx` executable. See the
[CLI overview](README.md) for invocation syntax and the
[REPL shell](repl-shell.md) for interactive commands.

## Version

```sh
xcx --version
```

Print the XCX version, operating system and CPU architecture, then exit
successfully. Aliases: `-v`, `version`.

## Help

```sh
xcx --help
```

Print executable usage and exit successfully. Aliases: `-h`, `help`.

For ordinary file invocations, help and version are recognized anywhere
in the argument list, before opening the file or initializing runtime
shutdown handling. Help takes precedence if both are supplied. These global
checks do not replace the bundled tools' own help handling.

## Disable JIT

```sh
xcx app.xcx --no-jit
```

`--no-jit` executes without the JIT compiler. It also applies when starting
the REPL. JIT is enabled by default.

## Disable inlining

```sh
xcx app.xcx --no-inline
```

`--no-inline` disables the HIR inline optimization pass when compiling a
file. This pass is enabled by default. The option does not disable JIT.

## JIT threshold

```sh
xcx app.xcx --threshold=100
xcx app.xcx --th=25
```

`--threshold=N` sets the JIT compilation warmup threshold. `--th=N` is its
alias. The default is `50`.

Use the `=` form. The value must fit an unsigned 32-bit integer: `0` through
`4294967295`. Invalid values exit with code `1`. Zero is accepted; disabling
JIT explicitly uses `--no-jit`.

## Source validation

```sh
xcx app.xcx --check
```

`--check` reads and expands source, then validates syntax and types without
compiling executable bytecode or running the application. Successful
validation exits `0`; source or input failures exit `1`.

The option applies to file invocations, not PAX/doc command dispatch. Source
files must be readable and includes must resolve. If both `--check` and
`--bytecode` are supplied, `--check` takes precedence.

## Bytecode output

```sh
xcx app.xcx --bytecode
```

`--bytecode` compiles source, prints its constants and bytecode, then exits
without running the application. Successful output exits `0`; source or
input failures exit `1`. This option applies to file invocations, not PAX/doc
command dispatch.

The output is a diagnostic representation. It may contain source constant
values and native pointer values; it is not a portable executable or stable
serialization format.

## PAX

```text
xcx pax <command> [arguments]
```

Run the bundled PAX project and package manager. Put `pax` immediately after
`xcx`. PAX owns its subcommands, arguments and command-specific exit codes.
See the [PAX manual](../tooling/pax_manual.md) for the complete command reference.

## Offline diagnostic reference

```text
xcx doc <CODE>
xcx doc list
```

Look up a diagnostic code or list the available entries using the bundled
offline tool. Put `doc` immediately after `xcx`. See the
[Explainer manual](../tooling/explainer.md) for code categories, arguments and
tool-specific exit behavior.

## Docker deployment

```sh
xcx deploy docker app.xcx --name my-app --dry-run
xcx deploy docker app.xcx --name my-app
```

Export a Docker Compose bundle to `deploy/docker`. `--dry-run` validates the
inputs and destination without writing files. From the bundle directory,
run `docker compose up -d --build` to build and start the application.

See [Docker deployment](../deployment/docker/README.md) for application
requirements and examples, [options and limits](../deployment/export/options-and-limits.md)
for the complete option list, and [deployment exit codes](../deployment/export/publication.md#error-and-exit-classes).

## Combining options

Supply each option once. Ordinary separate arguments are sufficient:

```sh
xcx app.xcx --no-inline --th=25
```

XCX also supports its legacy pipe-separated argument form:

```sh
xcx app.xcx "--no-jit | --bytecode"
```

Quote this form so the shell passes it as an argument. An unquoted `|` is
a shell pipeline. XCX splits arguments containing `|`, so that character
cannot be preserved inside an argument or file path by shell quoting.

## Runtime environment

These variables configure file execution, including the bundled tools.
They are environment variables, not `xcx` command-line flags.

| Variable | Default | Behavior |
| --- | --- | --- |
| `XCX_MAX_RAM_MB` | `8192` | Watchdog threshold in MiB. `0` disables the watchdog. A missing, invalid, negative or out-of-range value uses the default. |
| `XCX_WATCHDOG_DEBUG` | Unset | When present, print watchdog samples and allocator statistics after execution. Even an empty value or `0` enables these diagnostics. |
| `XCX_SHUTDOWN_GRACE_MS` | `20000` | HTTP drain interval in unsigned milliseconds. Invalid or unrepresentable values fail before application execution. |

The memory watchdog samples every 100 ms and terminates with a nonzero code
when the sampled MiB value exceeds its configured threshold or sampling
fails. Windows measures current private committed memory; Linux, macOS and
FreeBSD measure peak resident memory. Their values describe different
metrics. The watchdog is not an OS memory reservation or a container limit.
The interactive REPL does not start this file-execution watchdog.

Unix SIGINT, SIGTERM and SIGHUP request shutdown; Windows Ctrl+C and
Ctrl+Break request shutdown. HTTP stops admitting work and allows admitted
requests to finish within the configured grace interval. Cancellation then
has another 5000 ms before forced nonzero termination. Non-server work enters
cancellation immediately, and a second signal forces nonzero termination.
A fully drained server exits successfully unless execution reported an error.

Pure native JIT loops and blocked native calls can require the final process
deadline. Shutdown does not add automatic database commits or run language
recovery arms for an OS signal. See
[process shutdown](../language/io_terminal.md#process-shutdown) for the complete
runtime contract and [Docker shutdown](../deployment/docker/data-and-shutdown.md#sigterm-and-grace-intervals) for the container stop interval.

To set a value for the current PowerShell session:

```powershell
$env:XCX_MAX_RAM_MB = '512'
xcx app.xcx
```

For one invocation in a POSIX shell:

```sh
XCX_MAX_RAM_MB=512 xcx app.xcx
```

## Exit behavior

| Outcome | Exit code |
| --- | --- |
| Help, version, successful validation/bytecode output or normal successful file completion | `0` |
| File access, parsing, include expansion, type checking, invalid threshold/runtime setup or uncaught runtime failure | `1` |
| Cancelled or forced runtime shutdown | Nonzero |
| `halt.fatal @code` | The explicit code supplied by the program, subject to the operating system's exit-code representation |

PAX and doc define their own command-specific codes. For example,
`xcx doc Z999` exits `6` for an unknown code. See their manuals rather than
assuming that every tool failure exits `1`.
