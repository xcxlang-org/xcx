#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

#[cfg(windows)]
pub(super) use platform::load;

#[cfg(unix)]
pub(super) fn load() -> Result<super::ResolverSettings, super::ResolutionError> {
    let config = super::settings::read_config(std::path::Path::new("/etc/resolv.conf"), false)?;
    let hosts = super::settings::read_config(std::path::Path::new("/etc/hosts"), true)?;
    super::ResolverSettings::parse_unix(&config, &hosts)
}
