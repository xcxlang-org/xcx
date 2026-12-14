use super::runtime::RuntimeTrust;
use super::{DeployError, DeployErrorKind, DeploymentPlan, ExportKind};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{self, Write};

const MAX_OUTPUT_ENTRIES: usize = 20000;
const MAX_GENERATED_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Serialize)]
pub(crate) struct FileRecord {
    pub kind: ExportKind,
    role: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

pub(crate) struct RenderedFiles {
    pub files: BTreeMap<String, Vec<u8>>,
    pub entries: BTreeMap<String, FileRecord>,
    generated_bytes: usize,
}

impl RenderedFiles {
    fn directory(&mut self, path: &str, role: &'static str) -> Result<(), DeployError> {
        let mut prefix = String::new();
        for component in path.split('/') {
            if !prefix.is_empty() { prefix.push('/'); }
            prefix.push_str(component);
            if let Some(existing) = self.entries.get(&prefix) {
                if existing.kind != ExportKind::Directory { return Err(conflict()); }
            } else {
                if self.entries.len() >= MAX_OUTPUT_ENTRIES { return Err(limit()); }
                let role = if prefix == path { role } else { "layout" };
                self.entries.insert(prefix.clone(), FileRecord { kind: ExportKind::Directory, role, bytes: None, sha256: None });
            }
        }
        Ok(())
    }

    fn record(&mut self, path: String, record: FileRecord) -> Result<(), DeployError> {
        if let Some((parent, _)) = path.rsplit_once('/') { self.directory(parent, "layout")?; }
        if self.entries.len() >= MAX_OUTPUT_ENTRIES { return Err(limit()); }
        if self.entries.contains_key(&path) { return Err(conflict()); }
        self.entries.insert(path, record);
        Ok(())
    }

