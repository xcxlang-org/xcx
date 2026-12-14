# Data and shutdown

## Volumes and SQLite

The [Compose example](running-apps.md#start-the-http-example) mounts the
`app_data` volume at `/app/data`. Use relative `data/...` paths to write there.
The runtime prepares the empty mount target with owner `10001:10001` and mode
0750. Export creates [volume mappings](../export/bundle-format.md#writable-directories)
from declared data directories.

For SQLite, choose a relative database path such as `data/app.db`. Keep its
whole directory writable for journal, WAL and SHM sidecars. Transactions and
`sync()` remain application operations. The image does not import, commit,
migrate or repair databases automatically, and existing databases are not
copied into an exported image context.

Grant UID/GID `10001:10001` write access to existing volumes and bind mounts.
Under the read-only profile, send application writes to a writable mount.

Named volume identity depends on the deliberate Compose project and volume
key. Export keeps declared name-to-path mappings stable when flags are
reordered. Changing those names or reusing a name for another path requires
operator review; it is not a data migration. A single application instance
is the baseline; SQLite file locking does not provide distributed storage.

Back up using a SQLite-consistent mechanism or after stopping writers. Copying
only the main file during writes is not a guaranteed backup. Application-image
rollback does not roll back database schema or contents.

An application can deliberately create a consistent SQLite snapshot with
`db.exec("VACUUM INTO 'data/backup.db'")` (with `yield` inside a fiber).
The destination must be a new file in a declared writable directory. Export
the resulting backup to separate operator-controlled storage and verify it;
keeping the only backup on the same volume does not protect against volume loss.

Stop writers before restoring a backup. Restore the database into the
declared writable directory, check that the application user can read and
write it, then start the application.

## Stop, restart and retain data

Run these commands from the directory containing `compose.yaml`.

```sh
docker compose stop
docker compose start
docker compose down
```

`down` removes the example containers/network and retains named volumes.
Volume removal is a separate, explicit data-deletion operation.

## SIGTERM and grace intervals

The example gives XCX 30 seconds after SIGTERM. XCX stops HTTP admission,
allows its default 20000 ms drain interval, then has 5000 ms for cancellation.
The init process forwards signals and reaps orphaned children; XCX owns its
bounded application shutdown behavior.

`XCX_SHUTDOWN_GRACE_MS` changes the runtime drain interval. Increase the
container stop interval explicitly when necessary so that it exceeds runtime
grace plus 5000 ms. The generator does not derive or inject this variable.
A further signal escalates immediately. Pure native loops and blocked calls
can require forced nonzero termination at the deadline.

Shutdown does not invent a language recovery arm for an OS signal or commit
database transactions automatically. See the shared
[process-shutdown contract](../../language/io_terminal.md#process-shutdown).

The default restart policy is `no`, making startup failures visible.
`on-failure` and `unless-stopped` are explicit choices. Restart policies,
HTTP errors, process exit and health/readiness checks have different meanings.
No health route or probe tool is installed implicitly.
