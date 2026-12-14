use std::path::Path;

use super::artifacts::ArtifactDirectory;
use super::fixture_process::{FixtureProcess, xcx};
use super::http_server_fixture;

pub(super) fn exercise(directory: &Path) {
    let artifacts = ArtifactDirectory::new("http_server_suite");
    let (mut server, base) = http_server_fixture::start(xcx(&directory.join("http_server_suite.xcx")), &artifacts);

    let mut client = xcx(&directory.join("http_server_suite_client.xcx"));
    client.env("XCX_HTTP_SERVER_BASE", base);
    let result = FixtureProcess::spawn(client, &artifacts, "client").wait();
    assert!(result.status.success(), "HTTP client failed: {result:?}; server: {:?}", server.streams());
    assert!(result.stderr.is_empty(), "HTTP client diagnostics: {result:?}");
    assert_eq!(result.stdout.trim(), "Server Suite Success", "{result:?}");
    assert!(server.try_wait().is_none(), "HTTP server exited before the suite completed: {:?}", server.streams());
    drop(server);
    artifacts.complete();
}
