# Docker runtime qualification tools

These tools qualify an existing local XCX runtime image. They are maintainer
tools, independent of `src/deploy/` and ordinary `cargo test --release`.
Neither implementation runs Python, installs dependencies or pulls an image.

| Host | Entry point | Checking-host requirements |
| --- | --- | --- |
| Windows | `check_runtime.ps1` | Windows PowerShell 5.1 or PowerShell 7, Docker CLI and Compose |
| Linux or macOS | `check_runtime.sh` | Bash 3.2 or later, curl, jq 1.6 or later, Docker CLI and Compose |

Use a local running Linux-container engine and a matching native CPU
architecture. Run from the repository root:

```powershell
powershell -NoProfile -File tools/docker/runtime/check_runtime.ps1 -Image xcx-runtime:local -Platform linux/amd64 -Report temp/docker-runtime-check/report.json
```

```sh
bash tools/docker/runtime/check_runtime.sh \
  --image xcx-runtime:local --platform linux/amd64 \
  --report temp/docker-runtime-check/report.json
```

Select `linux/arm64` on native ARM64. Missing dependencies, inaccessible
engines, unavailable images and failing checks produce nonzero exit status.
Help does not require Docker. Reports are UTF-8 JSON; the Bash report requires
jq to be available before execution. Neither tool grants daemon access.

The maintained runtime [Dockerfile](../../../packaging/docker/runtime/Dockerfile)
lives under `packaging/docker/runtime/`. The
[control application](../../../tests/fixtures/docker/runtime.xcx) lives under
`tests/fixtures/docker/`. The [application guide](../../../documentation/deployment/docker/running-apps.md)
provides a separate Compose example. The tools locate the control application relative
to their own paths; they do not generate or modify it. Image building,
archive export and checking are combined by the
[package builders](../../../packaging/docker/runtime/README.md).

Both check image/native identity, UID/capabilities/seccomp, actual filesystem
restrictions, kernel resource limits, executable JIT mappings, arithmetic and
bundled includes, HTTP/JSON/workers, SQLite persistence and rollback, and
graceful/forced shutdown. Each run labels its containers and volume with a
unique owner. Cleanup verifies that owner and removes only that run's
resources. Failed cleanup is a failing result. Reports may contain container
logs; do not use an image containing confidential test configuration.

Read [qualification and recorded platform evidence](qualification.md)
before claiming release support. Bash syntax compatibility does not qualify
macOS or ARM64; real native execution remains required.
