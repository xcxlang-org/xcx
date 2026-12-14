use serde_json::{Value, json};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::Read;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use xcx::deploy;

const SOURCE: &str = r#"include "helpers.xcx" as helper;
include "math.xcx" as math;
i: checksum = 0;
for call in 1 to 100 do
    checksum = checksum + helper.sum(1000);
end
if (checksum != 50050000 OR math.abs_i(-7) != 7) then
    halt.fatal >! "Workflow arithmetic failed";
end
s: setting = env.get("XCX_WORKFLOW_VALUE");
s: asset = store.read("assets $public/message.txt");
s: secret = store.read("secrets/token.txt");
database: app { engine = "sqlite", path = "src $api/data $state/app.db" }
yield app.exec("CREATE TABLE IF NOT EXISTS entries (value INTEGER NOT NULL)");
fiber health(json: req -> json) {
    json: response = <<< {"ok":true} >>>;
    response.set("setting", setting);
    response.set("asset", asset);
    response.set("secret", secret);
    response.set("checksum", checksum);
    yield net.respond(200, response);
    return <<< {} >>>;
}
fiber count_entries(json: req -> json) {
    json: row = yield app.queryRaw("SELECT COUNT(*) AS n FROM entries").first();
    yield net.respond(200, row);
    return <<< {} >>>;
}
fiber add_entry(json: req -> json) {
    yield app.exec("INSERT INTO entries VALUES (1)");
    yield net.respond(200, <<< {"inserted":true} >>>);
    return <<< {} >>>;
}
fiber admitted(json: req -> json) {
    store.write("src $api/data $state/admitted", "yes");
    while (store.exists("src $api/data $state/release") == false) do
        @wait 10;
    end
    yield app.exec("INSERT INTO entries VALUES (2)");
    yield net.respond(200, <<< {"drained":true} >>>);
    return <<< {} >>>;
}
fiber integrity(json: req -> json) {
    json: row = yield app.queryRaw("PRAGMA integrity_check").first();
    yield net.respond(200, row);
    return <<< {} >>>;
}
fiber backup(json: req -> json) {
    yield app.exec("VACUUM INTO 'src $api/data $state/backup.db'");
    yield net.respond(200, <<< {"saved":true} >>>);
    return <<< {} >>>;
}
fiber restore(json: req -> json) {
    yield app.exec("ATTACH DATABASE 'src $api/data $state/backup.db' AS saved");
    app.begin();
    yield app.exec("DELETE FROM entries");
    yield app.exec("INSERT INTO entries SELECT value FROM saved.entries");
    app.commit();
    yield app.exec("DETACH DATABASE saved");
    yield net.respond(200, <<< {"restored":true} >>>);
    return <<< {} >>>;
}
fiber force_rollback(json: req -> json) {
    app.begin();
    yield app.exec("INSERT INTO entries VALUES (99)");
    store.write("src $api/data $state/forced", "yes");
    @wait 60000;
    app.commit();
    yield net.respond(200, <<< {"unexpected":true} >>>);
    return <<< {} >>>;
}
serve: api {
    host = "0.0.0.0", port = 8080, workers = 2,
    routes = ["GET /health" :: health, "GET /count" :: count_entries,
              "POST /add" :: add_entry, "GET /drain" :: admitted,
              "GET /integrity" :: integrity, "POST /backup" :: backup,
              "POST /restore" :: restore, "GET /force" :: force_rollback]
}
"#;
const HELPER: &str = "func sum(i: count -> i) { i: total = 0; for n in 1 to count do total = total + n; end return total; }\n";
const REVIEW_IMAGE: &str = "xcx-runtime@sha256:a84ffe4c293d4dbe87b31f71473156c653665fb1515abbccac024a017618c9b0";

struct Workflow {
    root: PathBuf,
    project: String,
    docker: OsString,
    sequence: AtomicUsize,
    value: Option<String>,
    active: bool,
    evidence: Value,
}