    fn generated(&mut self, path: &str, bytes: Vec<u8>) -> Result<(), DeployError> {
        if bytes.len() > MAX_GENERATED_BYTES.saturating_sub(self.generated_bytes) { return Err(limit()); }
        let record = FileRecord { kind: ExportKind::File, role: "generated", bytes: Some(bytes.len() as u64),
            sha256: Some(format!("{:x}", Sha256::digest(&bytes))) };
        self.record(path.to_string(), record)?;
        self.generated_bytes += bytes.len();
        self.files.insert(path.to_string(), bytes);
        Ok(())
    }
}

fn limit() -> DeployError { DeployError::new(DeployErrorKind::Limit, "Generated deployment exceeds its entry or text budget") }
fn conflict() -> DeployError { DeployError::new(DeployErrorKind::Conflict, "Generated deployment paths collide") }

fn json<T: Serialize + ?Sized>(value: &T) -> Result<String, DeployError> {
    serde_json::to_string(value).map_err(|cause| DeployError::caused(DeployErrorKind::Io, "Deployment JSON serialization failed", cause))
}

struct TextBuffer { bytes: Vec<u8>, exceeded: bool }

impl Write for TextBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_GENERATED_BYTES.saturating_sub(self.bytes.len()) {
            self.exceeded = true;
            return Err(io::Error::other("Generated deployment text budget exceeded"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

fn json_document<T: Serialize>(value: &T) -> Result<Vec<u8>, DeployError> {
    let mut buffer = TextBuffer { bytes: Vec::new(), exceeded: false };
    serde_json::to_writer_pretty(&mut buffer, value).map_err(|cause| {
        if buffer.exceeded { limit() }
        else { DeployError::caused(DeployErrorKind::Io, "Deployment manifest serialization failed", cause) }
    })?;
    buffer.write_all(b"\n").map_err(|_| limit())?;
    Ok(buffer.bytes)
}

fn literal(value: &str) -> String { value.replace('$', "$$") }

#[derive(Serialize)]
struct Compose {
    name: String,
    services: BTreeMap<&'static str, Service>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    volumes: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Serialize)]
struct Build { context: &'static str, dockerfile: &'static str }

#[derive(Serialize)]
struct Service {
    build: Build,
    platform: String,
    user: &'static str,
    working_dir: &'static str,
    init: bool,
    read_only: bool,
    cap_drop: [&'static str; 1],
    security_opt: [&'static str; 1],
    tmpfs: [&'static str; 1],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    volumes: Vec<Volume>,
    ports: [Port; 1],
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    environment: BTreeMap<String, String>,
    restart: String,
    stop_signal: &'static str,
    stop_grace_period: &'static str,
    mem_limit: u64,
    memswap_limit: u64,
    cpus: String,
    pids_limit: u32,
    logging: Logging,
}

#[derive(Serialize)]
struct Volume {
    #[serde(rename = "type")]
    kind: &'static str,
    source: String,
    target: String,
}

#[derive(Serialize)]
struct Port { target: u16, published: String, host_ip: String, protocol: &'static str }

#[derive(Serialize)]
struct Logging { driver: &'static str, options: BTreeMap<&'static str, &'static str> }

fn compose(plan: &DeploymentPlan) -> Result<Vec<u8>, DeployError> {
    let volumes = plan.data_directories().iter().map(|(name, path)| Volume {
        kind: "volume", source: name.clone(), target: literal(&format!("/app/{}", path.as_str())),
    }).collect();
    let environment = plan.environment_names().iter().map(|name| {
        (name.clone(), format!("${{{name}?{name} must be supplied}}"))
    }).collect();
    let millis = plan.cpu_millis();
    let service = Service {
        build: Build { context: "./build", dockerfile: "Dockerfile" },
        platform: plan.runtime().platform().to_string(), user: "10001:10001", working_dir: "/app",
        init: true, read_only: true, cap_drop: ["ALL"], security_opt: ["no-new-privileges:true"],
        tmpfs: ["/tmp:rw,noexec,nosuid,nodev,size=64m,mode=1777"], volumes,
        ports: [Port { target: plan.container_port(), published: plan.publish_port().to_string(),
            host_ip: plan.publish_host().to_string(), protocol: "tcp" }], environment,
        restart: plan.restart_policy().to_string(), stop_signal: "SIGTERM", stop_grace_period: "30s",
        mem_limit: plan.memory_bytes(), memswap_limit: plan.memory_bytes(),
        cpus: format!("{}.{:03}", millis / 1000, millis % 1000), pids_limit: plan.pids_limit(),
        logging: Logging { driver: "local", options: BTreeMap::from([("max-file", "3"), ("max-size", "10m")]) },
    };
    let compose = Compose { name: plan.name().to_string(), services: BTreeMap::from([("app", service)]),
        volumes: plan.data_directories().iter().map(|(name, _)| (name.clone(), BTreeMap::new())).collect() };
    let mut buffer = TextBuffer { bytes: Vec::new(), exceeded: false };
    yaml_serde::to_writer(&mut buffer, &compose).map_err(|cause| {
        if buffer.exceeded { limit() }
        else { DeployError::caused(DeployErrorKind::Io, "Deployment Compose serialization failed", cause) }
    })?;
    while buffer.bytes.last() == Some(&b'\n') { buffer.bytes.pop(); }
    buffer.write_all(b"\n").map_err(|_| limit())?;
    Ok(buffer.bytes)
}

#[derive(Serialize)]
struct Runtime<'a> { release: &'a str, platform: String, image: &'a str, trust: &'static str }

#[derive(Serialize)]
struct Listener<'a> {
    host: Option<&'a str>, container_port: u16, publish_host: String, publish_port: u16,
    verify_runtime_host: bool, verify_runtime_port: bool,
}

#[derive(Serialize)]
struct Budgets { memory_bytes: u64, cpu_millicpus: u32, pids_limit: u32 }

#[derive(Serialize)]
struct Manifest<'a> {
    schema: u32,
    generator_release: &'a str,
    name: &'a str,
    entry: &'a str,
    runtime: Runtime<'a>,
    listener: Listener<'a>,
    budgets: Budgets,
    restart: &'a str,
    data_directories: BTreeMap<&'a str, &'a str>,
    environment_names: &'a [String],
    inventory: &'a BTreeMap<String, FileRecord>,
}

fn manifest<'a>(plan: &'a DeploymentPlan, entries: &'a BTreeMap<String, FileRecord>) -> Manifest<'a> {
    Manifest {
        schema: 1, generator_release: super::runtime::RELEASE.trim(), name: plan.name(), entry: plan.entry().as_str(),
        runtime: Runtime { release: plan.runtime().release(), platform: plan.runtime().platform().to_string(),
            image: plan.runtime().reference(), trust: match plan.runtime().trust() {
                RuntimeTrust::QualifiedCatalog => "qualified_catalog", RuntimeTrust::OperatorSupplied => "operator_supplied",
            } },
        listener: Listener { host: plan.listener_host(), container_port: plan.container_port(),
            publish_host: plan.publish_host().to_string(), publish_port: plan.publish_port(),
            verify_runtime_host: plan.requires_host_verification(), verify_runtime_port: plan.requires_port_verification() },
        budgets: Budgets { memory_bytes: plan.memory_bytes(), cpu_millicpus: plan.cpu_millis(), pids_limit: plan.pids_limit() },
        restart: plan.restart_policy(), data_directories: plan.data_directories().iter()
            .map(|(name, path)| (name.as_str(), path.as_str())).collect(),
        environment_names: plan.environment_names(), inventory: entries,
    }
}

pub(crate) fn render(plan: &DeploymentPlan) -> Result<RenderedFiles, DeployError> {
    let mut rendered = RenderedFiles { files: BTreeMap::new(), entries: BTreeMap::new(), generated_bytes: 0 };
    rendered.directory("build/app", "application")?;
    for entry in plan.entries() {
        let path = format!("build/app/{}", entry.path().as_str());
        match entry.kind() {
            ExportKind::Directory => rendered.directory(&path, "application")?,
            ExportKind::File => rendered.record(path, FileRecord { kind: ExportKind::File, role: "application",
                bytes: Some(entry.bytes()), sha256: entry.sha256().map(str::to_string) })?,
        }
    }
    let mut dockerfile = format!("FROM {}\nWORKDIR /app\n", plan.runtime().reference());
    let mut ignore = "**\n!Dockerfile\n!.dockerignore\n!app/\n!app/**\n".to_string();
    if !plan.data_directories().is_empty() {
        rendered.directory("build/writable", "writable")?;
        for (_, path) in plan.data_directories() {
            rendered.directory(&format!("build/writable/{}", path.as_str()), "writable")?;
        }
        dockerfile.push_str("COPY --chown=10001:10001 --chmod=0750 [\"writable/\",\"/app/\"]\n");
        ignore.push_str("!writable/\n!writable/**\n");
    }
    dockerfile.push_str("COPY --chown=0:0 --chmod=0755 [\"app/\",\"/app/\"]\nUSER 10001:10001\nSTOPSIGNAL SIGTERM\n");
    let entry = format!("./{}", plan.entry().as_str());
    dockerfile.push_str(&format!("ENTRYPOINT {}\nCMD []\n", json(&["/opt/xcx/bin/xcx", entry.as_str()])?));
    rendered.generated("build/Dockerfile", dockerfile.into_bytes())?;
    rendered.generated("build/.dockerignore", ignore.into_bytes())?;
    rendered.generated("compose.yaml", compose(plan)?)?;
    let settings = json_document(&manifest(plan, &BTreeMap::new()))?;
    let settings = std::str::from_utf8(&settings)
        .map_err(|cause| DeployError::caused(DeployErrorKind::Io, "Deployment report encoding failed", cause))?;
    let readme = format!("# XCX Docker application bundle\n\nThis directory contains a frozen source snapshot. Review deployment.json and\nthe generated files before building. Generation has not built an image or\nstarted an application. Original project edits do not update this bundle.\n\n## Build and run\n\nRun these commands from this bundle directory after checking Docker's selected\ncontext and supplying every declared runtime environment variable:\n\n```sh\ndocker compose config --quiet\ndocker compose up -d --build\ndocker compose logs -f app\n```\n\nStop the application with `docker compose stop`. Named volumes retain data.\nAn image or source update does not migrate or roll back a database. Export\nupdates into a new directory with the deliberate project and volume names.\n\n## Runtime contract\n\nThe process runs as UID/GID 10001 with a read-only root filesystem. Only\ndeclared data mounts and bounded /tmp storage are writable. The runtime's JIT\nremains enabled. Source and data paths are relative to /app.\n\nRequired environment mappings distinguish an unset variable from an explicitly\nempty value. No environment values or secret files were copied by generation.\nReview application inputs for credentials embedded in their contents.\n\nA digest pins image contents; it does not authenticate a publisher. An\noperator-supplied image requires independent layout, release and native\narchitecture verification. Dynamic listener settings also need runtime checks.\n\nThe SIGTERM stop interval is 30 seconds. The runtime normally allows 20 seconds\nfor draining and 5 seconds for cancellation. If the operator changes runtime\nshutdown settings, the outer container deadline must be adjusted explicitly.\nNo health route, proxy, TLS, dependency installation or data migration is\ncreated by generation. Application and host security remain operator duties.\n\n## Declared settings\n\n```json\n{settings}```\n");
    rendered.generated("README.md", readme.into_bytes())?;
    let manifest = json_document(&manifest(plan, &rendered.entries))?;
    rendered.generated("deployment.json", manifest)?;
    Ok(rendered)
}
