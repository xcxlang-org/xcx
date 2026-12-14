# Bundle format

The [export API](README.md) produces ordinary editable files and a frozen
application snapshot. The default destination is `deploy/docker`:

```text
deploy/docker/
  compose.yaml
  deployment.json
  README.md
  build/
    Dockerfile
    .dockerignore
    app/
    writable/
```

`app/` contains the actual approved inputs with their relative layout.
`writable/` is present only for declared data directories. Absent project
directories are not invented. Docker receives only `build/`, using
`build.context: ./build` and `dockerfile: Dockerfile`. The project root,
private PAX configuration, host `.env`, databases and secret values are not
implicit inputs.

## Dockerfile and source snapshot

The application Dockerfile derives from the selected digest-pinned runtime;
it does not rebuild the compiler. Fixed-root JSON-array COPY operations copy
the approved snapshot. The entrypoint contains the absolute XCX binary and
a `./`-prefixed entry argument, including for entries beginning with a dash.
The inherited runtime CMD is cleared. There is no startup shell, source
rewrite, arbitrary RUN hook or dependency installation.

Source and asset bytes remain unchanged. Application inputs are copied with
root ownership and explicit mode 0755, making files/directories readable and
traversable independently of the host umask. The service's root filesystem is
read-only. Native execution still requires the selected runtime and application
dependencies; generation does not prove that they work.

Editing the original project does not update an old bundle. A build from
that bundle uses its old snapshot until a new export is explicitly made.
Editing generated files or snapshot inputs changes the recorded identity;
rerunning export then detects a conflict instead of overwriting those edits.

## Writable directories

Each declared data path becomes an empty directory under `build/writable/`
and a stable named volume mapping to the relative path under `/app`.
No existing database or data contents are copied. The writable tree is copied
with UID/GID 10001 and mode 0750 before the root-owned application tree, so
shared application parents regain root ownership.

Check ownership on existing volumes before starting the application.
Mapping names remain independent of declaration order. Review volume
contents before assigning an existing name to a different path.
See [data and shutdown](../docker/data-and-shutdown.md).

## Compose profile

The generated profile retains UID/GID 10001, `/app`, init, read-only root,
dropped capabilities, no-new-privileges, Docker default seccomp, bounded
tmpfs/logs, explicit ports/quotas/restart settings, and SIGTERM with a
30-second stop interval. The memory/swap allowance equals the memory limit.
Only declared volumes and environment mappings are emitted.
Defaults are listed in the [security profile](../docker/security-profile.md).
Generation does not inject a health check, change workers, configure TLS or
start containers.

## Environment and encoding

Generated documents use UTF-8 and LF, with a final newline. Export preserves
the bytes of input source files.

Intended required runtime expressions use `${NAME?NAME must be supplied}`
from validated names. They reject unset variables and permit explicitly empty
values. Literal dollar signs in other Compose values use Compose's `$$`
encoding; YAML quoting alone does not suppress interpolation. Runtime values
are never read by the generator or embedded in its manifest.

## Manifest and instructions

The sorted `deployment.json` records:

- schema, generator release, runtime release/reference/platform/trust;
- entry, listener facts and runtime-verification requirements;
- declared ports, budgets, restart policy, data mappings and environment names;
- relative file/directory inventory, kinds/roles, lengths and file SHA-256 hashes;
- hashes of generated control files, including Dockerfile and Compose.

Directories have no file-content hash. The manifest excludes its own record
to avoid a recursive self-hash. Host absolute input paths, timestamps, random
staging identities and runtime environment values are excluded. A manifest or
digest does not authenticate a publisher, and byte-identical Docker images
are not promised by byte-identical bundle generation.

`README.md` contains the declared settings, review/build/run instructions and
runtime boundaries. Commands are run from the bundle directory. The manifest
is provenance, not a second configuration language read by Docker.
See [publication](publication.md) for exact comparison and regeneration rules.