impl Workflow {
    fn new() -> Self {
        let project = format!("xcx-workflow-{:032x}", rand::random::<u128>());
        let root = std::env::temp_dir().join(&project);
        fs::create_dir_all(root.join("src $api")).unwrap();
        fs::create_dir(root.join("assets $public")).unwrap();
        fs::create_dir(root.join("operator")).unwrap();
        fs::write(root.join("src $api/main żółć.xcx"), SOURCE).unwrap();
        fs::write(root.join("src $api/helpers.xcx"), HELPER).unwrap();
        fs::write(root.join("assets $public/message.txt"), "original asset żółć\n").unwrap();
        fs::write(root.join("operator/secret.txt"), "local-test-secret\n").unwrap();
        fs::write(root.join("empty.env"), "").unwrap();
        let override_file = json!({"services":{"app":{
            "environment":{"XCX_SHUTDOWN_GRACE_MS":"2000"},
            "command":["value=$$literal"],
            "volumes":[{"type":"bind","source":root.join("operator/secret.txt"),"target":"/app/secrets/token.txt","read_only":true}]
        }}});
        fs::write(root.join("operator/compose-check.json"), serde_json::to_vec_pretty(&override_file).unwrap()).unwrap();
        Self { root, project, docker: std::env::var_os("XCX_DEPLOY_TEST_DOCKER").unwrap_or_else(|| OsString::from("docker")),
            sequence: AtomicUsize::new(0), value: Some(String::new()), active: false,
            evidence: json!({"status":"started", "checks":[], "host":{"os":std::env::consts::OS,"architecture":std::env::consts::ARCH}}) }
    }

    fn arguments(&self, image: &str, platform: &str, port: u16, output: &str) -> Vec<OsString> {
        let mut args: Vec<_> = ["docker", "src $api/main żółć.xcx", "--root"].into_iter().map(OsString::from).collect();
        args.push(self.root.canonicalize().unwrap().into_os_string());
        args.extend(["--name", &self.project, "--platform", platform, "--runtime-image", image,
            "--output", output, "--asset", "assets $public", "--data-dir", "db=src $api/data $state", "--env", "XCX_WORKFLOW_VALUE", "--publish-port"]
            .into_iter().map(OsString::from));
        args.push(OsString::from(port.to_string()));
        args
    }

    fn docker<I, S>(&self, args: I, timeout: u64) -> Output
    where I: IntoIterator<Item = S>, S: AsRef<OsStr> {
        let sequence = self.sequence.fetch_add(1, Ordering::Relaxed);
        let stdout = self.root.join(format!("command-{sequence}.stdout"));
        let stderr = self.root.join(format!("command-{sequence}.stderr"));
        let mut command = Command::new(&self.docker);
        command.args(args).env_remove("XCX_WORKFLOW_VALUE").current_dir(&self.root)
            .stdin(Stdio::null()).stdout(File::create(&stdout).unwrap()).stderr(File::create(&stderr).unwrap());
        if let Some(value) = &self.value { command.env("XCX_WORKFLOW_VALUE", value); }
        let mut child = command.spawn().expect("Docker CLI is required for this explicitly selected workflow test");
        let deadline = Instant::now() + Duration::from_secs(timeout);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() { break status; }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("Docker command timed out; evidence: {}", self.root.display());
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        Output { status, stdout: fs::read(stdout).unwrap(), stderr: fs::read(stderr).unwrap() }
    }

