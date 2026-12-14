# Publication and errors

Publication here means making a complete bundle visible in a local output
directory. It does not mean pushing an image or deploying to a remote host.
The [export API](README.md) owns these writes; renderers do not discover files
or start processes.

## Input and destination validation

Export checks retained input identities/bytes before rendering and again
after copying. Binary assets stream through a 64 KiB buffer with size,
metadata and content-hash checks. The complete staged bundle is verified.
Changed inputs fail rather than produce a mixed snapshot.

Output traversal uses no-follow directory operations. Links, Windows reparse
points, unexpected kinds, source/data overlap and unrelated content fail.
An existing bundle must match the complete actual namespace and file hashes:
identical content returns `Identical` without writes. Changed, missing, extra
or manually edited entries are conflicts. A pre-existing empty directory is
not owned by the generator and is not replaced.

`--dry-run` performs render/input/existing-output validation without creating
output, parents, staging, locks or caches. A valid preparation plan alone
does not prove that existing output can be reused.

## Staging and exclusive publication

A new bundle is written with exclusive file creation into one uniquely owned
sibling staging directory. Missing output parents are created one component
at a time. On Unix the staging root starts with mode 0700; Windows retains
inherited ACLs. Staged file/directory handles close before publication.

Native no-replace operations provide the same-filesystem visibility boundary:

| Host | Operation |
| --- | --- |
| Linux | `renameat2` with `RENAME_NOREPLACE` |
| macOS | Directory-relative `renameatx_np` with `RENAME_EXCL` |
| Windows | `MoveFileExW` without replacement or cross-volume-copy flags |

An unsupported host/filesystem operation fails. There is no exists-then-rename,
copy/delete replacement, force overwrite, backup-renaming or marker merge.
If a competing export completes first, its destination is compared without
replacement. Identical content can return `Identical`; other contents conflict.

Ordinary failure cleans only owned staging and newly created parents while
those parents remain empty. Unrelated content and existing destinations are
preserved. Choose a new output directory for a changed bundle and review it.

## Interruption and recovery

Staging names contain a stable output-path discriminator and random suffix.
Random names do not enter generated artifacts. A matching existing staging
path is reported as unfinished or concurrent, with an explicit recovery path;
the generator does not adopt or delete it. Concurrent calls can therefore
return a conflict that requires retrying after the other call finishes.

Rust unwinding cleans owned staging. Abrupt termination may leave it behind.
Inspect the reported path and active operations before deciding to remove
an incomplete export. Cleanup failures retain the original failure and the
cleanup cause. Publication is not a universal crash-durability transaction
or isolation from a compromised host account. Network/UNC roots are outside
the approved source/output model.

## Error and exit classes

`DeployError` exposes `kind()`, `exit_code()`, `diagnostic()`, an optional
underlying cause, and `recovery_path()` for unfinished staging or failed cleanup.
Recovery paths are quoted in display output. `diagnostic()` formats a stable
deployment category and, when available, a quoted project-relative or explicitly
labelled bundled-library path with line/column positions. Collector truncation
is reported. Source diagnostics retain the shared frontend's spans and file IDs.
The display omits diagnostic-message contents, source excerpts, literal values,
environment values and raw operating-system causes. Trusted library callers
can still inspect the original structured cause; do not dump that chain as
user-facing output.

`xcx deploy docker` uses the following exit codes. The Rust API exposes the
same mapping through `DeployError::exit_code()`.

| Exit code | Meaning |
| --- | --- |
| 0 | Help, valid dry-run, written bundle or identical output |
| 1 | Local I/O, catalog, serialization or publication failure |
| 2 | Invalid arguments, unsupported scope or capacity limit |
| 4 | Output/integrity conflict or changed planned input |
| 5 | Source validation failure |
| 6 | Missing input or qualified runtime |

Use the [Docker deployment guide](../docker/README.md) for command-line
generation and startup, or the [export example](README.md) for Rust integration.
