use crate::manifest::ExtractMapping;
use anyhow::{Context, Result, bail};
use reqwest::blocking::Client;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;
use zip::ZipArchive;

pub fn download_with_sha256(client: &Client, url: &str, dest: &Path) -> Result<String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut resp = client
        .get(url)
        .send()
        .with_context(|| format!("failed to download {url}"))?;
    if !resp.status().is_success() {
        bail!("HTTP {} downloading {url}", resp.status());
    }

    let tmp = dest.with_extension("part");
    let mut out = File::create(&tmp)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 32768];
    loop {
        let n = resp.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
    }
    out.flush()?;
    fs::rename(&tmp, dest)?;
    Ok(hex::encode(hasher.finalize()))
}

pub fn sha256_dir(dir: &Path) -> Result<String> {
    let mut paths: Vec<PathBuf> = WalkDir::new(dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .collect();
    paths.sort();

    let mut hasher = Sha256::new();
    for p in paths {
        let rel = p.strip_prefix(dir).unwrap_or(&p);
        hasher.update(rel.to_string_lossy().as_bytes());
        hasher.update(b"\0");
        let bytes = fs::read(&p)?;
        hasher.update(&bytes);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn install_raw_file(src: &Path, root: &Path, mapping: &ExtractMapping) -> Result<()> {
    let dst = root.join(&mapping.to);
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(src, &dst)
        .with_context(|| format!("failed copying {} to {}", src.display(), dst.display()))?;
    if mapping.executable {
        set_executable(&dst)?;
    }
    Ok(())
}

pub fn extract_zip_mappings(
    zip_path: &Path,
    root: &Path,
    mappings: &[ExtractMapping],
) -> Result<()> {
    let file = File::open(zip_path)
        .with_context(|| format!("failed to open archive {}", zip_path.display()))?;
    let mut archive = ZipArchive::new(file)?;

    // Check whether all files live under a single top-level wrapper folder, or extract directly by suffix match.
    for mapping in mappings {
        let wanted = mapping.from.trim_matches('/');
        let is_kext = wanted.ends_with(".kext");
        let dst = root.join(&mapping.to);

        if is_kext {
            extract_dir_from_zip(&mut archive, wanted, &dst)?;
        } else {
            extract_file_from_zip(&mut archive, wanted, &dst, mapping.executable)?;
        }
    }
    Ok(())
}

fn clean_rel_path(raw: &str) -> Option<PathBuf> {
    let p = Path::new(raw);
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(s) => clean.push(s),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(clean)
}

fn extract_dir_from_zip<R: Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    wanted_dir: &str,
    dst_dir: &Path,
) -> Result<()> {
    if dst_dir.exists() {
        fs::remove_dir_all(dst_dir)?;
    }
    let mut matched = 0usize;
    let needle_exact = format!("{wanted_dir}/");
    let needle_nested = format!("/{wanted_dir}/");

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().replace('\\', "/");
        if name.contains("__MACOSX/") || name.contains(".dSYM/") {
            continue;
        }
        let rel_inside = if let Some(rest) = name.strip_prefix(&needle_exact) {
            rest
        } else if let Some(idx) = name.find(&needle_nested) {
            &name[idx + needle_nested.len()..]
        } else {
            continue;
        };
        if rel_inside.is_empty() {
            continue;
        }
        let Some(clean_sub) = clean_rel_path(rel_inside) else {
            bail!("unsafe zip entry path: {name}");
        };
        let target = dst_dir.join(clean_sub);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target)?;
            std::io::copy(&mut entry, &mut out)?;
            if let Some(mode) = entry.unix_mode()
                && (mode & 0o111) != 0
            {
                let mut perms = fs::metadata(&target)?.permissions();
                perms.set_mode(0o755);
                fs::set_permissions(&target, perms)?;
            }
        }
        matched += 1;
    }

    if matched == 0 {
        bail!("directory '{wanted_dir}' not found inside zip archive");
    }
    Ok(())
}

fn extract_file_from_zip<R: Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    wanted_file: &str,
    dst_file: &Path,
    executable: bool,
) -> Result<()> {
    let needle_nested = format!("/{wanted_file}");
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        if name.contains("__MACOSX/") || name.contains(".dSYM/") {
            continue;
        }
        if name == wanted_file || name.ends_with(&needle_nested) {
            if let Some(parent) = dst_file.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(dst_file)?;
            std::io::copy(&mut entry, &mut out)?;
            if executable {
                set_executable(dst_file)?;
            }
            return Ok(());
        }
    }
    bail!("file '{wanted_file}' not found inside zip archive");
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    if !src.exists() {
        bail!("pinned source {} does not exist", src.display());
    }
    if dst.exists() {
        fs::remove_dir_all(dst)?;
    }
    for entry in WalkDir::new(src) {
        let entry = entry?;
        let rel = entry.path().strip_prefix(src)?;
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(entry.path(), &target)?;
            let src_mode = fs::metadata(entry.path())?.permissions().mode();
            if (src_mode & 0o111) != 0 {
                set_executable(&target)?;
            }
        }
    }
    Ok(())
}

fn set_executable(path: &Path) -> Result<()> {
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms)?;
    Ok(())
}
