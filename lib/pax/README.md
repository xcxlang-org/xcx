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

See the [PAX manual](https://github.com/xcxlang-org/xcx/blob/main/documentation/tooling/pax_manual.md)
for commands, manifests, lockfiles and package publishing.
