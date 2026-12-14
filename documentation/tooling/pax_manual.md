# PAX Package Manager

PAX creates XCX projects, installs dependencies, and indexes packages published through GitHub Releases. Run it with `xcx pax <command>`.

Run `xcx pax` to open the interactive menu. Use the arrow keys to navigate,
Enter to select, and Esc to go back or quit. Select **Help** for the command
list and use the arrow keys to change pages. `xcx pax -h` and
`xcx pax --help` print the command list. PAX also prints the list when
standard input or output is redirected.

## Project manifest

```toml
[package]
name = "example_app"
version = "0.1.0"
description = "An XCX project"
repository = "example-org/example_app"
main = "src/main.xcx"
files = ["src/main.xcx"]

[dependencies]
mathlib = "4.4.1"
otherlib = "*"
ghlib = "github:example-org/ghlib@1.2.0"
```

Use a lowercase package name and a semantic version. The default entry point is `src/main.xcx`. PAX accepts `author`, `description`, `license`, `main`, `repository` and `xcx` as optional string metadata, plus `tags` and `files` as arrays of strings. The `[package]` and `[dependencies]` tables support quoted string values, comments and multiline string arrays. Dependency keys are the names used under `lib/`.

| Requirement | Resolution |
| --- | --- |
| `"1.2.3"` or `"=1.2.3"` | Exact registry version |
| `"*"` | Latest registry version when first resolving or updating |
| `"github:owner/repo@1.2.3"` | GitHub release tagged `v1.2.3` or `1.2.3` |
| `"github:owner/repo@*"` | Latest GitHub release when first resolving or updating |
| HTTPS URL ending in `.xcx` | Standalone source file pinned by SHA-256 |

## Installation and lockfile

`xcx pax add mathlib@4.4.1` installs the package and records the exact requirement in `project.toml`. `xcx pax add github:owner/repo@1.2.3` installs the first ZIP asset in that GitHub release. Use `xcx pax install` to install all declared dependencies.

PAX installs each package under `lib/<name>/`. It uses a package's `files` list when present and otherwise omits common non-runtime files. `xcx pax clone` copies the full package to `./<name>/`.

Commit `pax.lock` with the project. Each entry records the source, exact version, URL, format, byte count, SHA-256, and installation path. Installed entries matching the lock can be reused offline. A reinstall uses the locked URL and verifies the hash before extraction. For an indexed ZIP, PAX uses the registry's advertised size and SHA-256. For a direct GitHub asset, PAX uses the release asset digest when available and records the downloaded digest. Legacy file manifests are hashed as downloaded.

`xcx pax update [package]` resolves again within the declared requirements. An exact requirement stays pinned and a wildcard can advance to a new version. A changed payload at the same locked version fails verification.

## Publishing

Set `[package].repository` to `owner/repo` or its HTTPS GitHub URL. Run
`xcx pax pack` in the project directory to create
`pax-<name>-<version>.zip`. PAX prints the archive path, its size in bytes
and its SHA-256 digest.

`[package].files` must list at least one regular file, using relative paths
with `/` separators. Include `[package].main` in this list if it is set.
PAX adds `project.toml` at the root of the archive automatically. It
rejects duplicates, links, version-control paths, environment files,
PAX credentials and local PAX state. An existing ZIP is preserved.

Create a GitHub release whose tag matches the manifest version and attach
the ZIP produced by `pack`. Then register that release:

```sh
xcx pax login <token>
xcx pax publish --dry-run
xcx pax publish
```

The default tag is `v<version>`. Use `--tag <tag>` for a matching tag without
the prefix. The dry run shows the package, version, repository and tag.
Publishing requires a verified developer or administrator account. Open
**Profile → GitHub Repositories**, install the PAX GitHub App on the public
repository, and verify access using a GitHub account with Maintain or
Admin access. PAX checks the permission again on each publication. An
administrator reviews the first package in PAX.

The registry checks the ZIP against `project.toml`, computes
its own SHA-256 and returns the digest and publication status. An existing
version keeps its original asset and hash.

## Commands

| Command | Purpose |
| --- | --- |
| `new <name>` | Create a project with `project.toml` |
| `pack` | Create a release ZIP from `project.toml` and its declared files |
| `add <package>` | Resolve, install, and declare a dependency |
| `install` | Install declared dependencies into `lib/` |
| `install --global <package> ...` | Install into the XCX installation library |
| `update [package]` | Refresh one or all declared dependencies |
| `remove <package>` | Remove a declaration, its lock entry and its managed installation |
| `clone <package>` | Unpack a package as a standalone project |
| `run [path]` | Install missing dependencies and run the entry point or specified script |
| `test [file]` | Run the project's tests or a specified test script |
| `search <query>` | Search the registry |
| `info <package>` | Show registry package metadata |
| `outdated` | Compare the lock with available versions |
| `login <token>`, `logout`, `whoami` | Manage and inspect the registry session |
| `publish [--tag <tag>] [--dry-run]` | Index a tagged release ZIP |
| `upgrade <xcx\|tools\|all> [--check]` | Check or upgrade the installed compiler and tools |

PAX uses `https://pax.xcxlang.com/` by default. A project's `.pax_config`
can specify a `registry` URL, set `color` to `false` to disable colors,
or set `anim` to `false` to disable live progress. On an interactive
terminal, PAX shows a download status and counts the files written
during installation.

| Exit code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | Local I/O failure |
| `2` | Invalid arguments, invalid project manifest, or authentication required |
| `3` | HTTP, registry or release lookup failure |
| `4` | Package integrity or format failure |
| `5` | Project execution or test failure |
| `6` | Missing project, package, dependency, or target |
