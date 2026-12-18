mod amd_patches;
mod extract;
mod manifest;
mod profile;
mod scrub;
mod upstream;
mod verify;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use manifest::{ComponentKind, LockedComponent, SourceType, load_lockfile, load_manifest, save_lockfile};
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

#[derive(Parser)]
#[command(name = "efisync", version, about = "Legion 5 15ARH05 OpenCore EFI updater, builder & verifier")]
struct Cli {
    /// Repository root directory (defaults to current working directory)
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Check upstream releases vs manifest.lock.json without modifying files
    Check {
        /// Filter to a single component name
        #[arg(long)]
        only: Option<String>,
    },
    /// Download and sync OpenCore, kexts, and pinned local kexts
    Update {
        /// Show what would be updated without writing files
        #[arg(long)]
        dry_run: bool,
        /// Filter to a single component name
        #[arg(long)]
        only: Option<String>,
        /// Re-download even if lockfile SHA/tag already matches
        #[arg(long)]
        force: bool,
    },
    /// Fetch AMD_Vanilla patches.plist, apply Tahoe 25.4+ fix and set physical core count
    AmdPatches {
        /// Physical CPU core count (6 for Ryzen 5 4600H, 8 for Ryzen 7 4800H)
        #[arg(long, default_value_t = 6)]
        cores: u8,
    },
    /// Compose config/base.plist + profile overlay (+ optional smbios.local.toml) into EFI/OC/config.plist
    Build {
        /// Target GPU/boot profile: nvidia, igpu, or install
        #[arg(long, default_value = "nvidia")]
        profile: String,
        /// Enable SSDT-Disable_NVMe_GPP1.aml to hide an incompatible NVMe in slot GPP1 (e.g. Samsung PM981/PM981a, SK hynix PC611) from macOS
        #[arg(long, alias = "disable-pm981a")]
        disable_nvme_gpp1: bool,
    },
    /// Validate EFI/OC/config.plist, on-disk binaries, AMD core-count patches, profile invariants, and ocvalidate
    Verify {
        /// Assert profile-specific invariants (nvidia, igpu, or install)
        #[arg(long)]
        profile: Option<String>,
        /// Expected physical core count in cpuid_cores_per_package (6 for 4600H, 8 for 4800H)
        #[arg(long, default_value_t = 6)]
        cores: u8,
    },
    /// Scrub (or --check) SMBIOS serial/MLB/UUID/ROM in config/base.plist and EFI/OC/config.plist
    Scrub {
        /// Fail with non-zero exit if non-empty SMBIOS values exist
        #[arg(long)]
        check: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = cli.root.canonicalize().unwrap_or(cli.root);
    let manifest_path = root.join("manifest.toml");

    match cli.command {
        Commands::Check { only } => cmd_check(&root, &manifest_path, only.as_deref()),
        Commands::Update {
            dry_run,
            only,
            force,
        } => cmd_update(&root, &manifest_path, dry_run, only.as_deref(), force),
        Commands::AmdPatches { cores } => cmd_amd_patches(&root, cores),
        Commands::Build {
            profile,
            disable_nvme_gpp1,
        } => cmd_build(&root, &profile, disable_nvme_gpp1),
        Commands::Verify { profile, cores } => cmd_verify(&root, profile.as_deref(), cores),
        Commands::Scrub { check } => cmd_scrub(&root, check),
    }
}

fn cmd_check(root: &Path, manifest_path: &Path, only: Option<&str>) -> Result<()> {
    let manifest = load_manifest(manifest_path)?;
    let lock_path = root.join(&manifest.settings.lock_file);
    let lock = load_lockfile(&lock_path)?;
    let client = upstream::build_http_client()?;
    let token = upstream::detect_github_token();

    println!(
        "{:<24} {:<10} {:<16} {:<16} {}",
        "COMPONENT", "STATUS", "LOCKED", "LATEST", "NOTES"
    );
    println!("{}", "-".repeat(88));

    for comp in &manifest.components {
        if let Some(filter) = only
            && !comp.name.eq_ignore_ascii_case(filter)
        {
            continue;
        }
        let locked_tag = lock
            .components
            .get(&comp.name)
            .map(|c| c.tag.as_str())
            .unwrap_or("(none)");

        match comp.source_type {
            SourceType::PinnedLocal => {
                println!(
                    "{:<24} {:<10} {:<16} {:<16} {}",
                    comp.name,
                    "PINNED",
                    locked_tag,
                    "local",
                    comp.notes.as_deref().unwrap_or("")
                );
            }
            _ => match upstream::resolve_component(&client, comp, token.as_deref()) {
                Ok(Some(res)) => {
                    let status = if comp.kind == ComponentKind::Tracker {
                        if locked_tag == res.tag { "TRACKED" } else { "NEW_REL" }
                    } else if locked_tag == res.tag {
                        "UP2DATE"
                    } else {
                        "UPDATE"
                    };
                    println!(
                        "{:<24} {:<10} {:<16} {:<16} {}",
                        comp.name,
                        status,
                        locked_tag,
                        res.tag,
                        if comp.pinned { "pinned fork" } else { "" }
                    );
                }
                Ok(None) => {}
                Err(e) => {
                    println!(
                        "{:<24} {:<10} {:<16} {:<16} {}",
                        comp.name, "ERROR", locked_tag, "-", e
                    );
                }
            },
        }
    }
    Ok(())
}

fn cmd_update(
    root: &Path,
    manifest_path: &Path,
    dry_run: bool,
    only: Option<&str>,
    force: bool,
) -> Result<()> {
    let manifest = load_manifest(manifest_path)?;
    let lock_path = root.join(&manifest.settings.lock_file);
    let mut lock = load_lockfile(&lock_path)?;
    let cache_dl = root.join(&manifest.settings.cache_dir).join("downloads");
    let client = upstream::build_http_client()?;
    let token = upstream::detect_github_token();
    let now = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "unknown".to_string());

