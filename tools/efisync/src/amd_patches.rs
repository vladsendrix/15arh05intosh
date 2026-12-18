use anyhow::{Context, Result, bail};
use plist::{Dictionary, Value};
use reqwest::blocking::Client;
use std::path::Path;

pub const AMD_VANILLA_URL: &str =
    "https://raw.githubusercontent.com/AMD-OSX/AMD_Vanilla/master/patches.plist";

pub fn fetch_and_apply_amd_patches(
    client: &Client,
    base_plist_path: &Path,
    cores: u8,
) -> Result<usize> {
    let bytes = client
        .get(AMD_VANILLA_URL)
        .send()
        .context("failed to fetch AMD_Vanilla patches.plist")?
        .error_for_status()
        .context("HTTP error fetching AMD_Vanilla patches.plist")?
        .bytes()?;

    let patches_val = Value::from_reader_xml(bytes.as_ref())
        .context("failed to parse AMD_Vanilla patches.plist")?;
    let mut patched = extract_and_customize_patches(&patches_val, cores)?;

    let mut base = Value::from_file(base_plist_path)
        .with_context(|| format!("failed to read {}", base_plist_path.display()))?;
    let count = patched.len();
    set_kernel_patches(&mut base, std::mem::take(&mut patched))?;
    base.to_file_xml(base_plist_path)
        .with_context(|| format!("failed to write {}", base_plist_path.display()))?;
    Ok(count)
}

pub fn extract_and_customize_patches(patches_plist: &Value, cores: u8) -> Result<Vec<Value>> {
    let root = patches_plist
        .as_dictionary()
        .context("AMD_Vanilla root is not a dict")?;
    let kernel = root
        .get("Kernel")
        .and_then(Value::as_dictionary)
        .context("AMD_Vanilla missing Kernel dict")?;
    let raw_patches = kernel
        .get("Patch")
        .and_then(Value::as_array)
        .context("AMD_Vanilla missing Kernel.Patch array")?;

    let mut out = Vec::with_capacity(raw_patches.len() + 2);
    let mut core_patches_found = 0usize;
    let mut has_tahoe_25_4_thread_patch = raw_patches.iter().any(|p| {
        p.as_dictionary()
            .and_then(|d| d.get("MinKernel"))
            .and_then(Value::as_string)
            == Some("25.4.0")
    });
    let mut has_tahoe_25_0_probebus = raw_patches.iter().any(|p| {
        p.as_dictionary()
            .is_some_and(|d| {
                d.get("MinKernel").and_then(Value::as_string) == Some("25.0.0")
                    && d.get("Comment")
                        .and_then(Value::as_string)
                        .unwrap_or_default()
                        .contains("probeBusGated")
            })
    });

    for item in raw_patches {
        let mut dict = item
            .as_dictionary()
            .cloned()
            .context("Kernel.Patch item is not a dict")?;
        let comment = dict
            .get("Comment")
            .and_then(Value::as_string)
            .unwrap_or_default()
            .to_string();

        if comment.contains("Force cpuid_cores_per_package") {
            let rep = dict
                .get("Replace")
                .and_then(Value::as_data)
                .context("cpuid_cores_per_package missing Replace bytes")?;
            if rep.len() < 2 {
                bail!("unexpected Replace length in {comment}");
            }
            let mut new_rep = rep.to_vec();
            new_rep[1] = cores;
            dict.insert("Replace".to_string(), Value::Data(new_rep));
            core_patches_found += 1;
        }

        // Ensure Darwin 25.0.0+ probeBusGated (Disable 10 bit tags) splits cleanly for Tahoe
        if !has_tahoe_25_0_probebus
            && comment.contains("probeBusGated")
            && dict.get("MaxKernel").and_then(Value::as_string) == Some("25.99.99")
        {
            dict.insert("MaxKernel".to_string(), Value::String("24.99.99".into()));
            out.push(Value::Dictionary(dict));
            out.push(Value::Dictionary(build_tahoe_probebus_patch()?));
            has_tahoe_25_0_probebus = true;
            continue;
        }

        // Ensure Darwin 25.4.0+ (Tahoe 26.4+) thread_invoke/thread_dispatch offset fix (0x488 -> 0x490)
        if !has_tahoe_25_4_thread_patch
            && comment.contains("thread_invoke, thread_dispatch")
            && dict.get("MaxKernel").and_then(Value::as_string) == Some("25.99.99")
        {
            dict.insert("MaxKernel".to_string(), Value::String("25.3.99".into()));
            out.push(Value::Dictionary(dict));
            out.push(Value::Dictionary(build_tahoe_26_4_thread_patch()?));
            has_tahoe_25_4_thread_patch = true;
            continue;
        }

        out.push(Value::Dictionary(dict));
    }

    if core_patches_found != 4 {
        bail!("expected 4 cpuid_cores_per_package patches, found {core_patches_found}");
    }
    Ok(out)
}

fn build_tahoe_probebus_patch() -> Result<Dictionary> {
    let mut d = Dictionary::new();
    d.insert("Arch".into(), Value::String("x86_64".into()));
    d.insert(
        "Base".into(),
        Value::String("__ZN11IOPCIBridge13probeBusGatedEP14probeBusParams".into()),
    );
    d.insert(
        "Comment".into(),
        Value::String("CaseySJ | probeBusGated | Disable 10 bit tags | 26.0+".into()),
    );
    d.insert("Count".into(), Value::Integer(1.into()));
    d.insert("Enabled".into(), Value::Boolean(true));
    d.insert("Find".into(), Value::Data(hex::decode("e0117340")?));
    d.insert(
        "Identifier".into(),
        Value::String("com.apple.iokit.IOPCIFamily".into()),
    );
    d.insert("Limit".into(), Value::Integer(0.into()));
    d.insert("Mask".into(), Value::Data(hex::decode("f0fffff0")?));
    d.insert("MaxKernel".into(), Value::String("25.99.99".into()));
    d.insert("MinKernel".into(), Value::String("25.0.0".into()));
    d.insert("Replace".into(), Value::Data(hex::decode("00000200")?));
    d.insert("ReplaceMask".into(), Value::Data(hex::decode("00000f00")?));
    d.insert("Skip".into(), Value::Integer(0.into()));
    Ok(d)
}

