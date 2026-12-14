use super::inspect;
use super::options::Options;
use super::runtime::{self, RuntimeImage, TargetPlatform};
use super::snapshot::{self, ExportEntry, ExportKind, ExportPath, SnapshotPlan};
use super::{DeployError, DeployErrorKind};
use crate::frontend::source_loader::{ApprovedInput, SourceFile, SourceLimits, SourceLoader};
use std::net::IpAddr;
use std::path::{Path, PathBuf};

pub enum Preparation { Help(&'static str), Planned(DeploymentPlan) }

pub struct DeploymentPlan {
    root: PathBuf,
    library: Option<PathBuf>,
    library_version: Option<SourceFile>,
    output: ExportPath,
    entry: ExportPath,
    name: String,
    runtime: RuntimeImage,
    container_port: u16,
    publish_port: u16,
    publish_host: IpAddr,
    listener_host: Option<String>,
    dynamic_port: bool,
    verify_host: bool,
    data_dirs: Vec<(String, ExportPath)>,
    environment: Vec<String>,
    restart: String,
    memory_bytes: u64,
    cpu_millis: u32,
    pids_limit: u32,
    dry_run: bool,
    snapshot: SnapshotPlan,
}

impl DeploymentPlan {
    pub fn root(&self) -> &Path { &self.root }
    pub fn output(&self) -> &ExportPath { &self.output }
    pub fn entry(&self) -> &ExportPath { &self.entry }
    pub fn name(&self) -> &str { &self.name }
    pub fn runtime(&self) -> &RuntimeImage { &self.runtime }
    pub fn container_port(&self) -> u16 { self.container_port }
    pub fn publish_port(&self) -> u16 { self.publish_port }
    pub fn publish_host(&self) -> IpAddr { self.publish_host }
    pub fn listener_host(&self) -> Option<&str> { self.listener_host.as_deref() }
    pub fn requires_port_verification(&self) -> bool { self.dynamic_port }
    pub fn requires_host_verification(&self) -> bool { self.verify_host }
    pub fn data_directories(&self) -> &[(String, ExportPath)] { &self.data_dirs }
    pub fn environment_names(&self) -> &[String] { &self.environment }
    pub fn restart_policy(&self) -> &str { &self.restart }
    pub fn memory_bytes(&self) -> u64 { self.memory_bytes }
    pub fn cpu_millis(&self) -> u32 { self.cpu_millis }
    pub fn pids_limit(&self) -> u32 { self.pids_limit }
    pub fn dry_run(&self) -> bool { self.dry_run }
    pub fn entries(&self) -> &[ExportEntry] { &self.snapshot.entries }

    pub fn verify_inputs(&self) -> Result<(), DeployError> {
        let loader = self.loader()?;
        if let Some(version) = &self.library_version { loader.verify_source(version)?; }
        self.snapshot.verify(&loader)
    }

    pub(crate) fn loader(&self) -> Result<SourceLoader, DeployError> {
        Ok(SourceLoader::scoped(&self.root, self.library.as_deref(), &self.exclusions(), SourceLimits::default())?)
    }

    fn exclusions(&self) -> Vec<PathBuf> {
        std::iter::once(self.output.host_path(&self.root))
            .chain(self.data_dirs.iter().map(|(_, path)| path.host_path(&self.root))).collect()
    }
}

fn invalid(message: &'static str) -> DeployError { DeployError::new(DeployErrorKind::Arguments, message) }

fn relative(path: &Path, root: &Path) -> Result<ExportPath, DeployError> {
    let relative = if path.is_absolute() {
        path.strip_prefix(root).map_err(|_| invalid("Deployment path is outside the application root"))?
    } else { path };
    ExportPath::from_path(relative)
}

fn check_directory(loader: &SourceLoader, path: &Path) -> Result<(), DeployError> {
    match loader.probe_input(path, true)? {
        Some(ApprovedInput::File(_)) => Err(DeployError::new(DeployErrorKind::Conflict, "A deployment directory path is occupied by a file")),
        Some(ApprovedInput::Directory { .. }) | None => Ok(()),
    }
}

pub(crate) fn build(options: Options, invocation_dir: &Path, library_root: Option<&Path>) -> Result<DeploymentPlan, DeployError> {
    if !invocation_dir.is_absolute() { return Err(invalid("Invocation directory must be absolute")); }
    let platform = match options.platform { Some(platform) => platform, None => TargetPlatform::host_default()? };
    let runtime = runtime::select(platform, options.runtime_image.as_deref())?;
    let requested_root = match &options.root {
        Some(root) if root.is_absolute() => root.clone(),
        Some(root) => invocation_dir.join(root),
        None => invocation_dir.to_path_buf(),
    };
    let mut preflight = SourceLoader::scoped(&requested_root, library_root, &[], SourceLimits::default())?;
    let root = preflight.project_root().ok_or_else(|| invalid("Application root is unavailable"))?.to_path_buf();
    let library = preflight.library_root().map(Path::to_path_buf);
    let library_version = if let Some(library) = &library {
        let approved = preflight.probe(&library.join("VERSION"))?
            .ok_or_else(|| DeployError::new(DeployErrorKind::Missing, "Bundled library version metadata is missing"))?;
        let version = preflight.read_source(approved)?;
        if version.text.trim() != runtime::RELEASE.trim() {
            return Err(DeployError::new(DeployErrorKind::Source, "Bundled libraries do not match this XCX release"));
        }
        Some(version)
    } else { None };
    let output = relative(&options.output, &root)?;
    check_directory(&preflight, &output.host_path(&root))?;
    let mut data_dirs: Vec<(String, ExportPath)> = Vec::new();
    for (name, path) in &options.data_dirs {
        let path = ExportPath::from_path(path)?;
        if path.overlaps(&output) || data_dirs.iter().any(|(_, existing)| path.overlaps(existing)) {
            return Err(invalid("Data directories overlap each other or the deployment output"));
        }
        check_directory(&preflight, &path.host_path(&root))?;
        data_dirs.push((name.clone(), path));
    }
    let mut assets: Vec<ExportPath> = Vec::new();
    for path in &options.assets {
        let path = ExportPath::from_path(path)?;
        if path.overlaps(&output) || data_dirs.iter().any(|(_, data)| path.overlaps(data))
            || assets.iter().any(|existing| path.overlaps(existing))
        { return Err(invalid("Asset declarations overlap each other, writable data or deployment output")); }
        assets.push(path);
    }
    assets.sort();
    let exclusions: Vec<_> = std::iter::once(output.host_path(&root))
        .chain(data_dirs.iter().map(|(_, path)| path.host_path(&root))).collect();
    let loader = SourceLoader::scoped(&root, library.as_deref(), &exclusions, SourceLimits::default())?;
    let inspection = inspect::inspect(&options.entry, loader, options.container_port)?;
    let loader = SourceLoader::scoped(&root, library.as_deref(), &exclusions, SourceLimits::default())?;
    let entry_path = inspection.project.file_paths.first().ok_or_else(|| invalid("Application entry is unavailable"))?;
    let entry = relative(entry_path, &root)?;
    let snapshot = snapshot::build(&inspection.project, &assets, &loader)?;
    if let Some(version) = &library_version { loader.verify_source(version)?; }
    for input in &snapshot.entries {
        if input.kind() == ExportKind::File && (input.path().overlaps(&output)
            || data_dirs.iter().any(|(_, path)| input.path().overlaps(path)))
        { return Err(invalid("Exported sources overlap writable data or deployment output")); }
    }
    Ok(DeploymentPlan {
        root, library, library_version, output, entry, name: options.name, runtime,
        container_port: inspection.port, publish_port: options.publish_port.unwrap_or(inspection.port),
        publish_host: options.publish_host, listener_host: inspection.host,
        dynamic_port: inspection.dynamic_port, verify_host: inspection.verify_host,
        data_dirs, environment: options.environment, restart: options.restart,
        memory_bytes: options.memory_bytes, cpu_millis: options.cpu_millis,
        pids_limit: options.pids_limit, dry_run: options.dry_run, snapshot,
    })
}
