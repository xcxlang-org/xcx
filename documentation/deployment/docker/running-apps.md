# Running applications

Load or build an [XCX runtime image](runtime-image.md) and select your Docker
context. This example uses `xcx-runtime:local`. Set `image` to the tag you loaded
if it differs.

## Start the HTTP example

Save the following as `app.xcx` in your application directory.

```xcx
fiber health(json: req -> json) {
    yield net.respond(200, <<< {"ok": true} >>>);
    return <<< {} >>>;
}

serve: app {
    host = "0.0.0.0",
    port = 8080,
    workers = 2,
    routes = ["GET /" :: health]
}
```

Save this Compose configuration alongside it as `compose.yaml`.

```yaml
services:
  app:
    image: xcx-runtime:local
    command: ["app.xcx"]
    ports:
      - "127.0.0.1:8080:8080"
    volumes:
      - "./app.xcx:/app/app.xcx:ro"
      - "app_data:/app/data"
    init: true
    read_only: true
    cap_drop: [ALL]
    security_opt: ["no-new-privileges:true"]
    tmpfs: ["/tmp:rw,noexec,nosuid,nodev,size=64m,mode=1777"]
    mem_limit: 512m
    memswap_limit: 512m
    cpus: 1.0
    pids_limit: 256
    logging:
      driver: local
      options:
        max-size: "10m"
        max-file: "3"
    stop_signal: SIGTERM
    stop_grace_period: 30s
    restart: "no"

volumes:
  app_data:
```

Run these commands from the directory containing both files.

```sh
docker compose config --quiet
docker compose up -d
docker compose logs app
```

Read the response in PowerShell:

```powershell
Invoke-RestMethod -Uri 'http://127.0.0.1:8080/'
```

Or use a host HTTP client:

```sh
curl --fail http://127.0.0.1:8080/
```

The endpoint returns `{"ok":true}`. Compose publishes it on host loopback.
The host port must be free. A bind failure is reported; no alternate port is
selected. Relative mount paths resolve relative to the Compose file.
`compose config` without `--quiet` may print interpolated environment values.

## Files, arguments and updates

The runtime entrypoint is `/opt/xcx/bin/xcx`. Arguments after the image name,
or in Compose's `command` list, go directly to XCX. Without replacement
arguments, the runtime prints help. See [flags and subcommands](../../cli-reference/flags-and-subcommands.md).

The working directory is `/app`; bundled libraries are under `/opt/xcx/lib`.
The example mounts its source read-only at `/app/app.xcx`. For another
application, explicitly supply the entry, resolved project modules and assets
with their relative layout intact. Read-only directory binds must be readable
and traversable by UID 10001.

XCX reads and compiles the entry at startup. Restart a bind-mounted application
to use changed source bytes. No watcher, package installation, missing-module
download or source rewrite is provided. Copying sources into a derivative
image fixes those source bytes in that image. Keep credentials, databases,
uploads and logs outside application image layers.

An [exported bundle](../export/bundle-format.md) is a frozen copy. Editing
the original project does not update it; generating a new bundle is an
explicit step before building an updated application image.

Linux paths are case-sensitive. Shell commands and native dependencies must
exist in the container. Add required executables to a maintained derivative
image rather than installing packages during startup.

## Environment and network settings

Declare runtime environment mappings explicitly in Compose or Docker.
`env.get()` reads the resulting container environment. `PORT` does not change
the listener unless application code reads it. Secret values belong in
operator-controlled runtime configuration, not build arguments, source or
image layers. Export records variable names and generates required mappings;
see [environment encoding](../export/bundle-format.md#environment-and-encoding).

A file secret can be added in an operator-owned Compose override. Keep the
source file outside the exported build context and mount it read-only at an
explicit application-relative location, for example:

```yaml
services:
  app:
    volumes:
      - type: bind
        source: /absolute/operator/private/token.txt
        target: /app/secrets/token.txt
        read_only: true
```

Use a host-native absolute source path, including on Windows. The file must
already exist and be readable by container UID/GID 10001 under the host/engine
permission model. Check this permission deliberately; startup does not change
ownership or grant broad permissions. Application code reads `secrets/token.txt`
through `store.read`. Its path is not an automatic `env.get` convention.
Pass both files when starting the application.

```sh
docker compose -f compose.yaml -f compose.override.yaml up -d
```

The application's listener address and the host's published address are
separate: `0.0.0.0` inside the container can be published only on host
`127.0.0.1`. Public publishing is an explicit operator choice. TLS, external
proxies, authentication and firewall policy remain operator/application
configuration. Docker does not change XCX's outbound HTTP policy or worker
semantics. Health routes, replicas and probes are not injected.

For persistent state and stopping/restarting the application, continue to
[data and shutdown](data-and-shutdown.md).
