use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub settings: ManifestSettings,
    #[serde(rename = "component")]
    pub components: Vec<Component>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ManifestSettings {
    #[allow(dead_code)]
    pub efi_dir: String,
    #[allow(dead_code)]
    pub vendor_dir: String,
    pub cache_dir: String,
    pub lock_file: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ComponentKind {
    Opencore,
    Kext,
    Driver,
    Tracker,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SourceType {
    GithubRelease,
    ForgejoRelease,
    GithubRaw,
    PinnedLocal,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExtractMapping {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub executable: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Component {
    pub name: String,
    pub kind: ComponentKind,
    pub source_type: SourceType,
    pub repo: Option<String>,
    pub url: Option<String>,
    #[serde(default)]
    pub include_prerelease: bool,
    pub asset_pattern: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub extract: Vec<ExtractMapping>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LockFile {
    pub components: BTreeMap<String, LockedComponent>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockedComponent {
    pub tag: String,
    pub asset_name: String,
    pub url: String,
    pub sha256: String,
    pub updated_at: String,
    pub pinned: bool,
}

pub fn load_manifest(path: &Path) -> Result<Manifest> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read manifest {}", path.display()))?;
    let manifest: Manifest =
        toml::from_str(&raw).with_context(|| format!("failed to parse {}", path.display()))?;
    Ok(manifest)
}

pub fn load_lockfile(path: &Path) -> Result<LockFile> {
    if !path.exists() {
        return Ok(LockFile::default());
    }
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read lockfile {}", path.display()))?;
    let lock: LockFile =
        serde_json::from_str(&raw).with_context(|| format!("failed to parse {}", path.display()))?;
    Ok(lock)
}

pub fn save_lockfile(path: &Path, lock: &LockFile) -> Result<()> {
    let json = serde_json::to_string_pretty(lock)?;
    fs::write(path, format!("{json}\n"))
        .with_context(|| format!("failed to write lockfile {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_project_manifest() {
        let m = load_manifest(Path::new("../../manifest.toml")).expect("manifest should parse");
        assert!(m.components.iter().any(|c| c.name == "OpenCorePkg"));
        let generic_usb = m
            .components
            .iter()
            .find(|c| c.name == "GenericUSBXHCI")
            .expect("GenericUSBXHCI present");
        assert_eq!(generic_usb.source_type, SourceType::PinnedLocal);
        assert!(generic_usb.pinned);
    }

    #[test]
    fn lockfile_roundtrip() {
        let mut lock = LockFile::default();
        lock.components.insert(
            "Lilu".to_string(),
            LockedComponent {
                tag: "1.7.2".to_string(),
                asset_name: "Lilu-1.7.2-RELEASE.zip".to_string(),
                url: "https://example.com/Lilu.zip".to_string(),
                sha256: "abc123".to_string(),
                updated_at: "2026-12-18T00:00:00Z".to_string(),
                pinned: false,
            },
        );
        let serialized = serde_json::to_string_pretty(&lock).unwrap();
        let decoded: LockFile = serde_json::from_str(&serialized).unwrap();
        assert_eq!(decoded.components.get("Lilu"), lock.components.get("Lilu"));
    }
}
