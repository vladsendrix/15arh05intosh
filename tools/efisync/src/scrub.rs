use anyhow::{Context, Result, bail};
use plist::Value;
use std::path::Path;

pub fn check_or_scrub(paths: &[&Path], check_only: bool) -> Result<bool> {
    let mut dirty = Vec::new();

    for path in paths {
        if !path.is_file() {
            continue;
        }
        let mut doc = Value::from_file(path)
            .with_context(|| format!("failed to parse {}", path.display()))?;
        let changed = inspect_and_scrub(&mut doc, check_only)?;
        if changed {
            dirty.push(path.display().to_string());
            if !check_only {
                doc.to_file_xml(path)
                    .with_context(|| format!("failed to write {}", path.display()))?;
            }
        }
    }

    if check_only && !dirty.is_empty() {
        bail!(
            "non-empty SMBIOS credentials found in: {} (run `efisync scrub` before committing)",
            dirty.join(", ")
        );
    }

    Ok(!dirty.is_empty())
}

pub fn inspect_and_scrub(doc: &mut Value, check_only: bool) -> Result<bool> {
    let generic = doc
        .as_dictionary_mut()
        .and_then(|d| d.get_mut("PlatformInfo"))
        .and_then(Value::as_dictionary_mut)
        .and_then(|d| d.get_mut("Generic"))
        .and_then(Value::as_dictionary_mut)
        .context("missing PlatformInfo.Generic")?;

    let mut found = false;
    for key in ["SystemSerialNumber", "MLB", "SystemUUID"] {
        if let Some(val) = generic.get(key).and_then(Value::as_string)
            && !val.is_empty()
        {
            found = true;
            if !check_only {
                generic.insert(key.to_string(), Value::String(String::new()));
            }
        }
    }
    if let Some(rom) = generic.get("ROM").and_then(Value::as_data)
        && !rom.is_empty()
    {
        found = true;
        if !check_only {
            generic.insert("ROM".to_string(), Value::Data(Vec::new()));
        }
    }

    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use plist::Dictionary;

    fn sample_doc_with_smbios() -> Value {
        let mut g = Dictionary::new();
        g.insert("SystemSerialNumber".into(), Value::String("C02FAKE12345".into()));
        g.insert("MLB".into(), Value::String("C02FAKE1234567890".into()));
        g.insert("SystemUUID".into(), Value::String("11111111-2222-3333-4444-555555555555".into()));
        g.insert("ROM".into(), Value::Data(vec![0x11, 0x22, 0x33, 0x44, 0x55, 0x66]));
        let mut pi = Dictionary::new();
        pi.insert("Generic".into(), Value::Dictionary(g));
        let mut root = Dictionary::new();
        root.insert("PlatformInfo".into(), Value::Dictionary(pi));
        Value::Dictionary(root)
    }

    #[test]
    fn detects_and_scrubs_smbios() {
        let mut doc = sample_doc_with_smbios();
        assert!(inspect_and_scrub(&mut doc, true).unwrap());
        assert!(inspect_and_scrub(&mut doc, false).unwrap());
        assert!(!inspect_and_scrub(&mut doc, true).unwrap());
    }
}