    for comp in &manifest.components {
        if let Some(filter) = only
            && !comp.name.eq_ignore_ascii_case(filter)
        {
            continue;
        }

        if comp.kind == ComponentKind::Tracker {
            if let Some(res) = upstream::resolve_component(&client, comp, token.as_deref())? {
                println!(
                    "[tracker] {}: latest={} ({})",
                    comp.name, res.tag, res.asset_name
                );
                if !dry_run {
                    lock.components.insert(
                        comp.name.clone(),
                        LockedComponent {
                            tag: res.tag,
                            asset_name: res.asset_name,
                            url: res.download_url,
                            sha256: String::new(),
                            updated_at: now.clone(),
                            pinned: comp.pinned,
                        },
                    );
                }
            }
            continue;
        }

        match comp.source_type {
            SourceType::PinnedLocal => {
                for m in &comp.extract {
                    let src = root.join(&m.from);
                    let dst = root.join(&m.to);
                    let sha = extract::sha256_dir(&src)
                        .with_context(|| format!("missing pinned local kext {}", src.display()))?;
                    if dry_run {
                        println!("[dry-run] sync pinned local {} -> {}", m.from, m.to);
                    } else {
                        extract::copy_dir_recursive(&src, &dst)?;
                        println!("[pinned] synced {} -> {}", m.from, m.to);
                        lock.components.insert(
                            comp.name.clone(),
                            LockedComponent {
                                tag: "local".to_string(),
                                asset_name: m.from.clone(),
                                url: m.from.clone(),
                                sha256: sha,
                                updated_at: now.clone(),
                                pinned: true,
                            },
                        );
                    }
                }
            }
            SourceType::GithubRaw => {
                let res = upstream::resolve_component(&client, comp, token.as_deref())?
                    .context("missing resolved raw component")?;
                let dl_path = cache_dl.join(&comp.name).join(&res.asset_name);
                if dry_run {
                    println!("[dry-run] fetch raw {} -> {}", comp.name, res.download_url);
                    continue;
                }
                let sha = extract::download_with_sha256(&client, &res.download_url, &dl_path)?;
                for m in &comp.extract {
                    extract::install_raw_file(&dl_path, root, m)?;
                }
                println!("[raw] updated {} ({})", comp.name, &sha[..12]);
                lock.components.insert(
                    comp.name.clone(),
                    LockedComponent {
                        tag: res.tag,
                        asset_name: res.asset_name,
                        url: res.download_url,
                        sha256: sha,
                        updated_at: now.clone(),
                        pinned: comp.pinned,
                    },
                );
            }
            SourceType::GithubRelease | SourceType::ForgejoRelease => {
                let res = upstream::resolve_component(&client, comp, token.as_deref())?
                    .context("missing resolved release")?;
                let locked = lock.components.get(&comp.name);
                let all_targets_exist = comp
                    .extract
                    .iter()
                    .all(|m| root.join(&m.to).exists());
                if !force
                    && all_targets_exist
                    && locked.is_some_and(|l| l.tag == res.tag && l.asset_name == res.asset_name)
                {
                    println!("[skip] {} already at {}", comp.name, res.tag);
                    continue;
                }
                if dry_run {
                    println!(
                        "[dry-run] update {} {} -> {} ({})",
                        comp.name,
                        locked.map(|l| l.tag.as_str()).unwrap_or("none"),
                        res.tag,
                        res.asset_name
                    );
                    continue;
                }
                let dl_path = cache_dl.join(&comp.name).join(&res.asset_name);
                let sha = if dl_path.is_file() && !force {
                    let bytes = std::fs::read(&dl_path)?;
                    use sha2::{Digest, Sha256};
                    hex::encode(Sha256::digest(&bytes))
                } else {
                    extract::download_with_sha256(&client, &res.download_url, &dl_path)?
                };
                extract::extract_zip_mappings(&dl_path, root, &comp.extract)
                    .with_context(|| format!("failed extracting {} ({})", comp.name, res.asset_name))?;
                println!("[updated] {} -> {} ({})", comp.name, res.tag, res.asset_name);
                lock.components.insert(
                    comp.name.clone(),
                    LockedComponent {
                        tag: res.tag,
                        asset_name: res.asset_name,
                        url: res.download_url,
                        sha256: sha,
                        updated_at: now.clone(),
                        pinned: comp.pinned,
                    },
                );
            }
        }
    }

