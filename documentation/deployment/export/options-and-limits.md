# Options and limits

Use these options with `xcx deploy docker ENTRY --name NAME`. The
[Rust preparation API](README.md) accepts the same arguments beginning with
`docker`. Scalar options occur
once. Unknown options, missing values, duplicate declarations, conflicting
paths and invalid ranges fail. `--` ends option parsing. Help is available
before filesystem inspection or runtime selection.

## Options

| Input | Meaning / default |
| --- | --- |
| Entry | Required project source file |
| `--name NAME` | Required stable Compose project identity |
| `--root DIR` | Application root; default is the supplied invocation directory |
| `--output DIR` | Bundle destination inside the root; default `deploy/docker` |
| `--platform PLATFORM` | `linux/amd64` or `linux/arm64`; default follows the host map below |
| `--runtime-image REF` | Explicit SHA-256-pinned operator image; otherwise use the qualified release catalog |
| `--container-port N` | Required declaration for a dynamic application port; a literal port must match |
| `--publish-port N` | Host port; defaults to the container port |
| `--publish-host IP` | Host-side IP literal; default `127.0.0.1` |
| `--asset PATH` | Repeatable read-only input file or directory inside the project |
| `--data-dir NAME=PATH` | Repeatable stable named writable directory mapping |
| `--env NAME` | Repeatable required runtime variable name; values are never obtained |
| `--restart POLICY` | `no`, `on-failure`, `unless-stopped`; default `no` |
| `--memory SIZE` | Positive integer bytes or lowercase `b`, `k`, `m`, `g` binary-size suffix; default `512m` |
| `--cpus N` | Positive decimal with at most three fractional digits; default `1.0` |
| `--pids-limit N` | Positive `u32`; default `256` |
| `--dry-run` | Export validates without writes |
| `--help` | Return preparation help without reading an application |

A relative root resolves against the absolute invocation directory. Entry
and output resolve against the selected root. Asset/data paths are relative
and cannot traverse parents. Include paths retain including-file semantics.
Project/volume names have at most 63 ASCII lowercase letters, digits, `_` or
`-`, beginning with a letter or digit. Environment names follow
`[A-Za-z_][A-Za-z0-9_]*`, at most 255 bytes. Ports are in 1..65535. CPU quotas
are stored as checked integer millicpus, not floating-point approximations.

## Platform and runtime identity

| Native host | Default container target |
| --- | --- |
| Windows x86-64 | `linux/amd64` |
| Linux x86-64 | `linux/amd64` |
| Linux ARM64 | `linux/arm64` |
| macOS ARM64 | `linux/arm64` |

Use `--platform` to select a target explicitly or when your host has no
default target. Supply `--runtime-image` when the catalog has no entry for
that target.

An explicit OCI reference includes a repository and a lowercase SHA-256 digest
of 64 hexadecimal digits. Check the publisher, image contents and architecture
before using a custom image. Plans label explicit images `OperatorSupplied`
and catalog images `QualifiedCatalog`. Use a bundled-library root whose
`VERSION` matches the generator.

## Listener inspection

The checked AST must end with one unconditional top-level `serve:`. Multiple,
conditional or nested servers are outside this profile. A literal port must
match any declaration; a dynamic port requires `--container-port`. This flag
declares an expected value and does not set a variable or rewrite source.

An omitted host means the ordinary `127.0.0.1`. Known loopback listeners fail
with a container-network diagnostic. Nonliteral/hostname listeners retain a
runtime-verification requirement. No DNS query, constant evaluator, route
execution, host rewrite or generated health endpoint is introduced.

## Inventory and immutability

Only the checked source/include closure and explicit assets enter the plan.
Project layout is preserved; selected bundled modules map below `lib/`.
Relocation uses the expander's shared include-candidate ordering. Changed
selection, absolute host include literals, Windows separators and ambiguous
file/case mappings fail. Missing dependencies are not installed automatically.

Names retain their spelling. Case-folding and Unicode compatibility
normalisation collisions are rejected, including in parent directories.
Use distinct source, asset, output and data paths. DOS device names,
credential directories and the `.xcx-stage-` namespace are reserved.

Data mappings and environment names are sorted independently of flag order.
Export carries the declared data paths. Existing data stays outside the bundle.

`DeploymentPlan` exposes read-only getters. `entries()` returns sorted paths,
kinds, lengths and file hashes. Directories have no invented content hash.
`verify_inputs()` detects identity, byte, library-version and membership changes
through the same admission policy. This is not isolation from a compromised
host account or proof of runtime network/environment correctness.

## Capacity limits

| Limit | Value |
| --- | ---: |
| Arguments / one argument / aggregate | 1024 / 16 KiB / 1 MiB native units |
| Inventory namespace / discovered asset entries | 10000 each, including directories |
| Export depth / component / relative path | 64 / 255 UTF-8 bytes / 4096 UTF-8 bytes |
| One binary asset / total exported file bytes | 256 MiB / 512 MiB |
| Generated bundle namespace | 20000 entries |
| Generated control-file text | 16 MiB |

Source/expansion budgets use the [shared frontend defaults](../../compiler/frontend/source_loading.md#default-inspection-budgets):
2 MiB per source, 32 MiB distinct source bytes, 512 physical sources, include
depth 64, 2048 include directives, 64 MiB parsed expansion, 100 retained
diagnostics and 64 KiB diagnostic message bytes.
