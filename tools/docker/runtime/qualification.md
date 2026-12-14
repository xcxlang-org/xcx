# Maintainer record for runtime qualification

This record describes the October 2026 runtime and archive checks.
Runtime checks qualify a specific image on a specific native host/engine.
They are separate from the library export tests and ordinary
`cargo test --release`, which does not require Docker.

## Run the checker

On Windows with Windows PowerShell 5.1 or PowerShell 7, Docker and a local
matching image, run from the repository root:

```powershell
powershell -NoProfile -File tools/docker/runtime/check_runtime.ps1 -Image xcx-runtime:local -Platform linux/amd64 -Report temp/docker-runtime-check/report.json
```

On Linux or macOS, use Bash 3.2 or later, curl and jq 1.6 or later:

```sh
bash tools/docker/runtime/check_runtime.sh \
  --image xcx-runtime:local --platform linux/amd64 \
  --report temp/docker-runtime-check/report.json
```

On native ARM64 choose `--platform linux/arm64` (Bash) or
`-Platform linux/arm64` (PowerShell). Checking-host dependencies are not
installed in the image. Neither checker requires Python.

The [PowerShell](../../../tools/docker/runtime/check_runtime.ps1) and
[Bash](../../../tools/docker/runtime/check_runtime.sh) checkers fail if
Docker is missing, host/daemon/image architectures disagree, restrictions are
absent or a check fails. They never pull an image and pin checks to the local
image ID. Emulation is not native qualification. Containers and volumes have
unique ownership labels; cleanup removes only resources created by that run.

Checks cover identity/integrity, native security/resource restrictions,
executable JIT memory, bundled includes and arithmetic, HTTP/JSON, workers,
SQLite persistence/rollback/integrity, and graceful/forced shutdown. Read the
actual report before claiming support; a syntax check is insufficient.

## Native CI workflow

The reusable/manually dispatched [workflow](../../../.github/workflows/check-docker-runtime.yml)
builds runtime archives on native Ubuntu x86-64 and ARM64 runners. Each package
is saved, compressed, imported and checked through the ordinary package builder.
It uploads the passing `.tar.gz` separately from build logs/metadata,
engine/Compose versions, image inspection and qualification reports. It does
not publish to a registry or create a GitHub Release. The existence of an
ARM64 job is not evidence that it has run successfully.

Windows Desktop and Apple Silicon Desktop checks are separate evidence.
Linux CI does not qualify Desktop integration or a native Darwin executable.
Generator/native runtime checks on macOS ARM64 remain distinct from Linux
arm64 container checks.

The [main CI workflow](../../../.github/workflows/ci.yml) prepares native
Windows x86-64, Linux x86-64/ARM64 and macOS ARM64 checks. It verifies the
native Rust host and runs the complete release suite, including the library,
scoped-loader, planning, export and command suites. Ordinary Cargo tests do
not require Docker. The separate runtime jobs build and qualify Docker archives.
The [release guide](../../../tools/release/README.md) describes triggers,
artifact collection and offline signing. Hosted execution remains pending.

## Generated-application workflow

`tests/deploy_workflow.rs` contains an explicitly ignored container workflow.
It exercises the generated Dockerfile and Compose files, rather than binding
the maintained runtime fixture directly into a runtime container.

On a native supported checking host with a local engine, Compose and an
independently checked runtime image available under its real repository digest:

```sh
export XCX_DEPLOY_TEST_RUNTIME='your-reviewed-repository@sha256:YOUR_VERIFIED_DIGEST'
export XCX_DEPLOY_TEST_PLATFORM='linux/amd64'
cargo test --release --test deploy_workflow generated_application_workflow -- --ignored --exact --nocapture
```

In PowerShell assign the same values through `$env:XCX_DEPLOY_TEST_RUNTIME`
and `$env:XCX_DEPLOY_TEST_PLATFORM`. An optional `XCX_DEPLOY_TEST_DOCKER` selects
an explicit Docker executable path. The selected image must already be local;
the build also needs the referenced registry or its verified cached metadata.
A local image tag/store digest alone does not create a remotely resolvable
repository. The checker rejects remote engines and architecture mismatches.
Use `linux/arm64` on native ARM64. This explicit test fails if its prerequisites
are absent; ordinary `cargo test --release` leaves it ignored.

