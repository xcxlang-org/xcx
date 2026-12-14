# Check a runtime image

Run these commands with the image tag you intend to use.

```sh
docker run --rm xcx-runtime:local --version
docker image inspect xcx-runtime:local
```

Check the reported XCX version and image architecture. Use the
[Compose example](running-apps.md) to check that the application starts and
responds on the expected port.

To check resource restrictions, HTTP, SQLite and shutdown on a native Docker
host, use the [runtime checkers](../../../tools/docker/runtime/README.md).
They use an existing local image and write a JSON report.
