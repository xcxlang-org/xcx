# Source loading and project inspection

`src/frontend/source_loader.rs` owns source I/O. `src/frontend/project.rs`
combines loading, parsing, include expansion and semantic checking into
`inspect_project`. It returns a checked AST/interner, approved source records,
include edges and the span-file path registry. It does not construct a VM,
compile executable bytecode, evaluate application initialization, invoke PAX,
start a shell, or access a package registry.

This is a library inspection boundary. It does not add an executable command.
The existing CLI and REPL keep their ordinary parsing/reporting behavior.

## Loading policies

`Expander` defines the include search order, including relative lookup and
the math/PAX/doc redirects. It also handles aliases, duplicate includes and
cycles. With `SourceLoader::unrestricted()`, the loader canonicalizes each
candidate and returns its resolved path. `SourceLoader::read_unrestricted()`
supplies the ordinary entry-file read.

`SourceLoader::scoped(project, library, excluded, limits)` accepts one project
root and an optional explicit bundled-library root. The library root must
differ from the project root; when it lies inside the project, the more
specific library origin takes precedence. Excluded subtrees are explicit
project-relative paths or absolute paths inside the project root.

Inspection resolves a relative entry against the selected project root.
The entry must have project origin. Include lookup tries the including
directory and its redirects, then project `lib`, then the selected bundled
library. Only a missing candidate permits the next lookup candidate. Denied,
unreadable, invalid or changed inputs fail rather than select another module.

## Admission and reading

`probe` can report a missing candidate, return an opaque `ApprovedSource`,
or fail with a scoped admission error. It does not read file contents.
Scoped roots and path components are opened
relative to directory handles with no-follow operations supplied by
`cap-std`/`cap-fs-ext`. Root ancestors are checked too. Symbolic links,
Windows reparse points/junctions, non-regular inputs and root escapes are
rejected. Traversal through `..` can return within a checked root, but cannot
escape it or bypass examination of a cancelled directory component.

The scoped reader rejects private metadata names (`.git`, `.pax_config`,
`.env`, `.env.*`), credential directories (`.ssh`, `.aws`, `.azure`, `.gnupg`),
the reserved `.xcx-stage-` namespace, declared excluded paths, non-UTF-8 component names,
control characters, reserved filename punctuation and trailing spaces/dots.
Windows exclusions compare path components using the native ordinal
case-insensitive API. Network/device prefixes are outside the Windows
scoped-root model. Unrestricted execution does not inherit these policies.

Internal deployment consumers use the same admission walk for regular binary
files and directories. Approved binary files retain scope authority and are
opened with regular-file/snapshot checks before streaming. Directory admission
does not read children; bounded inventory traversal belongs to
[deployment planning](../../deployment/export/options-and-limits.md#inventory-and-immutability).

In scoped mode, the approved object retains the opened file and its
size/modification snapshot. A private authority token binds it to the
issuing loader. `read_source` checks that authority, regular-file metadata
and budgets before decoding bounded UTF-8 bytes, then checks metadata again.
Unrestricted mode reads the resolved path.

Physical identities use maintained native-file handles. Source records
retain those identities after inspection and share approved text with
`Arc<str>`. `verify_source` can recheck a record with a configured scoped
loader. Before successful inspection, all physical records and separately
selected include paths are checked again for identity and byte changes.
These read boundaries are not a sandbox against a compromised host account.

## Inventory and spans

The source inventory deduplicates physical files, including hard links.
Each include edge records the including source ID, selected source ID,
literal spelling, selected path/origin and source span. Distinct path
selections are retained even when their physical file is shared.

Aliased expansion still receives a separate span-file ID for every parse.
Thus source identity IDs and span-file IDs are different namespaces.
`file_paths[span.file]` selects the corresponding host path; file zero is
the entry. The ordinary expander's `file_sources` display/source registry
remains available to existing reporting callers.

## Diagnostic collection

`Parser::new_collecting` shares a bounded `DiagnosticCollector` across the
entry and nested parsers. Parser errors and the lexer-error drain both use
it. Included parse failures abort inspection, and semantic errors are
collected after expansion. No stdout/stderr capture or redirection is used.

Collected diagnostics reuse `Diagnostic`, `Severity` and `Span`. Messages
are static lexical/syntax/type/include validation categories with exact
spans. Raw parser/type messages can contain source values and are not copied
into inspection diagnostics. Source lines, literal values and credentials
are not printed by collection. Ordinary parser constructors still report
their existing messages through `Reporter`.

`ProjectError` exposes collected diagnostics, their file registry, a
truncation flag and an optional typed `SourceError`. Its display message is
static. Native I/O details and host paths are internal context for the
caller, not an instruction to print raw source or absolute paths.

## Default inspection budgets

| Limit | Default | Counts |
| --- | ---: | --- |
| `file_bytes` | 2 MiB | One source before decoding |
| `total_bytes` | 32 MiB | Distinct physical source bytes, including entry |
| `files` | 512 | Distinct physical sources |
| `include_depth` | 64 | Nested include depth |
| `include_expansions` | 2048 | Encountered include directives, including duplicates |
| `expanded_bytes` | 64 MiB | Source bytes parsed, counting repeated aliases |
| `diagnostics` | 100 | Retained diagnostic records |
| `diagnostic_bytes` | 64 KiB | Retained diagnostic message bytes |

Limits are explicit caller policy and do not change language limits or
ordinary file execution. Invalid budget configurations fail. Reaching a
diagnostic budget truncates collection and still fails inspection.
These counters do not claim an exact bound on total allocator/AST memory.

## Capability APIs

The rooted loader uses the directory capabilities from [cap-std](https://docs.rs/cap-std/4.0.3/cap_std/fs/struct.Dir.html),
[cap-fs-ext](https://docs.rs/cap-fs-ext/4.0.3/cap_fs_ext/trait.DirExt.html), and
[same-file](https://docs.rs/same-file/1.0.6/same_file/struct.Handle.html).
