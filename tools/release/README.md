# CI and release preparation

XCX 5.0a is in development. These workflows prepare and test release files;
they do not publish GitHub Releases, push images, commit files or create tags.

## Workflow entry points

| Workflow | Trigger | Scope |
| --- | --- | --- |
| [Test XCX](../../.github/workflows/tests.yml) | Manual | Complete release tests on Windows x86-64, Linux x86-64/ARM64 and macOS ARM64; optional FreeBSD tests |
| [Build XCX distribution](../../.github/workflows/ci.yml) | Manual | Native installers/binaries on Windows x86-64, Linux x86-64/ARM64 and macOS ARM64; collect checksums and combined ZIP |
| [macOS HTTP transport deadlines](../../.github/workflows/macos-http-deadlines.yml) | Manual | Run `http_transport_deadlines` on macOS ARM64 and record test output in the job log |
| [Docker runtime packages](../../.github/workflows/check-docker-runtime.yml) | Manual or selected in Build XCX distribution | Build/export/import and qualify both native Linux runtime images |
| [Experimental FreeBSD package](../../.github/workflows/build-freebsd.yml) | Manual or called by the test/distribution workflow | FreeBSD release tests with `tests_only`, or installer and standalone binary |

Pushes, tags and pull requests leave these workflows idle. Docker and
FreeBSD packages are off by default in the distribution run. FreeBSD tests are
off by default in the test run. FreeBSD excludes the single JIT
speed guard because executable-memory restrictions may force interpretation.
The full native matrix runs all standard release tests. The Docker workflow
runs eight runtime qualification checks.

Use **Actions > Test XCX > Run workflow** to test a source revision. After it
passes, use **Actions > Build XCX distribution > Run workflow** on the same
revision to build the distribution. Keep the selected branch at the tested
commit, or select the same immutable tag for both runs. Compare the source
revision recorded by both workflows before publication. Test success is checked
by the maintainer; the distribution workflow runs independently and does not
automatically enforce a previous passing test run.

Select Docker and FreeBSD in the distribution workflow if their packages are needed. A failed selected job
prevents collection. Standalone Docker and FreeBSD runs upload platform assets.
Collection downloads assets from the same CI run only.

Use **Actions > macOS HTTP transport deadlines > Run workflow** to check the
HTTP timeout contract on a single runner. The job uses the same pinned Rust
toolchain and release flags as the full macOS job.

Rust 1.93.1 and `Cargo.lock` are used for the four native jobs; FreeBSD uses
the VM's package-manager Rust. Every Cargo build/test uses `--release --locked`.
Native Linux and macOS test jobs run Cargo tests in a pseudoterminal so raw
terminal scenarios exercise actual terminal I/O. CI receives Cargo's exit status.
`lib/VERSION` supplies the public version. Tag builds reject a mismatched tag.
Windows requires Inno Setup 6, included in the selected hosted runner.

## Downloads

| Artifact | Contents |
| --- | --- |
| `release-native-<platform>-<architecture>-v<version>` | One platform's installer and standalone binary |
| `release-runtime-linux-<architecture>-v<version>` | One qualified Docker image archive |
| `xcx-release-assets-v<version>` | All selected installers/binaries/runtime archives, `checksums.sha256`, `checksums.sha512` |
| `xcx-release-v<version>` | `xcx-release-v<version>.zip` plus `.zip.sha256` and `.zip.sha512` |
| `evidence-tests-*` | Test logs and source/toolchain evidence from Test XCX |
| `evidence-native-*` / `evidence-freebsd` / `docker-runtime-*` | Build or qualification logs and source/toolchain evidence |

GitHub wraps workflow artifacts in a download ZIP. The combined artifact
contains the actual versioned release ZIP and its two checksum sidecars.
Artifacts expire after 14 days; download them before expiry.

The combined ZIP has a flat layout, matching the individual release assets:

