# Explainer — XCX Error Code Reference Manual

Explainer is the offline error code reference tool for XCX, invoked with `xcx doc`. It looks up compiler and runtime error codes and prints a formatted explanation with a short example directly in your terminal.

---

## Overview

XCX raises errors using short alphanumeric codes such as `S103`, `R305`, `D401` and the mail codes `S501` through `S505` and `R601` through `R612`. Explainer maps each code to a title, series, explanation and example.

```sh
xcx doc S103
xcx doc R305
xcx doc list
```

No network access is required — the entire registry is bundled with the project.

---

## Installation

Explainer ships bundled with the XCX distribution (`lib/explainer` next to the
binary), so `xcx doc` is available wherever the compiler is installed.
No setup step is needed and the tool declares zero dependencies.

The PAX package is named `explainer`. Its `project.toml` declares
`explainer.xcx` as the entry point and lists the source and README files
included by `xcx pax pack`. Publishing additionally requires a GitHub
repository in the package metadata.

---

## Command Reference

`doc` is invoked via `xcx doc <argument>`.

| Command            | Description                                              |
|---------------------|-----------------------------------------------------------|
| `xcx doc <CODE>`    | Look up a single error code and print its explanation.    |
| `xcx doc list`      | Print every registered code, grouped by series.            |
| `xcx doc`           | Print usage help (no argument supplied).                  |

Every command exits 0 on success. A usage error exits 2 and an unknown
code exits 6, so scripts can branch on the outcome without parsing the
output.

---

## Command Details

### `xcx doc <CODE>`

Looks up a single error code (case-insensitive, whitespace-trimmed) and prints its title, series, explanation, and a short code example.

```sh
xcx doc S103
```

```
  S103  Type mismatch
  Series : Semantic

  The type of the value or expression does not match what is expected.
  Check that you are not assigning a string to an integer, or passing
  the wrong type to a function.

  Example
    i: age = "twenty";  --- S103: expected i, got s
```

If the code does not exist in the registry, `doc` prints a not-found message instead of an explanation:

```sh
xcx doc Z999
```

```
doc: unknown error code 'Z999'
Run 'xcx doc list' to see all available codes.
```

The command exits 6 in this case.

---

### `xcx doc list`

Prints every registered error code, sorted alphabetically and grouped under its series header (`Semantic`, `Runtime`, `Database`, etc.).

```sh
xcx doc list
```

```
  XCX Error Codes

  -- Database --
  D401  Remove without where

  -- Runtime --
  R103  Input type mismatch
  R303  Index out of bounds
  R305  Invalid JSON
  ...

  -- Semantic --
  S101  Undefined variable
  S102  Redefined variable
  S103  Type mismatch
  ...
```

---

### `xcx doc` (no arguments)

Prints short usage help when no code is supplied.

```sh
xcx doc
```

```
Explainer — XCX Error Code Reference
Usage:  xcx doc <CODE>
        xcx doc list

Examples:
  xcx doc S103
  xcx doc R305
  xcx doc list
```

---

## Error Code Series

Codes are grouped into series by prefix letter:

| Prefix | Series      | Meaning                                                          |
|--------|-------------|-------------------------------------------------------------------|
| `S`    | Semantic    | Compile-time errors caught before execution (types, scope, syntax-adjacent rules). |
| `R`    | Runtime     | Errors raised while the program is executing (VM, I/O, parsing).  |
| `D`    | Database    | Compile-time errors specific to database/table operations.       |

---

## Notes

- Code lookup is case-insensitive and trims surrounding whitespace. `xcx doc s103`, `xcx doc S103` and `xcx doc " S103 "` resolve identically.
- An unknown code exits with code 6 and points to `xcx doc list`.
