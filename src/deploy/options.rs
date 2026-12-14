use super::runtime::{self, TargetPlatform};
use super::{DeployError, DeployErrorKind};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::net::IpAddr;
use std::path::PathBuf;

pub(crate) const HELP: &str = "Docker deployment planning\n\nArguments: docker ENTRY --name NAME [OPTIONS]\n\n--root DIR                 Application root (default: invocation directory)\n--output DIR               Bundle destination within root (default: deploy/docker)\n--platform PLATFORM        linux/amd64 or linux/arm64 (default: native host mapping)\n--runtime-image REF        Explicit SHA-256-pinned operator-supplied runtime\n--container-port N         Expected listening port for a dynamic port expression\n--publish-port N           Host port (default: container port)\n--publish-host IP          Host publishing address (default: 127.0.0.1)\n--asset PATH               Read-only input file or directory; repeatable\n--data-dir NAME=PATH       Stable named writable directory; repeatable\n--env NAME                 Required runtime variable name; repeatable\n--restart POLICY           no, on-failure, unless-stopped (default: no)\n--memory SIZE              Positive integer with optional b/k/m/g suffix (default: 512m)\n--cpus N                   Positive decimal, up to three fractional digits (default: 1.0)\n--pids-limit N             Positive process/thread budget (default: 256)\n--dry-run                  Plan without creating output\n--help                     Show this text without inspecting an application\n\nPlanning is offline. Building and running containers are separate operator actions.\n";

pub(crate) enum ParsedOptions { Help, Generate(Options) }

pub(crate) struct Options {
    pub entry: PathBuf,
    pub name: String,
    pub root: Option<PathBuf>,
    pub output: PathBuf,
    pub platform: Option<TargetPlatform>,
    pub runtime_image: Option<String>,
    pub container_port: Option<u16>,
    pub publish_port: Option<u16>,
    pub publish_host: IpAddr,
    pub assets: Vec<PathBuf>,
    pub data_dirs: Vec<(String, PathBuf)>,
    pub environment: Vec<String>,
    pub restart: String,
    pub memory_bytes: u64,
    pub cpu_millis: u32,
    pub pids_limit: u32,
    pub dry_run: bool,
}

fn invalid(message: &'static str) -> DeployError { DeployError::new(DeployErrorKind::Arguments, message) }

pub(crate) fn valid_name(value: &str) -> bool {
    !value.is_empty() && value.len() <= 63
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-')
}

fn text(value: &std::ffi::OsStr) -> Result<&str, DeployError> {
    value.to_str().ok_or_else(|| invalid("This option requires valid UTF-8 text"))
}

fn positive<T: std::str::FromStr + PartialEq + Default>(value: &str) -> Result<T, DeployError> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) { return Err(invalid("Expected a positive integer")); }
    let number: T = value.parse().map_err(|_| invalid("Integer option is out of range"))?;
    if number == T::default() { return Err(invalid("Expected a positive integer")); }
    Ok(number)
}

fn memory(value: &str) -> Result<u64, DeployError> {
    let (digits, multiplier) = match value.as_bytes().last().copied() {
        Some(b'b') => (&value[..value.len() - 1], 1),
        Some(b'k') => (&value[..value.len() - 1], 1024),
        Some(b'm') => (&value[..value.len() - 1], 1024 * 1024),
        Some(b'g') => (&value[..value.len() - 1], 1024 * 1024 * 1024),
        _ => (value, 1),
    };
    positive::<u64>(digits)?.checked_mul(multiplier).ok_or_else(|| invalid("Memory budget is out of range"))
}

fn cpus(value: &str) -> Result<u32, DeployError> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 3 || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || (value.contains('.') && fraction.is_empty())
    { return Err(invalid("CPU quota must be a positive decimal with at most three fractional digits")); }
    let whole: u32 = whole.parse().map_err(|_| invalid("CPU quota is out of range"))?;
    let fractional: u32 = if fraction.is_empty() { 0 } else {
        fraction.parse::<u32>().map_err(|_| invalid("Invalid CPU quota"))? * 10u32.pow(3 - fraction.len() as u32)
    };
    let millis = whole.checked_mul(1000).and_then(|number| number.checked_add(fractional))
        .ok_or_else(|| invalid("CPU quota is out of range"))?;
    if millis == 0 { return Err(invalid("CPU quota must be positive")); }
    Ok(millis)
}