fn build_tahoe_26_4_thread_patch() -> Result<Dictionary> {
    let mut d = Dictionary::new();
    d.insert("Arch".into(), Value::String("x86_64".into()));
    d.insert("Base".into(), Value::String(String::new()));
    d.insert(
        "Comment".into(),
        Value::String(
            "laobamac | thread_invoke, thread_dispatch | Remove non-monotonic time panic | 26.4+"
                .into(),
        ),
    );
    d.insert("Count".into(), Value::Integer(2.into()));
    d.insert("Enabled".into(), Value::Boolean(true));
    d.insert(
        "Find".into(),
        Value::Data(hex::decode("480000900400000f0000000000")?),
    );
    d.insert("Identifier".into(), Value::String("kernel".into()));
    d.insert("Limit".into(), Value::Integer(0.into()));
    d.insert(
        "Mask".into(),
        Value::Data(hex::decode("480000f0ffffffff0000000000")?),
    );
    d.insert("MaxKernel".into(), Value::String("25.99.99".into()));
    d.insert("MinKernel".into(), Value::String("25.4.0".into()));
    d.insert(
        "Replace".into(),
        Value::Data(hex::decode("00000000000000669066906690")?),
    );
    d.insert(
        "ReplaceMask".into(),
        Value::Data(hex::decode("00000000000000ffffffffffff")?),
    );
    d.insert("Skip".into(), Value::Integer(0.into()));
    Ok(d)
}

pub fn set_kernel_patches(plist_root: &mut Value, patches: Vec<Value>) -> Result<()> {
    let root = plist_root
        .as_dictionary_mut()
        .context("config plist root is not a dict")?;
    let kernel = root
        .get_mut("Kernel")
        .and_then(Value::as_dictionary_mut)
        .context("config plist missing Kernel dict")?;
    kernel.insert("Patch".to_string(), Value::Array(patches));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_patches_plist() -> Value {
        let mut arr = Vec::new();
        for (min, max, rep) in [
            ("17.0.0", "18.99.99", "b80800000000"),
            ("19.0.0", "20.99.99", "ba0800000000"),
            ("21.0.0", "22.3.99", "ba0800000090"),
            ("22.4.0", "25.99.99", "ba08000000"),
        ] {
            let mut d = Dictionary::new();
            d.insert(
                "Comment".into(),
                Value::String("algrey | Force cpuid_cores_per_package to constant".into()),
            );
            d.insert("MinKernel".into(), Value::String(min.into()));
            d.insert("MaxKernel".into(), Value::String(max.into()));
            d.insert("Enabled".into(), Value::Boolean(true));
            d.insert("Replace".into(), Value::Data(hex::decode(rep).unwrap()));
            arr.push(Value::Dictionary(d));
        }

        let mut pb = Dictionary::new();
        pb.insert(
            "Comment".into(),
            Value::String("CaseySJ | probeBusGated | Disable 10 bit tags".into()),
        );
        pb.insert("MinKernel".into(), Value::String("21.0.0".into()));
        pb.insert("MaxKernel".into(), Value::String("25.99.99".into()));
        pb.insert("Enabled".into(), Value::Boolean(true));
        arr.push(Value::Dictionary(pb));

        let mut th = Dictionary::new();
        th.insert(
            "Comment".into(),
            Value::String("Visual | thread_invoke, thread_dispatch | Remove non-monotonic".into()),
        );
        th.insert("MinKernel".into(), Value::String("21.0.0".into()));
        th.insert("MaxKernel".into(), Value::String("25.99.99".into()));
        th.insert("Enabled".into(), Value::Boolean(true));
        arr.push(Value::Dictionary(th));

        let mut k = Dictionary::new();
        k.insert("Patch".into(), Value::Array(arr));
        let mut root = Dictionary::new();
        root.insert("Kernel".into(), Value::Dictionary(k));
        Value::Dictionary(root)
    }

    #[test]
    fn rewrites_to_six_cores_and_adds_tahoe_25_4_patch() {
        let out = extract_and_customize_patches(&sample_patches_plist(), 6).unwrap();
        let core_bytes: Vec<u8> = out
            .iter()
            .filter_map(|v| v.as_dictionary())
            .filter(|d| {
                d.get("Comment")
                    .and_then(Value::as_string)
                    .unwrap_or_default()
                    .contains("Force cpuid_cores_per_package")
            })
            .map(|d| d.get("Replace").and_then(Value::as_data).unwrap()[1])
            .collect();
        assert_eq!(core_bytes, vec![6, 6, 6, 6]);

        assert!(out.iter().any(|v| {
            v.as_dictionary()
                .and_then(|d| d.get("MinKernel"))
                .and_then(Value::as_string)
                == Some("25.4.0")
        }));
        assert!(out.iter().any(|v| {
            v.as_dictionary().is_some_and(|d| {
                d.get("MinKernel").and_then(Value::as_string) == Some("25.0.0")
                    && d.get("Comment")
                        .and_then(Value::as_string)
                        .unwrap_or_default()
                        .contains("probeBusGated")
            })
        }));
    }
}
