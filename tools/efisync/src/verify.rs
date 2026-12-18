use anyhow::{Context, Result, bail};
use plist::Value;
use std::path::Path;
use std::process::Command;

pub fn verify_efi(
    efi_dir: &Path,
    config_path: &Path,
    expected_profile: Option<&str>,
    expected_cores: u8,
    ocvalidate_bin: Option<&Path>,
) -> Result<Vec<String>> {
    let mut checks = Vec::new();
    let doc = Value::from_file(config_path)
        .with_context(|| format!("failed to parse {}", config_path.display()))?;
    let root = doc
        .as_dictionary()
        .context("config.plist root must be dictionary")?;

    let oc_dir = efi_dir.join("OC");

    // 1. Check ACPI files on disk
    let acpi_add = root
        .get("ACPI")
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get("Add"))
        .and_then(Value::as_array)
        .context("missing ACPI.Add")?;
    let mut acpi_count = 0usize;
    for item in acpi_add {
        let d = item.as_dictionary().context("ACPI.Add item not dict")?;
        if d.get("Enabled").and_then(Value::as_boolean) == Some(true) {
            let p = d
                .get("Path")
                .and_then(Value::as_string)
                .context("ACPI.Add missing Path")?;
            let full = oc_dir.join("ACPI").join(p);
            if !full.is_file() {
                bail!("enabled ACPI table missing on disk: {}", full.display());
            }
            acpi_count += 1;
        }
    }
    checks.push(format!("ACPI: {acpi_count} enabled tables verified on disk"));

    // 2. Check Kexts on disk
    let kext_add = root
        .get("Kernel")
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get("Add"))
        .and_then(Value::as_array)
        .context("missing Kernel.Add")?;
    let mut kext_count = 0usize;
    for item in kext_add {
        let d = item.as_dictionary().context("Kernel.Add item not dict")?;
        if d.get("Enabled").and_then(Value::as_boolean) == Some(true) {
            let bp = d
                .get("BundlePath")
                .and_then(Value::as_string)
                .context("Kernel.Add missing BundlePath")?;
            let bundle = oc_dir.join("Kexts").join(bp);
            if !bundle.is_dir() {
                bail!("enabled kext bundle missing: {}", bundle.display());
            }
            let plist_rel = d.get("PlistPath").and_then(Value::as_string).unwrap_or("");
            if !plist_rel.is_empty() && !bundle.join(plist_rel).is_file() {
                bail!(
                    "enabled kext Info.plist missing: {}",
                    bundle.join(plist_rel).display()
                );
            }
            let exec_rel = d
                .get("ExecutablePath")
                .and_then(Value::as_string)
                .unwrap_or("");
            if !exec_rel.is_empty() && !bundle.join(exec_rel).is_file() {
                bail!(
                    "enabled kext binary missing: {}",
                    bundle.join(exec_rel).display()
                );
            }
            kext_count += 1;
        }
    }
    checks.push(format!("Kexts: {kext_count} enabled bundles verified on disk"));

    // 3. Check UEFI Drivers on disk
    let drivers = root
        .get("UEFI")
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get("Drivers"))
        .and_then(Value::as_array)
        .context("missing UEFI.Drivers")?;
    let mut drv_count = 0usize;
    for item in drivers {
        let d = item.as_dictionary().context("UEFI.Drivers item not dict")?;
        if d.get("Enabled").and_then(Value::as_boolean) == Some(true) {
            let p = d
                .get("Path")
                .and_then(Value::as_string)
                .context("UEFI.Drivers missing Path")?;
            let full = oc_dir.join("Drivers").join(p);
            if !full.is_file() {
                bail!("enabled UEFI driver missing: {}", full.display());
            }
            drv_count += 1;
        }
    }
    checks.push(format!("UEFI Drivers: {drv_count} enabled drivers verified on disk"));

    // 4. Verify AMD 6-core patch and Darwin 25.4.0+ Tahoe patch
    let patches = root
        .get("Kernel")
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get("Patch"))
        .and_then(Value::as_array)
        .context("missing Kernel.Patch")?;
    let mut core_checked = 0usize;
    let mut has_25_4 = false;
    for item in patches {
        if let Some(d) = item.as_dictionary() {
            let comment = d.get("Comment").and_then(Value::as_string).unwrap_or("");
            if comment.contains("Force cpuid_cores_per_package") {
                let rep = d
                    .get("Replace")
                    .and_then(Value::as_data)
                    .context("cpuid_cores_per_package missing Replace")?;
                if rep.get(1).copied() != Some(expected_cores) {
                    bail!(
                        "cpuid_cores_per_package core byte is {:?}, expected {expected_cores:#04x} ({comment})",
                        rep.get(1)
                    );
                }
                core_checked += 1;
            }
            if d.get("MinKernel").and_then(Value::as_string) == Some("25.4.0")
                && d.get("Enabled").and_then(Value::as_boolean) == Some(true)
            {
                has_25_4 = true;
            }
        }
    }
    if core_checked != 4 {
        bail!("expected 4 cpuid_cores_per_package patches, verified {core_checked}");
    }
    if !has_25_4 {
        bail!("missing enabled Darwin 25.4.0+ (Tahoe 26.4+) kernel patch");
    }
    checks.push(format!(
        "AMD Patches: {core_checked}/4 core-count patches = {expected_cores} cores, Darwin 25.4.0+ Tahoe patch present"
    ));

    // 4b. Verify AMD Ryzen Booter/Kernel quirks (prevents silent stall on AMD UEFI)
    let booter_quirks = root
        .get("Booter")
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get("Quirks"))
        .and_then(Value::as_dictionary)
        .context("missing Booter.Quirks")?;
    if booter_quirks.get("EnableWriteUnprotector").and_then(Value::as_boolean) != Some(false) {
        bail!("Booter.Quirks.EnableWriteUnprotector must be false on AMD Ryzen");
    }
    if booter_quirks.get("FixupAppleEfiImages").and_then(Value::as_boolean) != Some(false) {
        bail!("Booter.Quirks.FixupAppleEfiImages must be false on AMD Ryzen");
    }
    if booter_quirks.get("RebuildAppleMemoryMap").and_then(Value::as_boolean) != Some(true)
        || booter_quirks.get("SyncRuntimePermissions").and_then(Value::as_boolean) != Some(true)
    {
        bail!("Booter.Quirks RebuildAppleMemoryMap & SyncRuntimePermissions must be true");
    }
    let dummy_pm = root
        .get("Kernel")
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get("Emulate"))
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get("DummyPowerManagement"))
        .and_then(Value::as_boolean);
    if dummy_pm != Some(true) {
        bail!("Kernel.Emulate.DummyPowerManagement must be true on AMD Ryzen");
    }
    checks.push("AMD Ryzen Quirks: EnableWriteUnprotector=false, FixupAppleEfiImages=false, DummyPowerManagement=true".to_string());

    // 5. Profile-specific invariants
    if let Some(prof) = expected_profile {
        verify_profile_invariants(root, acpi_add, kext_add, prof)?;
        checks.push(format!("Profile '{prof}': invariants passed"));
    }

    // 6. Optional ocvalidate check
    if let Some(bin) = ocvalidate_bin
        && bin.is_file()
    {
        let out = Command::new(bin)
            .arg(config_path)
            .output()
            .with_context(|| format!("failed running {}", bin.display()))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if !out.status.success() {
            bail!(
                "ocvalidate failed (exit {}):\n{}\n{}",
                out.status,
                stdout.trim(),
                stderr.trim()
            );
        }
        checks.push(format!("ocvalidate: PASSED ({})", stdout.lines().last().unwrap_or("ok").trim()));
    }

    Ok(checks)
}

