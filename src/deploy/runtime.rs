use super::{DeployError, DeployErrorKind};
use oci_spec::distribution::Reference;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::fmt;

pub(crate) const RELEASE: &str = include_str!("../../lib/VERSION");

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TargetPlatform { LinuxAmd64, LinuxArm64 }

impl TargetPlatform {
    pub(crate) fn parse(value: &str) -> Result<Self, DeployError> {
        match value {
            "linux/amd64" => Ok(Self::LinuxAmd64),
            "linux/arm64" => Ok(Self::LinuxArm64),
            _ => Err(DeployError::new(DeployErrorKind::Unsupported, "Unsupported deployment platform")),
        }
    }

    pub(crate) fn host_default() -> Result<Self, DeployError> {
        Self::default_for_host(std::env::consts::OS, std::env::consts::ARCH)
    }

    fn default_for_host(os: &str, architecture: &str) -> Result<Self, DeployError> {
        match (os, architecture) {
            ("windows" | "linux", "x86_64") => Ok(Self::LinuxAmd64),
            ("linux" | "macos", "aarch64") => Ok(Self::LinuxArm64),
            _ => Err(DeployError::new(DeployErrorKind::Unsupported, "This host requires an explicit deployment platform")),
        }
    }
}

impl fmt::Display for TargetPlatform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self { Self::LinuxAmd64 => "linux/amd64", Self::LinuxArm64 => "linux/arm64" })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeTrust { QualifiedCatalog, OperatorSupplied }

#[derive(Clone, Debug)]
pub struct RuntimeImage {
    reference: String,
    platform: TargetPlatform,
    trust: RuntimeTrust,
    release: String,
}

impl RuntimeImage {
    pub fn reference(&self) -> &str { &self.reference }
    pub fn platform(&self) -> TargetPlatform { self.platform }
    pub fn trust(&self) -> RuntimeTrust { self.trust }
    pub fn release(&self) -> &str { &self.release }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    schema: u32,
    release: String,
    images: Vec<CatalogImage>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogImage { platform: String, reference: String }

pub(crate) fn image_reference(value: &str) -> Result<String, DeployError> {
    let invalid = || DeployError::new(DeployErrorKind::Arguments, "Runtime image requires a valid repository reference pinned by SHA-256 digest");
    if value.len() > 1024 || !value.is_ascii() || value.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return Err(invalid());
    }
    let reference: Reference = value.parse().map_err(|_| invalid())?;
    let digest = reference.digest().and_then(|digest| digest.strip_prefix("sha256:")).ok_or_else(invalid)?;
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) {
        return Err(invalid());
    }
    Ok(reference.whole())
}

pub(crate) fn select(platform: TargetPlatform, custom: Option<&str>) -> Result<RuntimeImage, DeployError> {
    select_from_catalog(platform, custom, include_str!("runtime_catalog.json"))
}

fn select_from_catalog(platform: TargetPlatform, custom: Option<&str>, text: &str) -> Result<RuntimeImage, DeployError> {
    let catalog: Catalog = serde_json::from_str(text)
        .map_err(|_| DeployError::new(DeployErrorKind::Catalog, "Invalid embedded runtime catalog"))?;
    if catalog.schema != 1 || catalog.release != RELEASE.trim() {
        return Err(DeployError::new(DeployErrorKind::Catalog, "Incompatible embedded runtime catalog"));
    }
    let mut platforms = BTreeSet::new();
    let mut selected = None;
    for image in catalog.images {
        let target = TargetPlatform::parse(&image.platform)
            .map_err(|_| DeployError::new(DeployErrorKind::Catalog, "Invalid catalog platform"))?;
        if !platforms.insert(target) {
            return Err(DeployError::new(DeployErrorKind::Catalog, "Duplicate catalog platform"));
        }
        let reference = image_reference(&image.reference)
            .map_err(|_| DeployError::new(DeployErrorKind::Catalog, "Invalid catalog image reference"))?;
        if target == platform { selected = Some(reference); }
    }
    if custom.is_none() && platforms.len() != 2 {
        return Err(DeployError::new(DeployErrorKind::Missing, "Qualified runtime catalog must cover both required Linux platforms; supply an explicitly reviewed digest-pinned runtime image"));
    }
    let (reference, trust) = match custom {
        Some(value) => (image_reference(value)?, RuntimeTrust::OperatorSupplied),
        None => (selected.ok_or_else(|| DeployError::new(DeployErrorKind::Missing, "No qualified runtime image exists for this release and platform; supply an explicitly reviewed digest-pinned runtime image"))?, RuntimeTrust::QualifiedCatalog),
    };
    Ok(RuntimeImage { reference, platform, trust, release: catalog.release })
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: &str = "xcx-runtime@sha256:a84ffe4c293d4dbe87b31f71473156c653665fb1515abbccac024a017618c9b0";

    #[test]
    fn linux_arm64_uses_the_native_container_target() {
        assert_eq!(TargetPlatform::default_for_host("linux", "aarch64").unwrap(), TargetPlatform::LinuxArm64);
    }

    #[test]
    fn catalog_selection_preserves_platform_and_trust() {
        let catalog = serde_json::json!({ "schema": 1, "release": RELEASE.trim(), "images": [
            { "platform": "linux/arm64", "reference": IMAGE },
            { "platform": "linux/amd64", "reference": IMAGE }] }).to_string();
        let official = select_from_catalog(TargetPlatform::LinuxArm64, None, &catalog).unwrap();
        assert_eq!(official.platform(), TargetPlatform::LinuxArm64);
        assert_eq!(official.trust(), RuntimeTrust::QualifiedCatalog);
        let custom = select_from_catalog(TargetPlatform::LinuxArm64, Some(IMAGE), &catalog).unwrap();
        assert_eq!(custom.trust(), RuntimeTrust::OperatorSupplied);
        let incomplete = serde_json::json!({ "schema": 1, "release": RELEASE.trim(),
            "images": [{ "platform": "linux/arm64", "reference": IMAGE }] }).to_string();
        assert_eq!(select_from_catalog(TargetPlatform::LinuxArm64, None, &incomplete).unwrap_err().kind(), DeployErrorKind::Missing);
    }

    #[test]
    fn malformed_catalogs_fail_even_with_a_custom_image() {
        for catalog in [
            serde_json::json!({ "schema": 2, "release": RELEASE.trim(), "images": [] }),
            serde_json::json!({ "schema": 1, "release": "4.4.1", "images": [] }),
            serde_json::json!({ "schema": 1, "release": RELEASE.trim(), "images": [], "unknown": true }),
            serde_json::json!({ "schema": 1, "release": RELEASE.trim(), "images": [{ "platform": "linux/amd64", "reference": "runtime:latest" }] }),
            serde_json::json!({ "schema": 1, "release": RELEASE.trim(), "images": [
                { "platform": "linux/amd64", "reference": IMAGE }, { "platform": "linux/amd64", "reference": IMAGE }] }),
        ] {
            assert_eq!(select_from_catalog(TargetPlatform::LinuxAmd64, Some(IMAGE), &catalog.to_string()).unwrap_err().kind(), DeployErrorKind::Catalog);
        }
    }
}
