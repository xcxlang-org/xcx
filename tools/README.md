# Tools

Maintenance tools accompanying the compiler. Full manuals for the PAX
package manager and the `xcx doc` error-reference utility live in
[`documentation/tooling/`](../documentation/tooling/).

## docker/runtime/

Native PowerShell and Bash tools for checking an existing local Docker
runtime image, including JIT, restrictions, HTTP, SQLite and shutdown.
They run explicitly and are separate from ordinary compiler tests.
Requirements and commands: [runtime qualification tools](docker/runtime/README.md).

## migrate_block_semicolons/

Migrates 4.4-style decorative block semicolons to the 5.0a bare-block style
(`then`/`do`/`else`/`end` and closing braces take no `;`). PowerShell and sh
variants, string- and comment-aware, **dry run by default** — run without
arguments to preview, pass the confirmed flag to rewrite files in place.

## release_checksums/

Maintainer-side release flow: collects the release artifacts, produces the
`checksums.sha256` / `checksums.sha512` sheets (coreutils format) and signs
them with minisign. The verification side — what a user does with these
files — is documented in
[`documentation/tooling/release_verification.md`](../documentation/tooling/release_verification.md).

## release/

Automated native tests, installers, standalone binaries, Docker qualification,
release checksum sheets and the combined versioned ZIP. Commands, artifact
names and the separate offline signing step:
[CI and release preparation](release/README.md).
