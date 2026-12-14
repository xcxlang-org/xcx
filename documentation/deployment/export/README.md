# Application export API

Use the XCX Rust library to export an application as a Docker Compose bundle.
For command-line deployment, use [`xcx deploy docker`](../docker/README.md).

## Preview an export

Pass a registry image reference pinned by SHA-256 to `--runtime-image`.
The example assumes the current directory is the project root and contains
`app.xcx`. The source must end with an unconditional top-level `serve:`.
See [listener requirements](options-and-limits.md#listener-inspection).

```rust
use std::ffi::OsString;

fn preview_export(runtime_image: &str) -> Result<String, xcx::deploy::DeployError> {
    let args = [
        "docker", "app.xcx", "--name", "example-app",
        "--runtime-image", runtime_image, "--dry-run",
    ].map(OsString::from);

    xcx::deploy::run(&args)
}
```

The returned text shows the target platform, runtime image, listener, ports,
resource limits, required environment variable names and data mappings. A
dry run writes no files. Remove `--dry-run` to write the bundle to
`deploy/docker`, or choose a directory with `--output`.

From the generated bundle directory, supply the required variables and run
`docker compose up -d --build`. Use [bundle format](bundle-format.md) to
review the generated files before building.

## Prepare and export separately

`xcx::deploy::prepare(args, invocation_dir, library_root)` consumes native
`OsString` arguments beginning with `docker`, or the single argument
`--help`. Pass an absolute invocation directory and an optional
bundled-library root. It returns `Preparation::Help` or
`Preparation::Planned(DeploymentPlan)`. Preparation is read-only and
validates sources, the listener and the files to include.

`xcx::deploy::export(&plan)` renders and verifies a bundle, then returns:

| Result | Meaning |
| --- | --- |
| `ExportResult::DryRun` | Rendering/input/output validation succeeded; nothing was written |
| `ExportResult::Written` | A complete new bundle was published without replacing a destination |
| `ExportResult::Identical` | The complete existing bundle matches; nothing was written |

The API runs offline and leaves existing application data directories alone.
See [options and limits](options-and-limits.md) for inputs and
[publication and recovery](publication.md) for conflicts and errors.