    fn checked(&self, args: &[&str]) -> Output {
        let result = self.docker(args, 60);
        assert!(result.status.success(), "Docker command failed: {args:?}\n{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
        result
    }

    fn compose(&self, args: &[&str], timeout: u64) -> Output {
        let mut command: Vec<OsString> = ["compose", "--project-name", &self.project, "--env-file"].into_iter().map(OsString::from).collect();
        command.push(self.root.join("empty.env").into_os_string());
        command.push(OsString::from("--file"));
        command.push(self.root.join("bundle/compose.yaml").into_os_string());
        command.push(OsString::from("--file"));
        command.push(self.root.join("operator/compose-check.json").into_os_string());
        command.extend(args.iter().map(OsString::from));
        self.docker(command, timeout)
    }

    fn compose_checked(&self, args: &[&str], timeout: u64) -> Output {
        let result = self.compose(args, timeout);
        assert!(result.status.success(), "Compose failed: {args:?}\n{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
        result
    }

    fn inspect(&self, kind: &str, name: &str) -> Value {
        serde_json::from_slice::<Value>(&self.checked(&[kind, "inspect", name]).stdout).unwrap()[0].clone()
    }

    fn container(&self) -> String {
        String::from_utf8(self.compose_checked(&["ps", "--all", "--quiet", "app"], 30).stdout).unwrap().trim().to_string()
    }

    fn passed(&mut self, name: &str) {
        self.evidence["checks"].as_array_mut().unwrap().push(Value::from(name));
        self.save();
        println!("[PASS] {name}");
    }

    fn save(&self) {
        fs::write(self.root.join("report.json"), serde_json::to_vec_pretty(&self.evidence).unwrap()).unwrap();
    }

    fn ready(&self, port: u16, container: &str) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Ok(value) = http(port, "GET", "/health") {
                if value["ok"] == true { return; }
            }
            let info = self.inspect("container", container);
            assert_eq!(info["State"]["Running"], true, "Application exited: {}", String::from_utf8_lossy(&self.checked(&["logs", container]).stdout));
            assert!(Instant::now() < deadline, "HTTP application did not become ready");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn cleanup(&mut self) -> Result<(), String> {
        if !self.active { return Ok(()); }
        for kind in ["container", "network", "volume"] {
            let filter = format!("label=com.docker.compose.project={}", self.project);
            let mut args = vec![kind, "ls", "--quiet", "--filter", &filter];
            if kind == "container" { args.push("--all"); }
            let listed = self.docker(&args, 30);
            if !listed.status.success() { return Err(format!("Cannot inspect owned {kind} resources")); }
            for id in String::from_utf8_lossy(&listed.stdout).lines() {
                let info = self.inspect(kind, id);
                let labels = if kind == "container" { &info["Config"]["Labels"] } else { &info["Labels"] };
                if labels["com.docker.compose.project"] != self.project { return Err(format!("{kind} ownership mismatch")); }
            }
        }
        let result = self.compose(&["down", "--volumes", "--rmi", "local", "--timeout", "10"], 60);
        if !result.status.success() { return Err(String::from_utf8_lossy(&result.stderr).into_owned()); }
        self.active = false;
        Ok(())
    }
}

impl Drop for Workflow {
    fn drop(&mut self) {
        if self.active {
            let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.evidence["status"] = Value::from("failed");
                let logs = self.compose(&["logs", "--no-color", "--tail", "100"], 30);
                self.evidence["application_stdout"] = Value::from(String::from_utf8_lossy(&logs.stdout).into_owned());
                self.evidence["application_stderr"] = Value::from(String::from_utf8_lossy(&logs.stderr).into_owned());
                if let Err(error) = self.cleanup() {
                    self.evidence["cleanup_error"] = Value::from(error);
                    eprintln!("Owned Docker resource cleanup failed; inspect {}", self.root.display());
                }
                self.save();
            }));
            if cleanup.is_err() { eprintln!("Cleanup or evidence capture failed; inspect owned resources for {}", self.project); }
        }
    }
}

fn http(port: u16, method: &str, path: &str) -> Result<Value, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(12)).build();
    let response = agent.request(method, &format!("http://127.0.0.1:{port}{path}")).call().map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    response.into_reader().take(8193).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    if bytes.len() > 8192 { return Err("HTTP response exceeds test budget".to_string()); }
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}

