use crate::manifest::{Component, SourceType};
use anyhow::{Context, Result, bail};
use regex::Regex;
use reqwest::blocking::Client;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};
use serde::Deserialize;
use std::process::Command;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ResolvedRelease {
    pub tag: String,
    pub asset_name: String,
    pub download_url: String,
}

#[derive(Debug, Deserialize)]
struct ReleaseDto {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<AssetDto>,
}

#[derive(Debug, Deserialize)]
struct AssetDto {
    name: String,
    browser_download_url: String,
}

pub fn build_http_client() -> Result<Client> {
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static("15arh05intosh-efisync/0.1"));
    let client = Client::builder()
        .default_headers(headers)
        .timeout(Duration::from_secs(60))
        .build()?;
    Ok(client)
}

pub fn detect_github_token() -> Option<String> {
    if let Ok(tok) = std::env::var("GITHUB_TOKEN") {
        let trimmed = tok.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    if let Ok(out) = Command::new("gh").args(["auth", "token"]).output()
        && out.status.success()
    {
        let tok = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !tok.is_empty() {
            return Some(tok);
        }
    }
    None
}

pub fn resolve_component(
    client: &Client,
    comp: &Component,
    github_token: Option<&str>,
) -> Result<Option<ResolvedRelease>> {
    match comp.source_type {
        SourceType::PinnedLocal => Ok(None),
        SourceType::GithubRaw => {
            let url = comp
                .url
                .as_deref()
                .with_context(|| format!("missing url for github_raw component {}", comp.name))?;
            let filename = url.rsplit('/').next().unwrap_or(&comp.name).to_string();
            Ok(Some(ResolvedRelease {
                tag: "master".to_string(),
                asset_name: filename,
                download_url: url.to_string(),
            }))
        }
        SourceType::GithubRelease => {
            let repo = comp
                .repo
                .as_deref()
                .with_context(|| format!("missing repo for {}", comp.name))?;
            let api_url = format!("https://api.github.com/repos/{repo}/releases?per_page=10");
            fetch_release_from_api(client, &api_url, comp, github_token)
        }
        SourceType::ForgejoRelease => {
            let base = comp
                .repo
                .as_deref()
                .with_context(|| format!("missing repo API base for {}", comp.name))?;
            let api_url = format!("{}/releases?limit=10", base.trim_end_matches('/'));
            fetch_release_from_api(client, &api_url, comp, None)
        }
    }
}

fn fetch_release_from_api(
    client: &Client,
    api_url: &str,
    comp: &Component,
    bearer_token: Option<&str>,
) -> Result<Option<ResolvedRelease>> {
    let mut req = client.get(api_url);
    if let Some(tok) = bearer_token {
        req = req.header(AUTHORIZATION, format!("Bearer {tok}"));
    }
    let resp = req
        .send()
        .with_context(|| format!("request failed for {} ({api_url})", comp.name))?;
    if !resp.status().is_success() {
        bail!(
            "HTTP {} fetching release metadata for {} ({api_url})",
            resp.status(),
            comp.name
        );
    }
    let releases: Vec<ReleaseDto> = resp
        .json()
        .with_context(|| format!("invalid JSON release list for {}", comp.name))?;

    let pattern = comp.asset_pattern.as_deref().unwrap_or(".*");
    let re = Regex::new(pattern)
        .with_context(|| format!("invalid asset_pattern '{pattern}' for {}", comp.name))?;

    for rel in releases {
        if rel.draft || (rel.prerelease && !comp.include_prerelease) {
            continue;
        }
        if let Some(asset) = rel.assets.into_iter().find(|a| re.is_match(&a.name)) {
            return Ok(Some(ResolvedRelease {
                tag: rel.tag_name,
                asset_name: asset.name,
                download_url: asset.browser_download_url,
            }));
        }
    }
    bail!(
        "no matching release asset found for {} (pattern: {pattern})",
        comp.name
    )
}