fn verify_profile_invariants(
    root: &plist::Dictionary,
    acpi_add: &[Value],
    kext_add: &[Value],
    profile: &str,
) -> Result<()> {
    let nv = root
        .get("NVRAM")
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get("Add"))
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get("7C436110-AB2A-4BBB-A880-FE41995C9F82"))
        .and_then(Value::as_dictionary)
        .context("missing Apple NVRAM GUID")?;
    let boot_args = nv
        .get("boot-args")
        .and_then(Value::as_string)
        .unwrap_or_default();
    let csr_bytes = nv
        .get("csr-active-config")
        .and_then(Value::as_data)
        .unwrap_or_default();
    let secure_boot = root
        .get("Misc")
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get("Security"))
        .and_then(Value::as_dictionary)
        .and_then(|d| d.get("SecureBootModel"))
        .and_then(Value::as_string)
        .unwrap_or_default();

    let is_acpi_enabled = |name: &str| -> bool {
        acpi_add.iter().any(|v| {
            v.as_dictionary().is_some_and(|d| {
                d.get("Path").and_then(Value::as_string) == Some(name)
                    && d.get("Enabled").and_then(Value::as_boolean) == Some(true)
            })
        })
    };
    let is_kext_enabled = |name: &str| -> bool {
        kext_add.iter().any(|v| {
            v.as_dictionary().is_some_and(|d| {
                d.get("BundlePath").and_then(Value::as_string) == Some(name)
                    && d.get("Enabled").and_then(Value::as_boolean) == Some(true)
            })
        })
    };

    match profile {
        "nvidia" => {
            for req in [
                "nvfb=1",
                "nvaccel=1",
                "nvfbheads=4",
                "-nvkmsnosmooth",
                "amfi_get_out_of_my_way=0x1",
                "amfi=0x80",
                "ipc_control_port_options=0",
            ] {
                if !boot_args.split_whitespace().any(|t| t == req) {
                    bail!("nvidia profile missing required boot-arg '{req}'");
                }
            }
            for forbidden in ["nv_disable=1", "-wegnoegpu"] {
                if boot_args.split_whitespace().any(|t| t == forbidden) {
                    bail!("nvidia profile must not contain '{forbidden}'");
                }
            }
            if csr_bytes.len() != 4 {
                bail!("csr-active-config must be 4 bytes");
            }
            let csr_val = u32::from_le_bytes(csr_bytes.try_into().unwrap());
            if (csr_val & 0x0A43) != 0x0A43 {
                bail!(
                    "nvidia profile csr-active-config ({csr_val:#010x}) must include bits 0x0A43"
                );
            }
            if secure_boot != "Disabled" {
                bail!("nvidia profile requires SecureBootModel = Disabled");
            }
            if is_acpi_enabled("SSDT-Disable_GPU_GPP0.aml") {
                bail!("nvidia profile must NOT enable SSDT-Disable_GPU_GPP0.aml");
            }
            if is_kext_enabled("NootedRed.kext") {
                bail!("nvidia profile must NOT enable NootedRed.kext");
            }
            if !is_kext_enabled("Lilu.kext") || !is_kext_enabled("AMFIPass.kext") {
                bail!("nvidia profile requires Lilu.kext and AMFIPass.kext enabled");
            }
        }
        "igpu" => {
            if !is_acpi_enabled("SSDT-Disable_GPU_GPP0.aml") {
                bail!("igpu profile requires SSDT-Disable_GPU_GPP0.aml enabled");
            }
            if !is_acpi_enabled("SSDT-PNLF.aml") {
                bail!("igpu profile requires SSDT-PNLF.aml enabled");
            }
            if !is_kext_enabled("NootedRed.kext") {
                bail!("igpu profile requires NootedRed.kext enabled");
            }
        }
        "install" => {
            if is_kext_enabled("NootedRed.kext") {
                bail!("install profile must disable NootedRed.kext");
            }
            if boot_args.split_whitespace().any(|t| t == "nvfb=1" || t == "nvaccel=1") {
                bail!("install profile must not enable NullMoth nvfb/nvaccel boot-args");
            }
        }
        other => bail!("unknown profile '{other}'"),
    }

    Ok(())
}
