use anyhow::{Context, Result, bail};
use plist::Value;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Deserialize)]
pub struct ProfileOverlay {
    pub name: String,
    #[allow(dead_code)]
    pub description: Option<String>,
    pub smbios_model: String,
    pub boot_args: String,
    pub csr_active_config: String,
    #[serde(default = "default_pat_mode")]
    pub pat_mode: String,
    #[serde(default)]
    pub acpi_enable: BTreeMap<String, bool>,
    #[serde(default)]
    pub kext_enable: BTreeMap<String, bool>,
    #[serde(default)]
    pub kernel_quirks: BTreeMap<String, plist::Value>,
    #[serde(default)]
    pub booter_quirks: BTreeMap<String, plist::Value>,
}

fn default_pat_mode() -> String {
    "algrey".to_string()
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct LocalSmbios {
    #[serde(default)]
    pub system_product_name: String,
    #[serde(default)]
    pub system_serial_number: String,
    #[serde(default)]
    pub mlb: String,
    #[serde(default)]
    pub system_uuid: String,
    #[serde(default)]
    pub rom: String,
}

pub fn load_profile(path: &Path) -> Result<ProfileOverlay> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read profile {}", path.display()))?;
    let prof: ProfileOverlay =
        toml::from_str(&raw).with_context(|| format!("failed to parse {}", path.display()))?;
    Ok(prof)
}

pub fn load_local_smbios(path: &Path) -> Result<Option<LocalSmbios>> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path)?;
    let s: LocalSmbios =
        toml::from_str(&raw).with_context(|| format!("failed to parse {}", path.display()))?;
    Ok(Some(s))
}

pub fn build_config(
    base_plist_path: &Path,
    profile: &ProfileOverlay,
    local_smbios: Option<&LocalSmbios>,
    disable_nvme_gpp1: bool,
    out_plist_path: &Path,
) -> Result<()> {
    let mut doc = Value::from_file(base_plist_path)
        .with_context(|| format!("failed to read {}", base_plist_path.display()))?;
    apply_profile(&mut doc, profile, local_smbios, disable_nvme_gpp1)?;
    if let Some(parent) = out_plist_path.parent() {
        fs::create_dir_all(parent)?;
    }
    doc.to_file_xml(out_plist_path)
        .with_context(|| format!("failed to write {}", out_plist_path.display()))?;
    Ok(())
}