impl Options {
    pub fn parse(args: &[OsString]) -> Result<ParsedOptions, DeployError> {
        if args.len() > 1024 || args.iter().any(|arg| arg.len() > 16384)
            || args.iter().map(|arg| arg.len()).sum::<usize>() > 1024 * 1024
        { return Err(invalid("Deployment argument limit exceeded")); }
        if args.first().and_then(|arg| arg.to_str()) == Some("--help") && args.len() == 1 {
            return Ok(ParsedOptions::Help);
        }
        if args.first().and_then(|arg| arg.to_str()) != Some("docker") { return Err(invalid("Expected the docker deployment target")); }
        let mut result = Self {
            entry: PathBuf::new(), name: String::new(), root: None,
            output: PathBuf::from("deploy/docker"), platform: None, runtime_image: None,
            container_port: None, publish_port: None, publish_host: IpAddr::from([127, 0, 0, 1]),
            assets: Vec::new(), data_dirs: Vec::new(), environment: Vec::new(), restart: "no".to_string(),
            memory_bytes: 512 * 1024 * 1024, cpu_millis: 1000, pids_limit: 256, dry_run: false,
        };
        let mut seen = BTreeSet::new();
        let mut entry = false;
        let mut help = false;
        let mut positional = false;
        let mut index = 1;
        while index < args.len() {
            let arg = &args[index];
            index += 1;
            let spelling = arg.to_str();
            if !positional && spelling == Some("--") { positional = true; continue; }
            if !positional && spelling.is_some_and(|arg| arg.starts_with("--")) {
                let flag = spelling.ok_or_else(|| invalid("Invalid deployment option"))?;
                if flag == "--help" || flag == "--dry-run" {
                    if !seen.insert(flag.to_string()) { return Err(invalid("Duplicate deployment option")); }
                    if flag == "--help" { help = true; } else { result.dry_run = true; }
                    continue;
                }
                if !matches!(flag, "--name" | "--root" | "--output" | "--platform" | "--runtime-image"
                    | "--container-port" | "--publish-port" | "--publish-host" | "--asset" | "--data-dir"
                    | "--env" | "--restart" | "--memory" | "--cpus" | "--pids-limit")
                { return Err(invalid("Unknown deployment option")); }
                if !matches!(flag, "--asset" | "--data-dir" | "--env") && !seen.insert(flag.to_string()) {
                    return Err(invalid("Duplicate deployment option"));
                }
                let value = args.get(index).ok_or_else(|| invalid("Missing deployment option value"))?;
                if value.is_empty() || value.to_str().is_some_and(|value| value.starts_with("--")) {
                    return Err(invalid("Missing deployment option value"));
                }
                index += 1;
                match flag {
                    "--name" => result.name = text(value)?.to_string(),
                    "--root" => result.root = Some(PathBuf::from(value)),
                    "--output" => result.output = PathBuf::from(value),
                    "--platform" => result.platform = Some(TargetPlatform::parse(text(value)?)?),
                    "--runtime-image" => result.runtime_image = Some(runtime::image_reference(text(value)?)?),
                    "--container-port" => result.container_port = Some(positive(text(value)?)?),
                    "--publish-port" => result.publish_port = Some(positive(text(value)?)?),
                    "--publish-host" => result.publish_host = text(value)?.parse().map_err(|_| invalid("Publishing address must be an IP literal"))?,
                    "--asset" => result.assets.push(PathBuf::from(value)),
                    "--data-dir" => {
                        let value = text(value)?;
                        let (name, path) = value.split_once('=').ok_or_else(|| invalid("Data directory must be NAME=PATH"))?;
                        if !valid_name(name) || path.is_empty() { return Err(invalid("Invalid data directory declaration")); }
                        result.data_dirs.push((name.to_string(), PathBuf::from(path)));
                    }
                    "--env" => {
                        let name = text(value)?;
                        if name.is_empty() || name.len() > 255
                            || !(name.as_bytes()[0].is_ascii_alphabetic() || name.starts_with('_'))
                            || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                            || result.environment.iter().any(|existing| existing == name)
                        { return Err(invalid("Invalid or duplicate runtime variable name")); }
                        result.environment.push(name.to_string());
                    }
                    "--restart" => {
                        let policy = text(value)?;
                        if !matches!(policy, "no" | "on-failure" | "unless-stopped") { return Err(invalid("Unsupported restart policy")); }
                        result.restart = policy.to_string();
                    }
                    "--memory" => result.memory_bytes = memory(text(value)?)?,
                    "--cpus" => result.cpu_millis = cpus(text(value)?)?,
                    "--pids-limit" => result.pids_limit = positive(text(value)?)?,
                    _ => return Err(invalid("Unknown deployment option")),
                }
            } else {
                if !positional && spelling.is_some_and(|arg| arg.starts_with('-')) { return Err(invalid("Unknown deployment option")); }
                if entry || arg.is_empty() { return Err(invalid("Expected one application entry")); }
                result.entry = PathBuf::from(arg);
                entry = true;
            }
        }
        if help { return Ok(ParsedOptions::Help); }
        if !entry || !valid_name(&result.name) { return Err(invalid("An application entry and valid --name are required")); }
        result.environment.sort();
        result.data_dirs.sort_by(|left, right| left.0.cmp(&right.0));
        if result.data_dirs.windows(2).any(|pair| pair[0].0 == pair[1].0) { return Err(invalid("Duplicate data volume name")); }
        Ok(ParsedOptions::Generate(result))
    }
}
