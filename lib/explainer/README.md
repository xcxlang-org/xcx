# Explainer

Offline reference for XCX compiler and runtime diagnostic codes.

```sh
xcx doc S103
xcx doc R305
xcx doc list
```

Works fully offline — no network required. The tool ships bundled with the
XCX distribution (`lib/explainer` next to the binary), so `xcx doc` is available
wherever the compiler is installed.

## PAX package

The package uses `project.toml` with the name `explainer` and the entry point
`explainer.xcx`. Run `xcx pax test` in this directory to check diagnostic
coverage and explanations, then `xcx pax pack` to create the release ZIP
from the declared file list. Attach `pax-explainer-1.4.0.zip` to the `v1.4.0`
GitHub release in `xcx/expaliner`. Review the metadata with
`xcx pax publish --dry-run`, then run `xcx pax publish` with a registry
account authorized for that repository.

## Exit codes

Success exits 0. A usage error (no argument) exits 2 and an unknown code
exits 6, so scripts can branch on the outcome without parsing the output.
