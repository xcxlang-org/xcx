# CLI Reference

`xcx` runs XCX programs and provides the interactive REPL, PAX package
manager and offline diagnostic reference. This directory documents the
current executable and its terminal commands.

## Command syntax

```text
xcx
xcx [options] <file.xcx> [options] [--] [arguments...]
xcx pax <command> [arguments]
xcx doc <CODE>
xcx doc list
xcx deploy docker <file.xcx> --name <name> [options]
```

With no file or tool command, XCX starts the [REPL shell](repl-shell.md).
A file is compiled and executed using the current working directory;
launching a file does not change that directory to the file's parent.

Quote a file path containing spaces:

```sh
xcx "my project/main.xcx"
```

Executable options can precede `pax` or `doc`. All arguments after the tool
name belong to that tool, which has its own argument handling and exit codes.

See the [deployment command issue](../known_issues.md#docker-deployment-command)
before using `xcx deploy docker` with the current executable.

## Global options

Use `xcx --help` for the executable's usage summary and `xcx --version` for
its release, operating system and CPU architecture. Their aliases and
precedence are described in [Flags and subcommands](flags-and-subcommands.md).

## Flags and subcommands

| Command or option | Reference |
| --- | --- |
| `xcx --version` | [Version](flags-and-subcommands.md#version) |
| `xcx --help` | [Help](flags-and-subcommands.md#help) |
| `xcx --no-jit` | [Disable JIT](flags-and-subcommands.md#disable-jit) |
| `xcx --no-inline` | [Disable inlining](flags-and-subcommands.md#disable-inlining) |
| `xcx --threshold=N` | [JIT threshold](flags-and-subcommands.md#jit-threshold) |
| `xcx --check` | [Source validation](flags-and-subcommands.md#source-validation) |
| `xcx --bytecode` | [Bytecode output](flags-and-subcommands.md#bytecode-output) |
| `xcx pax` | [PAX](flags-and-subcommands.md#pax) |
| `xcx doc` | [Offline diagnostic reference](flags-and-subcommands.md#offline-diagnostic-reference) |
| `xcx deploy docker` | [Docker deployment](flags-and-subcommands.md#docker-deployment) |
| Runtime variables and process exit | [Runtime environment](flags-and-subcommands.md#runtime-environment), [exit behavior](flags-and-subcommands.md#exit-behavior) |

## REPL shell

[REPL - Interactive Shell](repl-shell.md) covers starting a session,
executing multiline input, editor keys, session state and `!` commands.

## Reference

- [Get started](../../README.md#getting-started).
- [Language reference](../README.md#language-reference).
- [Deployment paths](../deployment/README.md).
- [Release verification](../tooling/release_verification.md).