    if !dry_run {
        save_lockfile(&lock_path, &lock)?;
        println!("Wrote {}", lock_path.display());
    }
    Ok(())
}

fn cmd_amd_patches(root: &Path, cores: u8) -> Result<()> {
    let client = upstream::build_http_client()?;
    let base_plist = root.join("config/base.plist");
    let count = amd_patches::fetch_and_apply_amd_patches(&client, &base_plist, cores)?;
    println!(
        "Applied {count} AMD_Vanilla kernel patches (patched to {cores} cores + Darwin 25.4.0+ Tahoe fix) into {}",
        base_plist.display()
    );
    Ok(())
}

fn cmd_build(root: &Path, profile_name: &str, disable_nvme_gpp1: bool) -> Result<()> {
    let base_plist = root.join("config/base.plist");
    let profile_path = root.join(format!("config/profiles/{profile_name}.toml"));
    let smbios_path = root.join("smbios.local.toml");
    let out_plist = root.join("EFI/OC/config.plist");

    let prof = profile::load_profile(&profile_path)?;
    let smbios = profile::load_local_smbios(&smbios_path)?;
    profile::build_config(&base_plist, &prof, smbios.as_ref(), disable_nvme_gpp1, &out_plist)?;
    println!(
        "Built {} (profile={}, smbios_injected={}, disable_nvme_gpp1={})",
        out_plist.display(),
        prof.name,
        smbios.is_some(),
        disable_nvme_gpp1
    );
    Ok(())
}

fn cmd_verify(root: &Path, profile_name: Option<&str>, cores: u8) -> Result<()> {
    let efi_dir = root.join("EFI");
    let config_path = efi_dir.join("OC/config.plist");
    let ocvalidate_path = root.join(".cache/bin/ocvalidate");
    let ocvalidate = if ocvalidate_path.is_file() {
        Some(ocvalidate_path.as_path())
    } else {
        None
    };

    let msgs = verify::verify_efi(&efi_dir, &config_path, profile_name, cores, ocvalidate)?;
    for m in msgs {
        println!("  [OK] {m}");
    }
    Ok(())
}

fn cmd_scrub(root: &Path, check: bool) -> Result<()> {
    let base_plist = root.join("config/base.plist");
    let out_plist = root.join("EFI/OC/config.plist");
    let targets = [base_plist.as_path(), out_plist.as_path()];
    let had_smbios = scrub::check_or_scrub(&targets, check)?;
    if check {
        println!("SMBIOS check passed (no credentials present in tracked plists).");
    } else if had_smbios {
        println!("Scrubbed SMBIOS credentials from plists.");
    } else {
        println!("Plists already clean.");
    }
    Ok(())
}