#[test]
fn workflow_fixture_is_validated_and_exported_without_docker() {
    let workflow = Workflow::new();
    let result = deploy::run(&workflow.arguments(REVIEW_IMAGE, "linux/amd64", 8080, "bundle")).unwrap();
    assert!(result.starts_with("Deployment bundle created"));
    assert!(!workflow.root.join("bundle/build/app/operator").exists());
    assert!(!workflow.root.join("bundle/build/app/secrets").exists());
    assert!(!workflow.root.join("src $api/data $state").exists());
    fs::remove_dir_all(&workflow.root).unwrap();
}

#[test]
#[ignore = "Requires an explicit pinned native runtime image, a local Docker engine and Compose"]
fn generated_application_workflow() {
    let image = std::env::var("XCX_DEPLOY_TEST_RUNTIME").expect("Set XCX_DEPLOY_TEST_RUNTIME to an independently checked, locally available repository@sha256 reference");
    let platform = std::env::var("XCX_DEPLOY_TEST_PLATFORM").expect("Set XCX_DEPLOY_TEST_PLATFORM to linux/amd64 or linux/arm64");
    let expected_arch = match std::env::consts::ARCH { "x86_64" => "amd64", "aarch64" => "arm64", other => panic!("Unsupported native checking architecture: {other}") };
    assert_eq!(platform, format!("linux/{expected_arch}"), "Qualification must run natively");
    let mut workflow = Workflow::new();
    println!("Workflow evidence: {}", workflow.root.display());
    let context: Value = serde_json::from_slice(&workflow.checked(&["context", "inspect"]).stdout).unwrap();
    let endpoint = std::env::var("DOCKER_HOST").ok().filter(|_| std::env::var_os("DOCKER_CONTEXT").is_none())
        .unwrap_or_else(|| context[0]["Endpoints"]["docker"]["Host"].as_str().unwrap().to_string());
    assert!(endpoint.starts_with("npipe://") || endpoint.starts_with("unix://"), "A local Docker engine is required");
    let daemon: Value = serde_json::from_slice(&workflow.checked(&["info", "--format", "{{json .}}"]).stdout).unwrap();
    assert_eq!(daemon["OSType"], "linux");
    let daemon_arch = match daemon["Architecture"].as_str().unwrap() { "x86_64" | "amd64" => "amd64", "aarch64" | "arm64" => "arm64", other => panic!("Unexpected daemon architecture: {other}") };
    assert_eq!(daemon_arch, expected_arch);
    let runtime = workflow.inspect("image", &image);
    assert_eq!(runtime["Architecture"], expected_arch);
    assert_eq!(runtime["Os"], "linux");
    workflow.evidence["runtime"] = json!({"reference":image,"image_id":runtime["Id"],"platform":platform});
    workflow.evidence["engine"] = serde_json::from_slice(&workflow.checked(&["version", "--format", "{{json .}}"]).stdout).unwrap();
    workflow.evidence["compose"] = Value::from(String::from_utf8(workflow.checked(&["compose", "version", "--short"]).stdout).unwrap());
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    drop(socket);
    let args = workflow.arguments(&image, &platform, port, "bundle");
    deploy::run(&args).unwrap();
    let before = fs::read(workflow.root.join("bundle/deployment.json")).unwrap();
    let text = String::from_utf8(before.clone()).unwrap();
    assert!(!text.contains("local-test-secret"));
    assert!(!workflow.root.join("bundle/build/app/operator").exists());
    workflow.value = None;
    assert!(!workflow.compose(&["config", "--quiet"], 30).status.success());
    workflow.value = Some(String::new());
    workflow.compose_checked(&["config", "--quiet"], 30);
    workflow.passed("offline export, secret exclusion, unset rejection and explicit empty environment");
    let filter = format!("label=com.docker.compose.project={}", workflow.project);
    assert!(workflow.checked(&["container", "ls", "--all", "--quiet", "--filter", &filter]).stdout.is_empty());
    assert!(workflow.checked(&["volume", "ls", "--quiet", "--filter", &filter]).stdout.is_empty());
    assert!(workflow.checked(&["network", "ls", "--quiet", "--filter", &filter]).stdout.is_empty());
    workflow.active = true;
    workflow.compose_checked(&["--progress", "plain", "build"], 180);
    workflow.compose_checked(&["up", "--detach", "--no-build", "--pull", "never"], 60);
    let container = workflow.container();
    workflow.ready(port, &container);
    assert_eq!(http(port, "GET", "/health").unwrap(), json!({"ok":true,"setting":"","asset":"original asset żółć\n","secret":"local-test-secret\n","checksum":50050000}));
    let info = workflow.inspect("container", &container);
    assert_eq!(info["Config"]["User"], "10001:10001");
    assert_eq!(info["Config"]["Cmd"], json!(["value=$literal"]));
    assert_eq!(info["HostConfig"]["ReadonlyRootfs"], true);
    assert_eq!(info["HostConfig"]["Init"], true);
    assert_eq!(info["HostConfig"]["CapDrop"], json!(["ALL"]));
    assert_eq!(info["HostConfig"]["Privileged"], false);
    assert_eq!(info["HostConfig"]["Memory"], 536870912u64);
    assert_eq!(info["HostConfig"]["MemorySwap"], 536870912u64);
    assert_eq!(info["HostConfig"]["NanoCpus"], 1000000000u64);
    assert_eq!(info["HostConfig"]["PidsLimit"], 256);
    assert_eq!(info["NetworkSettings"]["Ports"]["8080/tcp"][0]["HostIp"], "127.0.0.1");
    let mounts = info["Mounts"].as_array().unwrap();
    let volume = mounts.iter().find(|mount| mount["Destination"] == "/app/src $api/data $state").expect("Literal-dollar data mount is missing");
    let volume_name = volume["Name"].as_str().unwrap().to_string();
    assert_eq!(volume["Type"], "volume");
    assert_eq!(volume["RW"], true);
    assert_eq!(mounts.iter().find(|mount| mount["Destination"] == "/app/secrets/token.txt").unwrap()["RW"], false);
    let metadata = workflow.checked(&["exec", &container, "stat", "-c", "%u:%g %a", "/app/src $api", "/app/src $api/main żółć.xcx", "/app/src $api/data $state"]);
    assert_eq!(String::from_utf8(metadata.stdout).unwrap(), "0:0 755\n0:0 755\n10001:10001 750\n");
    workflow.checked(&["exec", &container, "sh", "-ec", "test ! -w '/app/src $api/main żółć.xcx'; test ! -w /opt/xcx/bin/xcx; test -w '/app/src $api/data $state'; test -r /app/secrets/token.txt; test ! -w /app/secrets/token.txt"]);
    let maps = workflow.checked(&["exec", &container, "sh", "-ec", "for p in /proc/[0-9]*; do if [ \"$(readlink \"$p/exe\" 2>/dev/null)\" = /opt/xcx/bin/xcx ]; then cat \"$p/maps\"; exit 0; fi; done; exit 1"]);
    assert!(String::from_utf8_lossy(&maps.stdout).lines().any(|line| {
        let parts: Vec<_> = line.split_whitespace().collect();
        parts.len() >= 5 && parts[1].contains('x') && (parts.len() == 5 || parts[5].starts_with("[anon"))
    }), "Anonymous executable JIT memory is missing");
    workflow.evidence["application_image"] = info["Image"].clone();
    workflow.passed("generated image, HTTP/includes/assets, actual restrictions, literal dollars and empty-volume ownership");
    assert_eq!(http(port, "POST", "/add").unwrap(), json!({"inserted":true}));
    workflow.compose_checked(&["restart", "app"], 60);
    workflow.ready(port, &container);
    assert_eq!(http(port, "GET", "/count").unwrap(), json!({"n":1}));
    fs::write(workflow.root.join("assets $public/message.txt"), "modified original asset").unwrap();
    assert_eq!(http(port, "GET", "/health").unwrap()["asset"], "original asset żółć\n");
    workflow.value = Some("updated value $literal".to_string());
    workflow.compose_checked(&["up", "--detach", "--force-recreate", "--no-build", "--pull", "never"], 60);
    let container = workflow.container();
    workflow.ready(port, &container);
    assert_eq!(http(port, "GET", "/count").unwrap(), json!({"n":1}));
    assert_eq!(http(port, "GET", "/health").unwrap()["setting"], "updated value $literal");
    let info = workflow.inspect("container", &container);
    assert_eq!(info["Mounts"].as_array().unwrap().iter().find(|mount| mount["Destination"] == "/app/src $api/data $state").unwrap()["Name"], volume_name);
    assert_eq!(fs::read(workflow.root.join("bundle/deployment.json")).unwrap(), before);
    workflow.passed("restart/recreation persistence, stable volume identity, explicit environment update and frozen snapshot");
    assert_eq!(http(port, "POST", "/backup").unwrap(), json!({"saved":true}));
    assert_eq!(http(port, "POST", "/add").unwrap(), json!({"inserted":true}));
    assert_eq!(http(port, "GET", "/count").unwrap(), json!({"n":2}));
    assert_eq!(http(port, "POST", "/restore").unwrap(), json!({"restored":true}));
    assert_eq!(http(port, "GET", "/count").unwrap(), json!({"n":1}));
    workflow.passed("SQLite-consistent backup and explicit transactional restoration");
    let forced = std::thread::spawn(move || http(port, "GET", "/force"));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if workflow.docker(["exec", &container, "test", "-f", "/app/src $api/data $state/forced"], 10).status.success() { break; }
        assert!(Instant::now() < deadline, "Uncommitted transaction was not started");
        std::thread::sleep(Duration::from_millis(50));
    }
    let started = Instant::now();
    workflow.checked(&["kill", "--signal", "SIGTERM", &container]);
    let exited = workflow.checked(&["wait", &container]);
    let code = String::from_utf8_lossy(&exited.stdout).trim().parse::<i32>().unwrap();
    assert_ne!(code, 0);
    assert_ne!(code, 137);
    assert!(started.elapsed() < Duration::from_secs(10), "Runtime exceeded drain/cancellation allowance");
    assert!(forced.join().unwrap().is_err());
    workflow.compose_checked(&["start", "app"], 30);
    workflow.ready(port, &container);
    assert_eq!(http(port, "GET", "/count").unwrap(), json!({"n":1}));
    assert_eq!(http(port, "GET", "/integrity").unwrap(), json!({"integrity_check":"ok"}));
    workflow.passed("uncommitted transaction rollback after bounded nonzero shutdown");
    let pending = std::thread::spawn(move || http(port, "GET", "/drain"));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if workflow.docker(["exec", &container, "test", "-f", "/app/src $api/data $state/admitted"], 10).status.success() { break; }
        assert!(Instant::now() < deadline, "Request was not admitted");
        std::thread::sleep(Duration::from_millis(50));
    }
    workflow.checked(&["kill", "--signal", "SIGTERM", &container]);
    workflow.checked(&["exec", &container, "sh", "-ec", "printf release > '/app/src $api/data $state/release'"]);
    assert_eq!(pending.join().unwrap().unwrap(), json!({"drained":true}));
    let exited = workflow.checked(&["wait", &container]);
    assert_eq!(String::from_utf8_lossy(&exited.stdout).trim(), "0");
    workflow.compose_checked(&["start", "app"], 30);
    workflow.ready(port, &container);
    assert_eq!(http(port, "GET", "/count").unwrap(), json!({"n":2}));
    assert_eq!(http(port, "GET", "/integrity").unwrap(), json!({"integrity_check":"ok"}));
    workflow.compose_checked(&["stop", "app"], 40);
    let state = workflow.inspect("container", &container);
    assert_eq!(state["State"]["ExitCode"], 0);
    assert_eq!(state["State"]["OOMKilled"], false);
    workflow.passed("SIGTERM drains an admitted transaction; SQLite integrity and normal Compose stop");
    workflow.cleanup().expect("Owned resources must be cleaned after qualification");
    workflow.evidence["status"] = Value::from("passed");
    workflow.save();
}
