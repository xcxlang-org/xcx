# doc

XCX compiler error code reference tool.

```sh
xcx doc S103
xcx doc R305
xcx doc list
```

Works fully offline — no network required. The tool ships bundled with the
XCX distribution (`lib/doc` next to the binary), so `xcx doc` is available
wherever the compiler is installed.

## Exit codes

Success exits 0. A usage error (no argument) exits 2 and an unknown code
exits 6, so scripts can branch on the outcome without parsing the output.