pub fn apply_profile(
    doc: &mut Value,
    profile: &ProfileOverlay,
    local_smbios: Option<&LocalSmbios>,
    disable_nvme_gpp1: bool,
) -> Result<()> {
    let root = doc
        .as_dictionary_mut()
        .context("config root is not a dictionary")?;

    // 1. ACPI -> Add toggles
    let mut acpi_toggles = profile.acpi_enable.clone();
    if disable_nvme_gpp1 {
        acpi_toggles.insert("SSDT-Disable_NVMe_GPP1.aml".to_string(), true);
    }
    if let Some(acpi_arr) = root
        .get_mut("ACPI")
        .and_then(Value::as_dictionary_mut)
        .and_then(|d| d.get_mut("Add"))
        .and_then(Value::as_array_mut)
    {
        for item in acpi_arr {
            if let Some(dict) = item.as_dictionary_mut()
                && let Some(path) = dict.get("Path").and_then(Value::as_string)
                && let Some(en) = acpi_toggles.get(path)
            {
                dict.insert("Enabled".into(), Value::Boolean(*en));
            }
        }
    }

    // 2. Kernel -> Add toggles & load order validation
    if let Some(kernel_dict) = root.get_mut("Kernel").and_then(Value::as_dictionary_mut) {
        if let Some(kext_arr) = kernel_dict.get_mut("Add").and_then(Value::as_array_mut) {
            for item in kext_arr.iter_mut() {
                if let Some(dict) = item.as_dictionary_mut()
                    && let Some(bundle) = dict.get("BundlePath").and_then(Value::as_string)
                    && let Some(en) = profile.kext_enable.get(bundle)
                {
                    dict.insert("Enabled".into(), Value::Boolean(*en));
                }
            }
            validate_kext_order(kext_arr)?;
        }

        // PAT mode (Shaneee vs Algrey)
        if let Some(patch_arr) = kernel_dict.get_mut("Patch").and_then(Value::as_array_mut) {
            let use_shaneee = profile.pat_mode.eq_ignore_ascii_case("shaneee");
            for item in patch_arr.iter_mut() {
                if let Some(dict) = item.as_dictionary_mut() {
                    let comment = dict
                        .get("Comment")
                        .and_then(Value::as_string)
                        .unwrap_or_default()
                        .to_string();
                    if comment.contains("_mtrr_update_action") {
                        if comment.contains("Shaneee") {
                            dict.insert("Enabled".into(), Value::Boolean(use_shaneee));
                        } else if comment.contains("algrey") || comment.contains("Algrey") {
                            dict.insert("Enabled".into(), Value::Boolean(!use_shaneee));
                        }
                    }
                }
            }
        }

        // Kernel quirks overrides
        if let Some(quirks) = kernel_dict.get_mut("Quirks").and_then(Value::as_dictionary_mut) {
            for (k, v) in &profile.kernel_quirks {
                quirks.insert(k.clone(), v.clone());
            }
        }
    }

    // 3. Booter -> Quirks overrides
    if let Some(quirks) = root
        .get_mut("Booter")
        .and_then(Value::as_dictionary_mut)
        .and_then(|d| d.get_mut("Quirks"))
        .and_then(Value::as_dictionary_mut)
    {
        for (k, v) in &profile.booter_quirks {
            quirks.insert(k.clone(), v.clone());
        }
    }

    // 4. NVRAM -> Add -> 7C436110-AB2A-4BBB-A880-FE41995C9F82
    let csr_bytes = hex::decode(profile.csr_active_config.trim())
        .with_context(|| format!("invalid hex csr_active_config '{}'", profile.csr_active_config))?;
    if csr_bytes.len() != 4 {
        bail!("csr_active_config must be 4 bytes (8 hex chars)");
    }

    let nvram_guid = root
        .get_mut("NVRAM")
        .and_then(Value::as_dictionary_mut)
        .and_then(|d| d.get_mut("Add"))
        .and_then(Value::as_dictionary_mut)
        .and_then(|d| d.get_mut("7C436110-AB2A-4BBB-A880-FE41995C9F82"))
        .and_then(Value::as_dictionary_mut)
        .context("config missing NVRAM Apple GUID 7C436110-AB2A-4BBB-A880-FE41995C9F82")?;
    nvram_guid.insert("boot-args".into(), Value::String(profile.boot_args.clone()));
    nvram_guid.insert("csr-active-config".into(), Value::Data(csr_bytes));

    // 5. PlatformInfo -> Generic
    let generic = root
        .get_mut("PlatformInfo")
        .and_then(Value::as_dictionary_mut)
        .and_then(|d| d.get_mut("Generic"))
        .and_then(Value::as_dictionary_mut)
        .context("config missing PlatformInfo.Generic")?;

    let model = local_smbios
        .map(|s| s.system_product_name.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&profile.smbios_model);
    generic.insert("SystemProductName".into(), Value::String(model.to_string()));

    if let Some(s) = local_smbios {
        if !s.system_serial_number.trim().is_empty() {
            generic.insert(
                "SystemSerialNumber".into(),
                Value::String(s.system_serial_number.trim().to_string()),
            );
        }
        if !s.mlb.trim().is_empty() {
            generic.insert("MLB".into(), Value::String(s.mlb.trim().to_string()));
        }
        if !s.system_uuid.trim().is_empty() {
            generic.insert(
                "SystemUUID".into(),
                Value::String(s.system_uuid.trim().to_string()),
            );
        }
        if !s.rom.trim().is_empty() {
            let clean_hex = s.rom.trim().replace(':', "").replace('-', "");
            let rom_bytes = hex::decode(&clean_hex).context("invalid ROM hex in smbios.local.toml")?;
            if rom_bytes.len() != 6 {
                bail!("ROM must be exactly 6 bytes (12 hex chars)");
            }
            generic.insert("ROM".into(), Value::Data(rom_bytes));
        }
    }

    Ok(())
}

pub fn validate_kext_order(kexts: &[Value]) -> Result<()> {
    let mut positions: BTreeMap<&str, usize> = BTreeMap::new();
    for (idx, item) in kexts.iter().enumerate() {
        if let Some(dict) = item.as_dictionary()
            && dict.get("Enabled").and_then(Value::as_boolean) == Some(true)
            && let Some(bp) = dict.get("BundlePath").and_then(Value::as_string)
        {
            positions.insert(bp, idx);
        }
    }

    if let Some(&lilu_idx) = positions.get("Lilu.kext") {
        if lilu_idx != 0 {
            bail!("Lilu.kext must be at index 0 in Kernel.Add (found {lilu_idx})");
        }
    } else {
        bail!("Lilu.kext must be enabled");
    }

    let order_rules = [
        ("VirtualSMC.kext", "SMCBatteryManager.kext"),
        ("VirtualSMC.kext", "SMCLightSensor.kext"),
        ("VirtualSMC.kext", "SMCProcessorAMD.kext"),
        (
            "VoodooI2C.kext/Contents/PlugIns/VoodooI2CServices.kext",
            "VoodooI2C.kext",
        ),
        (
            "VoodooI2C.kext/Contents/PlugIns/VoodooGPIO.kext",
            "VoodooI2C.kext",
        ),
        (
            "VoodooI2C.kext/Contents/PlugIns/VoodooInput.kext",
            "VoodooI2C.kext",
        ),
        ("VoodooI2C.kext", "VoodooI2CHID.kext"),
        (
            "VoodooPS2Controller.kext",
            "VoodooPS2Controller.kext/Contents/PlugIns/VoodooPS2Keyboard.kext",
        ),
    ];
    for (before, after) in order_rules {
        if let (Some(&a), Some(&b)) = (positions.get(before), positions.get(after))
            && a > b
        {
            bail!("invalid kext load order: {before} ({a}) must precede {after} ({b})");
        }
    }
    Ok(())
}

