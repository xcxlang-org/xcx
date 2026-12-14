# Docker deployment

`xcx deploy docker` exports an application as a Docker Compose bundle. It
checks the source, copies the required application files and generates the
Dockerfile and Compose configuration. Docker Compose builds the application
image and starts its containers.

## Export and run an application

Run these commands from the project directory containing `app.xcx`.

```sh
xcx deploy docker app.xcx --name my-app --dry-run
xcx deploy docker app.xcx --name my-app
cd deploy/docker
docker compose config --quiet
docker compose up -d --build
docker compose logs -f app
```

`--dry-run` validates the deployment without writing files. The export goes
to `deploy/docker` by default. Use `--output DIR` for another destination
inside the project root.

The entry must end with an unconditional top-level `serve:`. Bind the server
to `0.0.0.0` inside the container. Host publishing defaults to `127.0.0.1`
and the application's listening port. For example, an application listening
on port 8080 can be published on host port 9000.

```sh
xcx deploy docker app.xcx --name my-app --publish-port 9000
```

Use `--container-port N` when the application's port is computed at runtime.
This declares the expected port. The application still sets its own listener.

Choose a runtime from the release catalog or supply a registry image pinned
by its SHA-256 digest using `--runtime-image`. See
[runtime images](runtime-image.md) and [all options](../export/options-and-limits.md).

## Application files and settings

Source files and resolved includes are copied automatically. Add other
read-only inputs with `--asset`, persistent directories with `--data-dir`,
and required environment variable names with `--env`.

```sh
xcx deploy docker app.xcx --name my-app --asset public --data-dir uploads=data --env API_KEY
```

Set declared environment variables before starting Compose. The bundle
contains their names, while their values come from the runtime environment.
Existing contents of persistent directories stay outside the bundle.

The [bundle reference](../export/bundle-format.md) describes the generated
files. To deploy changed sources, export to a new output directory and build
the new bundle. An existing identical bundle can be reused. Changed output
files produce a conflict instead of being overwritten.

Stop the application from its bundle directory.

```sh
docker compose stop
```

## Requirements and platforms

Use Docker Engine or Docker Desktop in Linux-container mode, with Buildx
and the Docker Compose plugin. The Docker service must be running for image
builds and containers. Building the compiler needs registry/package network
access and sufficient Docker build memory. Application memory limits are
configured separately.

| Host | Linux container target |
| --- | --- |
| Windows or Linux x86-64 | `linux/amd64` |
| Linux ARM64 or Apple Silicon macOS | `linux/arm64` |

Select the archive for your native CPU architecture. See the
[runtime build and check instructions](runtime-image.md) when building your own image.

## Further guides

- [Load or build a runtime image](runtime-image.md).
- [Configure Compose directly and mount application files](running-apps.md).
- [Container limits](security-profile.md).
- [Volumes and shutdown](data-and-shutdown.md).
- [Rust export API](../export/README.md).
