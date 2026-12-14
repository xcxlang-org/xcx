# Docker runtime release archives

The package builders build XCX, export a compressed Docker image, load that
archive back into Docker and run the eight native runtime checks. Only a
passing image is published as a new archive under `dist/`. They neither
publish a GitHub release nor push an image to a registry.

## Build a package

Run from the repository root on a native supported host with a running local
Linux-container engine, Docker Buildx and Compose.

Windows PowerShell 5.1 or PowerShell 7, using the Windows tar utility:

```powershell
powershell -NoProfile -File packaging/docker/runtime/build_package.ps1
```

Linux/macOS with Bash 3.2 or later, curl, jq 1.6 or later, gzip and tar:

```sh
bash packaging/docker/runtime/build_package.sh
```

The platform defaults to `linux/amd64` on x86-64 or `linux/arm64` on ARM64.
The selected platform, native host and local daemon must match. Each invocation
produces one architecture; emulation does not qualify the other package.
The scripts use the current context's built-in Docker builder. Image builds
need network access to the pinned upstream bases and package repositories.
The tools install nothing on the checking host.

Version comes from repository `lib/VERSION`. For 5.0a the outputs are:

```text
dist/xcx-runtime-5.0a-linux-amd64.tar.gz
dist/xcx-runtime-5.0a-linux-arm64.tar.gz
```

Build the second archive on its matching native architecture, or use the
reusable/manually dispatched **Docker runtime packages**
[workflow](../../../.github/workflows/check-docker-runtime.yml). It builds on
separate native Ubuntu x86-64/ARM64 runners and uploads one archive artifact
per architecture, with execution evidence uploaded separately.

The [Build XCX distribution workflow](../../../.github/workflows/ci.yml) calls
this workflow when the `docker` option is selected in a manual run. It collects both archives alongside
native installers/binaries, generates checksum sheets and produces the
combined release ZIP. See [CI and release preparation](../../../tools/release/README.md).

## Files to attach to the release

1. Collect the two passing `.tar.gz` files from native builds or the workflow
   artifact downloads. GitHub's artifact ZIP contains the runtime `.tar.gz`.
2. Put those two `.tar.gz` files alongside the ordinary XCX installers.
3. Include them in the existing [signed release checksum sheets](../../../documentation/tooling/release_verification.md).
4. Attach the archives and the existing checksum/signature files to the same
   GitHub Release. Build logs and qualification reports stay as development
   evidence; they are not extra required runtime downloads.

The compressed file is a standard
[Docker image save archive](https://docs.docker.com/reference/cli/docker/image/save/).
After verifying its signed release checksum, a user can import it with:

```sh
docker image load --input xcx-runtime-5.0a-linux-amd64.tar.gz
```

This restores the local tag `xcx-runtime:5.0a-linux-amd64`. ARM64 uses the
corresponding archive/tag. [Docker load](https://docs.docker.com/reference/cli/docker/image/load/)
accepts the compressed archive directly. Use the loaded tag with a manual
Compose configuration, or select a digest-pinned registry image for
[`xcx deploy docker`](../../../documentation/deployment/docker/README.md).

## Optional arguments and evidence

| Purpose | PowerShell | Bash |
| --- | --- | --- |
| Explicit native platform | `-Platform linux/amd64` | `--platform linux/amd64` |
| Accurate full source revision | `-SourceRevision FULL_SHA` | `--source-revision FULL_SHA` |
| Another output directory | `-OutputDirectory DIR` | `--output DIR` |
| Execution evidence directory | `-EvidenceDirectory DIR` | `--evidence-dir DIR` |
| Help without Docker | `-Help` | `--help` |

No Git command runs automatically. Omitted source revision is recorded as
empty, not invented. A GitHub run supplies its actual `GITHUB_SHA`. Existing
archive files are never replaced; choose another output directory for a
rebuild you want to compare. The output filesystem must support same-directory
file moves on Windows or hard links for Bash's exclusive publication.
A successful build retains the versioned local
image tag and removes its unique temporary build tag/staging. Failure attempts
to restore a pre-existing version tag; it never prunes unrelated images.

Evidence defaults to a unique ignored `temp/docker-runtime-package/` directory.
It records build/process logs, Buildx metadata, saved image configuration,
qualification and `package.json` with platform/version, image config digest,
archive SHA-256 and local store identity. A config digest and an engine's image
store identity are different fields. This evidence does not replace release
signatures. Image byte-for-byte reproducibility is not promised.

`Dockerfile` and `Dockerfile.dockerignore` use the repository root as their
build context. [Runtime-image documentation](../../../documentation/deployment/docker/runtime-image.md)
defines the pinned inputs and contents. The
[control application](../../../tests/fixtures/docker/runtime.xcx) is outside
the image context. Build, checking and archive creation do not depend on
`programs/`; its optional Compose example can be removed independently.