#[cfg(test)]
fn make_empty_dict_value() -> Value {
    Value::Dictionary(plist::Dictionary::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use plist::Dictionary;

    fn minimal_base_doc() -> Value {
        let mut root = Dictionary::new();

        // ACPI
        let mut acpi_add = Vec::new();
        for name in ["SSDT-Disable_GPU_GPP0.aml", "SSDT-PNLF.aml", "SSDT-Disable_NVMe_GPP1.aml"] {
            let mut d = Dictionary::new();
            d.insert("Path".into(), Value::String(name.into()));
            d.insert("Enabled".into(), Value::Boolean(false));
            acpi_add.push(Value::Dictionary(d));
        }
        let mut acpi = Dictionary::new();
        acpi.insert("Add".into(), Value::Array(acpi_add));
        root.insert("ACPI".into(), Value::Dictionary(acpi));

        // Booter
        let mut booter = Dictionary::new();
        booter.insert("Quirks".into(), make_empty_dict_value());
        root.insert("Booter".into(), Value::Dictionary(booter));

        // Kernel
        let mut kexts = Vec::new();
        for bp in ["Lilu.kext", "VirtualSMC.kext", "AMFIPass.kext", "NootedRed.kext"] {
            let mut d = Dictionary::new();
            d.insert("BundlePath".into(), Value::String(bp.into()));
            d.insert("Enabled".into(), Value::Boolean(true));
            kexts.push(Value::Dictionary(d));
        }
        let mut kernel = Dictionary::new();
        kernel.insert("Add".into(), Value::Array(kexts));
        kernel.insert("Patch".into(), Value::Array(vec![]));
        kernel.insert("Quirks".into(), make_empty_dict_value());
        root.insert("Kernel".into(), Value::Dictionary(kernel));

        // NVRAM
        let mut nv_guid = Dictionary::new();
        nv_guid.insert("boot-args".into(), Value::String(String::new()));
        nv_guid.insert("csr-active-config".into(), Value::Data(vec![0, 0, 0, 0]));
        let mut nv_add = Dictionary::new();
        nv_add.insert(
            "7C436110-AB2A-4BBB-A880-FE41995C9F82".into(),
            Value::Dictionary(nv_guid),
        );
        let mut nvram = Dictionary::new();
        nvram.insert("Add".into(), Value::Dictionary(nv_add));
        root.insert("NVRAM".into(), Value::Dictionary(nvram));

        // PlatformInfo
        let mut generic = Dictionary::new();
        generic.insert("SystemProductName".into(), Value::String(String::new()));
        generic.insert("SystemSerialNumber".into(), Value::String(String::new()));
        generic.insert("MLB".into(), Value::String(String::new()));
        generic.insert("SystemUUID".into(), Value::String(String::new()));
        generic.insert("ROM".into(), Value::Data(vec![]));
        let mut pi = Dictionary::new();
        pi.insert("Generic".into(), Value::Dictionary(generic));
        root.insert("PlatformInfo".into(), Value::Dictionary(pi));

        Value::Dictionary(root)
    }

    #[test]
    fn nvidia_profile_applies_correctly() {
        let mut doc = minimal_base_doc();
        let mut acpi_enable = BTreeMap::new();
        acpi_enable.insert("SSDT-Disable_GPU_GPP0.aml".into(), false);
        acpi_enable.insert("SSDT-PNLF.aml".into(), false);
        let mut kext_enable = BTreeMap::new();
        kext_enable.insert("NootedRed.kext".into(), false);

        let prof = ProfileOverlay {
            name: "nvidia".into(),
            description: None,
            smbios_model: "MacBookPro16,1".into(),
            boot_args: "nvfb=1 nvaccel=1".into(),
            csr_active_config: "430A0000".into(),
            pat_mode: "algrey".into(),
            acpi_enable,
            kext_enable,
            kernel_quirks: BTreeMap::new(),
            booter_quirks: BTreeMap::new(),
        };

        apply_profile(&mut doc, &prof, None, true).unwrap();
        let root = doc.as_dictionary().unwrap();
        let acpi_add = root["ACPI"].as_dictionary().unwrap()["Add"]
            .as_array()
            .unwrap();
        let pm981a = acpi_add
            .iter()
            .find(|v| v.as_dictionary().unwrap()["Path"].as_string() == Some("SSDT-Disable_NVMe_GPP1.aml"))
            .unwrap();
        assert_eq!(
            pm981a.as_dictionary().unwrap()["Enabled"].as_boolean(),
            Some(true)
        );
    }
}
