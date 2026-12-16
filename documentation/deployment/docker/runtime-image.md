# Runtime image

The XCX Docker runtime contains the Linux executable with JIT enabled and
the bundled libraries. Select `linux/amd64` for x86-64 or `linux/arm64` for ARM64.

## Load a runtime archive

After [verifying the download](../../tooling/release_verification.md), load the
archive for your architecture.

```sh
docker image load --input xcx-runtime-5.0a-linux-amd64.tar.gz
```

This archive loads as `xcx-runtime:5.0a-linux-amd64`. Use the loaded tag in
your [Compose configuration](running-apps.md).

`xcx deploy docker` selects the runtime from the release catalog. To use a
custom runtime, pass `--runtime-image` with its registry repository and
SHA-256 manifest digest. Replace `REGISTRY/IMAGE` and `DIGEST` with the
actual image reference and 64 lowercase hexadecimal digest characters.

```sh
xcx deploy docker app.xcx --name my-app --runtime-image REGISTRY/IMAGE@sha256:DIGEST
```

Choose an image matching the target platform. A loaded local tag can be used
with the manual Compose configuration. Exported bundles use digest-pinned
registry references.

## Build a runtime archive

The [package builders](../../../packaging/docker/runtime/README.md) combine
building, Docker save/gzip export, import and native runtime checks. From the
repository root on Windows:

```powershell
powershell -NoProfile -File packaging/docker/runtime/build_package.ps1
```

On Linux/macOS:

```sh
bash packaging/docker/runtime/build_package.sh
```

Each invocation uses the native architecture and creates one archive under
`packaging/docker/runtime/dist/`, such as
`xcx-runtime-5.0a-linux-amd64.tar.gz`. Build ARM64 on a native ARM64 host.
Pick a new output path if an archive already exists.
The scripts use the current local context's built-in Docker builder and need
the checking-host dependencies listed in their README.

## Build from the repository root

PowerShell on Windows x86-64:

```powershell
$xcxVersion = (Get-Content -LiteralPath 'lib/VERSION' -Raw).Trim()
docker buildx build --file packaging/docker/runtime/Dockerfile --platform linux/amd64 --build-arg "XCX_VERSION=$xcxVersion" --tag xcx-runtime:local --load .
```

POSIX shell on Linux x86-64:

```sh
xcx_version="$(tr -d '[:space:]' < lib/VERSION)"
docker buildx build --file packaging/docker/runtime/Dockerfile --platform linux/amd64 \
  --build-arg "XCX_VERSION=$xcx_version" --tag xcx-runtime:local --load .
```

On Apple Silicon select `--platform linux/arm64` and a matching native builder.

The repository root is the build context. The adjacent
[`Dockerfile.dockerignore`](../../../packaging/docker/runtime/Dockerfile.dockerignore)
allowlists Cargo manifests, linker configuration, Rust sources, selected
bundled-library sources/version and the license. Tests, benchmarks, databases,
private PAX settings, Git metadata and unrelated workspace files are excluded.
Do not replace this with a repository-wide copy.

## Pinned inputs

| Input | Identity |
| --- | --- |
| Builder | `rust:1.93.1-bookworm@sha256:7c4ae649a84014c467d79319bbf17ce2632ae8b8be123ac2fb2ea5be46823f31` |
| Runtime base | `debian:bookworm-slim@sha256:99c0b25c46d0214d5a2091092e7908907dcaecd6a962cde0ac700acee222b6f3` |
| Rust dependencies | Repository `Cargo.lock`, enforced by `cargo build --release --locked` |
| XCX release | Required `XCX_VERSION`, checked against `lib/VERSION` and the built executable |
| Revision label | Optional `SOURCE_REVISION`; supply only an accurate source identity |

The base digests identify multi-platform indexes with the following Linux members.

| Platform | Rust member | Debian member |
| --- | --- | --- |
| `linux/amd64` | `sha256:1d33950f982ca6411f5e0ee4850be46e03f066f1a9efaeb41922a0e59497c9c2` | `sha256:a3bba7dc7dbcc1f37c2856c51fc9a7fac96608f50cb87b1b4e4d8b8c85ae988e` |
| `linux/arm64` | `sha256:e469417188261e17b3ec9c14a54c2802beafe400bf9baf9688fdb5294d925c06` | `sha256:7ccb8b5b60c7654f5b795d94ee7d751cd0811500803f0b09cefcd555e755a55a` |

Digest pinning fixes the selected base contents. Debian package installation
still resolves configured repositories at build time, so identical source
inputs do not promise byte-identical images. Preserve the resulting package
inventory and image identity, review changes explicitly, and qualify each
changed image. A digest alone is not publisher authentication or a security audit.

## Contents and runtime layout

The builder installs `mold` for the existing x86-64 Cargo linker configuration.
It does not set `target-cpu=native`, disable JIT or replace ordinary runtime
behavior. SQLite uses the crate's bundled dependency. Compiler sources, Cargo
and Rust tools remain in the build stage.

| Path or setting | Contract |
| --- | --- |
| `/opt/xcx/bin/xcx` | Release executable, JIT enabled |
| `/opt/xcx/lib` | Matching `mathlib`, PAX source, Explainer source and `VERSION` |
| `/opt/xcx/share/xcx` | License, Cargo lock, source/runtime hashes, toolchain information and installed Debian package inventory |
| `/app` | Root-owned working directory |
| `/app/data` | Empty directory, mode 0750, owned by `10001:10001` for explicit writable mounts |
| User | `10001:10001`, account `xcx`, no login shell or writable home |
| Entrypoint | `['/opt/xcx/bin/xcx']` |
| Default arguments | `['--help']` |
| Stop signal | `SIGTERM` |

The runtime includes Debian's shell/base tools, CA certificates, timezone
data and native GCC support library. Application-specific executables belong
in an explicitly maintained derivative image. No package manager runs at
application startup. The version argument must match `lib/VERSION`.

## Inspect identities and integrity

```sh
docker run --rm xcx-runtime:local --version
docker run --rm xcx-runtime:local --help
docker image inspect xcx-runtime:local
docker run --rm --entrypoint /bin/sh xcx-runtime:local -c \
  'cd /opt/xcx && sha256sum -c share/xcx/runtime.sha256'
```

`xcx-runtime:local` is a mutable local tag. An image ID identifies the actual
contents; changing a tag does not update running containers. Source hashes
record selected build bytes, including local changes. A revision label does
not prove a clean checkout.

For a local image, use the [runtime checks](qualification.md). For a
downloaded archive, follow the [release verification guide](../../tooling/release_verification.md).
