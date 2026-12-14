//! Regression: `as`-results of database statements inside serve handlers.
//!
//! Contract under test (database.md): `yield db.insert(...) as saved` and
//! `yield db.remove(...).where(...) as res` bind a result object whose
//! fields carry the real outcome — `insertId`, `affected`. Inside HTTP
//! handlers these used to read `false` while the operation itself
//! executed (a destructive DELETE even answered 404-shaped falses while
//! deleting the row); the binding name was dropped during HIR lowering of
//! fiber bodies and every read fabricated global slot 0.
//!
//! The scenario runs on a fresh database file per mode (disjoint file and
//! port pools — tests run in parallel inside one binary), so the id
//! sequence is deterministic: insert → id 1, delete id 1 → affected 1,
//! count → 0.

use crate::common::{write_source, EXE};

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const JIT_PORTS: [u16; 4] = [48214, 48224, 48234, 48244];
const NOJIT_PORTS: [u16; 4] = [48314, 48324, 48334, 48344];

fn server_source(port: u16, db_file: &str) -> String {
    format!(
        r#"
database: d {{ engine = "sqlite", path = "{db_file}" }}
table: items {{
    columns = [ id :: i @auto @pk, title :: s ]
    rows = [EMPTY]
}}
yield d.sync(items);

fiber do_insert(json: req -> json) {{
    yield d.insert(items, "from-handler") as saved;
    json: out = <<< {{}} >>>;
    out.set("insertId", saved.insertId);
    out.set("affected", saved.affected);
    yield net.respond(200, out);
    return <<< {{}} >>>;
}}

fiber do_delete(json: req -> json) {{
    yield d.remove(items).where(id == 1) as res;
    json: out = <<< {{}} >>>;
    out.set("affected", res.affected);
    yield net.respond(200, out);
    return <<< {{}} >>>;
}}

fiber do_count(json: req -> json) {{
    table: all = yield d.fetch(items);
    json: out = <<< {{}} >>>;
    out.set("rows", all.count());
    yield net.respond(200, out);
    return <<< {{}} >>>;
}}

fiber handle_404(json: req -> json) {{
    yield net.respond(404, <<< {{}} >>>);
    return <<< {{}} >>>;
}}

serve: mini {{
    host = "127.0.0.1",
    port = {port},
    workers = 1,
    routes = [
        "POST   /ins"   :: do_insert,
        "DELETE /del"   :: do_delete,
        "GET    /count" :: do_count,
        "*"             :: handle_404
    ]
}}
"#
    )
}

/// Spawns the server (with optional CLI flags) on the first candidate port
/// it can actually bind and serve on, against a fresh database file. Kills
/// and retries the next port if the process exits early.
fn spawn_server(name: &str, db_file: &str, port: u16, extra: &[&str]) -> (PathBuf, Child, u16) {
    for port in port..port + 4 {
        let file = write_source(name, &server_source(port, db_file));
        let _ = std::fs::remove_file(file.parent().unwrap().join(db_file));
        let mut child = Command::new(EXE)
            .args(extra)
            .arg(&file)
            .current_dir(file.parent().unwrap())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn xcx binary");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut ready = false;
        while Instant::now() < deadline {
            if let Some(_status) = child.try_wait().expect("poll server") {
                break; // exited early — port was taken by something else
            }
            if TcpStream::connect_timeout(
                &format!("127.0.0.1:{port}").parse().unwrap(),
                Duration::from_millis(250),
            )
            .is_ok()
            {
                ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if ready {
            return (file, child, port);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    panic!("could not start the db as-results HTTP server on any candidate port");
}

fn request(port: u16, method: &str, path: &str) -> (u16, String) {
    let mut stream =
        TcpStream::connect(("127.0.0.1", port)).expect("connect to db as-results server");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let head =
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(head.as_bytes()).unwrap();

    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, response)
}

/// One server instance, full `as`-results matrix against a fresh database.
fn assert_as_results(name: &str, db_file: &str, port: u16, extra: &[&str]) {
    let (_file, mut child, port) = spawn_server(name, db_file, port, extra);

    let (status, body) = request(port, "POST", "/ins");
    assert_eq!(status, 200, "insert must answer 200: {body}");
    assert!(
        body.contains("\"affected\":1"),
        "insertId/affected must carry the real insert outcome, got: {body}"
    );
    assert!(
        body.contains("\"insertId\":1"),
        "a fresh database must report insertId 1, got: {body}"
    );

    let (status, body) = request(port, "DELETE", "/del");
    assert_eq!(status, 200, "delete must answer 200: {body}");
    assert!(
        body.contains("\"affected\":1"),
        "the delete result object must report the deleted row count, got: {body}"
    );

    let (status, body) = request(port, "GET", "/count");
    assert_eq!(status, 200, "count must answer 200: {body}");
    assert!(
        body.contains("\"rows\":0"),
        "the deleted row must be gone: {body}"
    );

    let (status, body) = request(port, "POST", "/ins");
    assert_eq!(status, 200, "second insert must answer 200: {body}");
    assert!(
        body.contains("\"insertId\":2"),
        "the id sequence must continue across inserts, got: {body}"
    );

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn db_as_results_in_handlers_jit() {
    assert_as_results("serve_db_as_jit", "serve_db_as_jit.db", JIT_PORTS[0], &[]);
}

#[test]
fn db_as_results_in_handlers_nojit() {
    assert_as_results("serve_db_as_nojit", "serve_db_as_nojit.db", NOJIT_PORTS[0], &["--no-jit"]);
}
