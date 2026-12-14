# Release packaging

This directory contains the maintained recipes and resources for building
XCX distribution packages. Run package builds from the repository root after
building the release executable on the target platform.

| Target | Build entry point |
| --- | --- |
| Windows x86-64 | [Inno Setup definition](windows/xcx-setup.iss) |
| Linux x86-64 / ARM64 | [Native package builder](linux/build_package.sh) |
| macOS ARM64 | [Package builder](macos/build_package.sh) |
| FreeBSD | [Package builder](freebsd/build_package.sh) |
| Linux Docker runtime | [PowerShell/Bash archive builders](docker/runtime/README.md) |

The repository-level `lib/` remains the canonical bundled library tree.
Windows packaging reads that tree and `target/release/xcx.exe` directly.
Native installers and the Docker runtime omit the PAX demo. Native
installers also omit the local sample project under `lib/pax/new/`.
Source archives exclude working notes and the retired Windows library copy.
Platform package builders write generated archives under their own
ignored `dist/`; the Inno Setup output directory is also ignored.

Docker qualification tools live under [tools/docker/runtime/](../tools/docker/runtime/README.md).
The control application lives under [tests/fixtures/docker/](../tests/fixtures/docker/runtime.xcx).
Package construction, runtime qualification and release publication are
separate operations. Building a package does not publish a release.

The [CI and release guide](../tools/release/README.md) documents the separate
test and distribution workflows, standalone binaries, SHA-256/SHA-512 sheets and the
versioned ZIP containing all selected distribution files. XCX 5.0a is still
in development; CI artifacts are preparation outputs, not published releases.

## Linux distribution packages

The [Test XCX workflow](../.github/workflows/tests.yml) runs the complete
release test suite on native Ubuntu x86-64 and ARM64 runners with the pinned
Rust toolchain. The [Build XCX distribution workflow](../.github/workflows/ci.yml)
separately builds the native binaries and matching bundled libraries. Run both
workflows on the same source revision. ARM64 tests use native execution.

For 5.0a, download the matching installer archive from the workflow artifacts:

| Native processor | Installer archive |
| --- | --- |
| x86-64 / Intel / AMD | `xcx-installer-linux-amd64-v5.0a.tar.gz` |
| ARM64 / AArch64 | `xcx-installer-linux-arm64-v5.0a.tar.gz` |

Both archives contain the same `xcx-installer-linux/` installation layout;
the `xcx` executable matches the named processor. The packager also checks
its version/platform and refuses a target that differs from the native host.
Local native building uses:

```sh
cargo build --release --locked
bash packaging/linux/build_package.sh
```

An explicit `--architecture amd64` or `--architecture arm64` validates the
native selection; it does not enable cross-building. Archive names include
architecture on both targets; the old unqualified Linux archive name is no
longer emitted. Failed input copies stop packaging. Rebuilding preserves
other archives under `dist/` and refreshes only the installer staging tree
and selected output archive.

The reusable [Docker runtime packages workflow](../.github/workflows/check-docker-runtime.yml)
builds and checks `xcx-runtime-5.0a-linux-amd64.tar.gz` and
`xcx-runtime-5.0a-linux-arm64.tar.gz`. These are Docker images; the installer
archives above are for running XCX directly on Linux. The main CI workflow
collects the selected passing archives and generates both checksum sheets.
Sign them offline before publication. Workflows upload artifacts without
publishing releases.

Native ARM64 release support still requires a passing run of the corresponding
workflow. The current PAX binary self-upgrade selects a Linux asset by operating
system only; architecture-aware ARM64 self-upgrade remains a separate release
gate. This packaging change does not modify PAX.
