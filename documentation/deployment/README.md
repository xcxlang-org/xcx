# Deployment

| Task | Guide |
| --- | --- |
| Export and run an application with `xcx deploy docker` | [Docker deployment](docker/README.md) |
| Load or build an XCX runtime image | [Runtime image](docker/runtime-image.md) |
| Run an XCX HTTP application with Compose | [Running applications](docker/running-apps.md) |
| Export a Compose bundle from Rust | [Export API](export/README.md) |
| Inspect or update an exported bundle | [Bundle format](export/bundle-format.md), [publication and recovery](export/publication.md) |

`xcx deploy docker app.xcx --name my-app` exports a bundle to `deploy/docker`.
From that directory, run `docker compose up -d --build` to start the application.

## Docker operation

- [Overview, requirements and platforms](docker/README.md).
- [Runtime-image builds and digest identities](docker/runtime-image.md).
- [Compose, application files, arguments and environment](docker/running-apps.md).
- [Security profile and resource budgets](docker/security-profile.md).
- [Data, SQLite and shutdown](docker/data-and-shutdown.md).

## Application export

- [API and example](export/README.md).
- [Options, inspection and limits](export/options-and-limits.md).
- [Bundle format](export/bundle-format.md).
- [Publication, recovery and error classes](export/publication.md).

Use [release verification](../tooling/release_verification.md) to check a
downloaded XCX runtime archive.
