# PAX package manager

PAX manages XCX projects and dependencies.

Run `xcx pax` to open the interactive menu. Select **Help** or use
`xcx pax --help` to see the command list.

```sh
xcx pax new example_app
cd example_app
xcx pax run
```

Add a dependency with `xcx pax add <package>`. Run `xcx pax install` to
install the dependencies declared in `project.toml`. Run `xcx pax pack` to
build a release ZIP from the project's declared files.

Run `xcx pax update` to refresh all project dependencies, or
`xcx pax update <package>` to refresh one. Exact version requirements remain
pinned; use `xcx pax add <package>@<version>` to change a pinned requirement.
`xcx pax upgrade tools` updates the tools bundled with the XCX installation.

## Publishing

Run `xcx pax pack` in this directory and attach the resulting
`pax-pax-1.0.0.zip` to the `v1.0.0` GitHub release in `xcx/pax`.
Run `xcx pax publish --dry-run` to review the metadata, then
`xcx pax publish` with a registry account authorized for that repository.

See the [PAX manual](https://github.com/xcxlang-org/xcx/blob/main/documentation/tooling/pax_manual.md)
for commands, manifests, lockfiles and package publishing.
