# Offline deployment

The [Rust application export API](../../deployment/export/README.md) prepares and exports Docker Compose bundles without executing the XCX application. The export entry points are `xcx::deploy::prepare` and `xcx::deploy::export`. `xcx::deploy::run` combines the two and formats the result.

## Plan preparation

`src/deploy/inspect.rs` uses the project inspection frontend in `src/frontend/project.rs` to validate the entry script and its sources. Listener inspection requires a single final top-level `serve:`, checks literal listener options and requires a declared container port when the application computes one. `src/deploy/plan.rs` resolves the target platform and inventory. `src/deploy/runtime.rs` selects a digest-pinned image from the catalog or validates an explicitly supplied reference. `src/deploy/snapshot.rs` records paths and file identities and uses content digests to verify inputs during export.

## Export and publication

`src/deploy/mod.rs` revalidates the inputs before calling `src/deploy/docker.rs` to render the bundle. `src/deploy/output.rs` checks the destination. A dry run performs validation without writing. An existing bundle that matches returns `ExportResult::Identical`. A conflicting destination produces an error. For a new destination, the exporter populates a staging directory and publishes the completed bundle without replacing an existing target.

See [listener requirements](../../deployment/export/options-and-limits.md#listener-inspection) and [publication and recovery](../../deployment/export/publication.md).