The application includes a project module and bundled math, an explicit asset,
a required environment variable, a file secret mounted outside the image
context, and SQLite under a declared named volume. Test output and command
logs are retained in one unique `xcx-workflow-*` directory under the checking
host's native temporary directory. The test prints its exact path. Use a
filesystem supporting the documented exclusive-publication operation; a
Windows drive mounted through WSL is not equivalent to native Linux storage.
Compose resources have a unique project identity; cleanup checks that identity
and removes only that test project's resources. No operator projects are stopped.

The initial Windows Desktop run passed export/build/start/HTTP, actual UID and
read-only restrictions, literal-dollar mount/argument handling, empty-volume
ownership, restart/recreation persistence and admitted-request SIGTERM draining.
It used the recorded 2026-10-28 amd64 runtime through a separate loopback-only
test registry. The expanded Windows run also passed SQLite-consistent backup,
explicit transactional restoration, rollback after bounded nonzero shutdown
and integrity checks after restarting. This evidence does not qualify a new
runtime build, ARM64 or macOS.

## Evidence status

The recorded Linux amd64 image was built and checked on 2026-10-28:

| Checking environment | Engine | Compose | Result |
| --- | --- | --- | --- |
| Windows x86-64, Docker Desktop 4.95.0 | 29.8.2 | 5.6.0 | All eight runtime checks passed |
| Ubuntu 26.04 x86-64, WSL2, standalone Engine | 29.9.2 | 5.6.1 | All eight runtime checks passed on the same image |
| Native ARM64 and Apple Silicon Desktop | Not executed | Not executed | Not qualified |

The native PowerShell 5.1 and Bash replacements each passed all eight checks
on 2026-10-30 against the same recorded image on Windows Desktop and native
Linux x86-64 under WSL2, respectively. Both runs cleaned their owned Docker
resources. These results qualify the replacement checkers on those hosts;
they do not qualify a rebuilt release image or macOS/ARM64. The GitHub
workflow now invokes Bash; execution of that revised workflow is pending.

Native [package builders](../../../packaging/docker/runtime/README.md) now
perform these checks on the image imported from their newly generated archive.
The control application resides under `tests/fixtures/docker/`; package
building and qualification do not depend on the optional `programs/` tree.
Local amd64 archive checks are recorded separately from the older image below;
the package workflow and native ARM64 archive execution remain pending.

### Local runtime archive checks, 2026-10-30

| Package builder | Native platform | Result |
| --- | --- | --- |
| Bash on Ubuntu WSL2, Engine 29.9.2 / Compose 5.6.1 | Linux x86-64 | Archive built, imported and all eight checks passed |
| Windows PowerShell 5.1 on Desktop, Engine 29.8.2 / Compose 5.6.0 | Linux x86-64 | Archive built, imported and all eight checks passed |
| PowerShell 7 on the same Windows Desktop engine | Linux x86-64 | Archive built, imported and all eight checks passed |

The Linux-produced archive was also imported on Windows Desktop and passed
all eight checks there. These are unsigned local development artifacts with
an omitted source-revision label, not published official releases. Formal
release acceptance, native ARM64/Apple Silicon and the revised workflow
remain pending. Different builds/compression implementations are not claimed
to produce byte-identical archives.

Image manifest/store ID:
`sha256:a84ffe4c293d4dbe87b31f71473156c653665fb1515abbccac024a017618c9b0`.
Build config digest:
`sha256:09a11517f649eb5069e613a1c0ab46c7fdd9a69630cd66b1ea6edc7b31558698`.
These are different descriptors of the same recorded build. Its observed
uncompressed size is 153888466 bytes.

The manual Compose example returned HTTP 200 before and after a stop/start
cycle on Windows Desktop; that qualification run's test project and empty
test volume were removed. This record does not describe or remove any
operator's separately started example.

These results apply to that image. Later compiler changes do not qualify a
rebuilt image automatically. Native ARM64, authenticated official image
publication and qualification of the current release images remain pending.
See [runtime-image identity](../../../documentation/deployment/docker/runtime-image.md)
and the [application export API](../../../documentation/deployment/export/README.md).