| File | Purpose |
| --- | --- |
| `xcx.exe` | Windows x86-64 standalone binary |
| `xcx-linux` | Linux x86-64 standalone binary; retained PAX lookup name |
| `xcx-linux-arm64` | Linux ARM64 standalone binary |
| `xcx-macos` | macOS ARM64 standalone binary; retained PAX lookup name |
| `xcx-setup-v<version>.exe` | Windows installer |
| `xcx-installer-linux-amd64-v<version>.tar.gz` | Linux x86-64 installer |
| `xcx-installer-linux-arm64-v<version>.tar.gz` | Linux ARM64 installer |
| `xcx-installer-macos-v<version>.tar.gz` | macOS ARM64 installer |
| `xcx-runtime-<version>-linux-amd64.tar.gz` | Optional Docker x86-64 runtime |
| `xcx-runtime-<version>-linux-arm64.tar.gz` | Optional Docker ARM64 runtime |
| `xcx-freebsd`, `xcx-installer-freebsd-v<version>.tar.gz` | Optional experimental FreeBSD files |
| `checksums.sha256`, `checksums.sha512` | Digests of exactly the selected distribution files |

The installer archives contain their binaries, libraries, installer scripts
and resources. Use those archives for installation; standalone Unix binaries
may need `chmod +x` after downloading. PAX's existing OS-only self-upgrade does
not select ARM64 separately; this workflow does not change PAX.

The checksum sheets cover the individual files. ZIP sidecars cover the
combined ZIP separately, avoiding a self-referential checksum. ZIP contents
are reopened and hashed against the staged files before upload. Missing,
empty, duplicated or unexpected files stop collection; no partial platform
set is silently accepted.

## Local commands

Use PowerShell 7 from the repository root:

```powershell
cargo test --release --locked
cargo build --release --locked
./tools/release/build_native.ps1 -Platform windows -Architecture amd64 `
    -Iscc 'C:/Program Files (x86)/Inno Setup 6/ISCC.exe' -Out temp/windows-release
./tools/release/assemble_release.ps1 -Artifacts temp/downloaded-platform-assets `
    -Out temp/prepared-release -IncludeDocker -IncludeFreeBSD
```

`build_native.ps1` also accepts native `linux`/`macos` and the supported
architecture. It checks the host and binary version before packaging.
Windows packages read `target/release/xcx.exe` and the repository's `lib/`
directly; stale copies under `packaging/windows/bin` or `lib` are not inputs.
The installer version, output name and embedded binary digest are computed
by Inno Setup from the current inputs without rewriting source files.

For local collection, place only distribution files in the input directory
or its subdirectories. Exclude evidence, GitHub wrapper ZIPs and preexisting
checksum sheets. Both scripts refuse an existing output directory.

## Signing and publication

CI produces unsigned checksum sheets. For the first signed release, generate
the minisign key offline with `minisign -G`. Keep the private key outside
the repository and CI. Publish the public key through a trusted release
channel as `xcx-release.minisign.pub`.

Download `xcx-release-assets-v<version>` from a passing distribution run. Confirm
the planned platform assets and sign both sheets offline.

```sh
minisign -Sm checksums.sha256 -s /offline/path/minisign.key
minisign -Sm checksums.sha512 -s /offline/path/minisign.key
```

The [download verification guide](../../documentation/tooling/release_verification.md)
shows how to check the published files.
The 4.4.1 release's asset naming is the reference for standalone binaries,
the Windows installer, macOS installer and checksum sheets; Linux installer
names now include architecture as already required by the Linux packager.

To include signatures in the combined ZIP, create a separate directory with
`checksums.sha256.minisig`, `checksums.sha512.minisig` and
`xcx-release.minisign.pub`. Reassemble the exact original inputs into a new
output directory:

```powershell
./tools/release/assemble_release.ps1 -Artifacts temp/downloaded-platform-assets `
    -Out temp/signed-release -IncludeDocker -IncludeFreeBSD -Signatures temp/release-signatures
```

Use the same optional-platform switches as the original run. The script
regenerates the sheets and verifies both signatures with minisign before
including them and the public key. It never reads the private key. Verify
the public-key identity independently before trusting the signatures.
Publish the individual assets/sheets/signatures and the final combined ZIP
with its sidecars through the maintainer's separate release process.

For a manually collected set of installers and binaries, use the checksum
tools after building all distribution files. Keep wrapper ZIPs, combined
ZIPs and logs outside the input directory.

```powershell
powershell -NoProfile -File tools/release_checksums/release_checksums.ps1 `
    -Artifacts <release-dir> -Out <release-dir>
```

```sh
sh tools/release_checksums/release_checksums.sh --out <release-dir> <release-dir>
```

The [Windows installer definition](../../packaging/windows/xcx-setup.iss)
has optional Authenticode signing via SignTool. Configure it separately from
minisign if signing Windows executables.
