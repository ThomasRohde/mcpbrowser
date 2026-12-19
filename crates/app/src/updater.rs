use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::storage;

pub const GITHUB_REPO: &str = "ThomasRohde/ternlet";
pub const GITHUB_RELEASES_PAGE: &str = "https://github.com/ThomasRohde/ternlet/releases";
const ALLOWED_DOWNLOAD_PREFIX: &str = "https://github.com/ThomasRohde/ternlet/releases/download/";
const MAX_INSTALLER_BYTES: usize = 120 * 1024 * 1024;

/// Metadata for a newer GitHub Release discovered by the auto-updater.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub html_url: String,
    pub body: String,
    pub published_at: Option<String>,
    pub prerelease: bool,
    pub installer_name: Option<String>,
    pub installer_url: Option<String>,
    pub checksums_url: Option<String>,
}

/// The title bar, update banner and Settings must agree on what a click will do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateAction {
    ReleaseNotes,
    Download,
    Downloading,
    Install { path: PathBuf, verified: bool },
}

impl ReleaseInfo {
    pub fn action(
        &self,
        downloaded: Option<&(ReleaseInfo, PathBuf, bool)>,
        downloading: bool,
    ) -> UpdateAction {
        if self.installer_url.is_none() {
            return UpdateAction::ReleaseNotes;
        }
        if downloading {
            return UpdateAction::Downloading;
        }
        if let Some((release, path, verified)) = downloaded
            && release.tag_name == self.tag_name
            && release.installer_url == self.installer_url
            && (*verified || self.checksums_url.is_none())
            && path.is_file()
        {
            return UpdateAction::Install {
                path: path.clone(),
                verified: *verified,
            };
        }
        UpdateAction::Download
    }
}

/// Asynchronous events sent from background update tasks into the GPUI UI.
#[derive(Debug, Clone)]
pub enum UpdateEvent {
    CheckStarted,
    UpToDate { checked_at: DateTime<Utc>, manual: bool },
    UpdateAvailable {
        release: ReleaseInfo,
        checked_at: DateTime<Utc>,
        manual: bool,
    },
    CheckFailed { error: String, manual: bool },
    DownloadStarted { tag_name: String },
    DownloadReady {
        release: ReleaseInfo,
        installer_path: PathBuf,
        sha256_verified: bool,
    },
    DownloadFailed { error: String },
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

fn installer_asset(assets: &[GhAsset]) -> Option<&GhAsset> {
    assets.iter().find(|asset| {
        let name = asset.name.to_ascii_lowercase();
        name.starts_with("ternlet-setup-") && name.ends_with(".exe")
    })
}

/// Current compiled `Ternlet` version from `Cargo.toml`.
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Directory storing downloaded update installers (`%LOCALAPPDATA%\Ternlet\updates`).
pub fn updates_dir() -> PathBuf {
    storage::app_data_root().join("updates")
}

/// Parsed semantic version `(major, minor, patch, prerelease)` for ordering GitHub Release tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Option<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        let (core, pre) = match trimmed.split_once('-') {
            Some((c, p)) => (c, Some(p.to_string())),
            None => (trimmed, None),
        };
        let core = core.split('+').next().unwrap_or(core);
        let mut parts = core.split('.');
        let major: u64 = parts.next()?.parse().ok()?;
        let minor: u64 = parts.next().unwrap_or("0").parse().ok()?;
        let patch: u64 = parts.next().unwrap_or("0").parse().ok()?;
        Some(Self {
            major,
            minor,
            patch,
            prerelease: pre.filter(|s| !s.is_empty()),
        })
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        self.major
            .cmp(&other.major)
            .then_with(|| self.minor.cmp(&other.minor))
            .then_with(|| self.patch.cmp(&other.patch))
            .then_with(|| match (&self.prerelease, &other.prerelease) {
                (None, None) => Ordering::Equal,
                // Stable release is newer than a prerelease of the same version.
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Returns true if `candidate_tag` is strictly newer than `current_ver`.
pub fn is_newer_version(current_ver: &str, candidate_tag: &str) -> bool {
    match (SemVer::parse(current_ver), SemVer::parse(candidate_tag)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

fn build_http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(format!("Ternlet/{}", current_version()))
        .timeout(Duration::from_secs(30))
        .build()
        .context("failed to initialize HTTPS client for updater")
}

/// Query GitHub Releases for `ThomasRohde/ternlet` and return the newest release if it is
/// strictly newer than `current_version()`.
pub async fn check_for_update(include_prereleases: bool) -> Result<Option<ReleaseInfo>> {
    let client = build_http_client()?;

    let chosen: Option<GhRelease> = if include_prereleases {
        let url = format!(
            "https://api.github.com/repos/{GITHUB_REPO}/releases?per_page=10"
        );
        let resp = client
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .context("failed to contact GitHub Releases API")?;
        if !resp.status().is_success() {
            bail!("GitHub Releases API returned HTTP {}", resp.status());
        }
        let list: Vec<GhRelease> = resp
            .json()
            .await
            .context("failed to parse GitHub Releases list")?;
        list.into_iter().find(|r| !r.draft)
    } else {
        let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
        let resp = client
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .context("failed to contact GitHub Releases API")?;
        if resp.status().as_u16() == 404 {
            return Ok(None);
        }
        if !resp.status().is_success() {
            bail!("GitHub Releases API returned HTTP {}", resp.status());
        }
        let rel: GhRelease = resp
            .json()
            .await
            .context("failed to parse GitHub Release payload")?;
        if rel.draft { None } else { Some(rel) }
    };

    let Some(rel) = chosen else {
        return Ok(None);
    };

    if !is_newer_version(current_version(), &rel.tag_name) {
        return Ok(None);
    }

    let installer_asset = installer_asset(&rel.assets);
    let checksums_asset = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"));

    let version = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    Ok(Some(ReleaseInfo {
        tag_name: rel.tag_name,
        version,
        html_url: rel.html_url,
        body: rel.body,
        published_at: rel.published_at,
        prerelease: rel.prerelease,
        installer_name: installer_asset.map(|a| a.name.clone()),
        installer_url: installer_asset.map(|a| a.browser_download_url.clone()),
        checksums_url: checksums_asset.map(|a| a.browser_download_url.clone()),
    }))
}

pub fn is_allowed_release_download_url(url: &str) -> bool {
    url.starts_with(ALLOWED_DOWNLOAD_PREFIX)
}

/// Parse a `SHA256SUMS.txt` file and return the expected lowercase hex SHA-256 for `filename`.
pub fn find_expected_sha256(sums_text: &str, filename: &str) -> Option<String> {
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name.eq_ignore_ascii_case(filename)
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Download the release installer from GitHub Releases and verify its SHA-256 against
/// `SHA256SUMS.txt` when present on the release.
pub async fn download_and_verify_installer(release: &ReleaseInfo) -> Result<(PathBuf, bool)> {
    let Some(installer_url) = release.installer_url.as_deref() else {
        bail!("Release {} does not include a Windows Setup installer asset yet (build may still be in progress).", release.tag_name);
    };
    let Some(installer_name) = release.installer_name.as_deref() else {
        bail!("Release {} is missing installer filename metadata.", release.tag_name);
    };
    if !is_allowed_release_download_url(installer_url) {
        bail!("Refusing to download update from untrusted URL: {installer_url}");
    }

    let safe_name: String = installer_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    if safe_name.is_empty() || !safe_name.to_ascii_lowercase().ends_with(".exe") {
        bail!("Invalid installer filename: {installer_name}");
    }

    let client = reqwest::Client::builder()
        .user_agent(format!("Ternlet/{}", current_version()))
        .timeout(Duration::from_secs(180))
        .build()
        .context("failed to initialize download client")?;

    // Fetch SHA256SUMS.txt first (if published on this release) so we can verify integrity.
    let expected_sha256 = if let Some(sums_url) = release.checksums_url.as_deref() {
        if !is_allowed_release_download_url(sums_url) {
            bail!("Refusing to download checksums from untrusted URL: {sums_url}");
        }
        let sums_resp = client
            .get(sums_url)
            .send()
            .await
            .context("failed to download SHA256SUMS.txt")?;
        if !sums_resp.status().is_success() {
            bail!("Failed to download SHA256SUMS.txt (HTTP {})", sums_resp.status());
        }
        let sums_text = sums_resp.text().await.context("failed to read SHA256SUMS.txt")?;
        let Some(hash) = find_expected_sha256(&sums_text, installer_name) else {
            bail!("SHA256SUMS.txt did not contain a checksum entry for {installer_name}");
        };
        Some(hash)
    } else {
        None
    };

    let resp = client
        .get(installer_url)
        .send()
        .await
        .context("failed to download installer executable")?;
    if !resp.status().is_success() {
        bail!("Installer download failed with HTTP {}", resp.status());
    }
    let bytes = resp.bytes().await.context("failed to read installer bytes")?;
    if bytes.is_empty() || bytes.len() > MAX_INSTALLER_BYTES {
        bail!(
            "Downloaded installer has unexpected size ({} bytes)",
            bytes.len()
        );
    }

    let actual_sha256 = sha256_hex(&bytes);
    let verified = if let Some(expected) = expected_sha256 {
        if actual_sha256 != expected {
            bail!(
                "SHA-256 verification failed for {installer_name}! Expected {expected}, got {actual_sha256}."
            );
        }
        true
    } else {
        false
    };

    let dir = updates_dir();
    std::fs::create_dir_all(&dir).context("failed to create updates directory")?;
    // Clean older downloaded installers so updates/ never accumulates stale exes.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("exe") {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    let dest = dir.join(&safe_name);
    std::fs::write(&dest, &bytes).context("failed to write downloaded installer")?;
    Ok((dest, verified))
}

/// Launch a verified Inno Setup installer cleanly with `/SILENT /CLOSEAPPLICATIONS /RESTARTAPPLICATIONS`.
pub fn launch_installer(installer_path: &Path) -> Result<()> {
    if !installer_path.exists() {
        bail!("Downloaded installer no longer exists at {}", installer_path.display());
    }
    std::process::Command::new(installer_path)
        .args(["/SILENT", "/SP-", "/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS"])
        .spawn()
        .with_context(|| format!("failed to launch installer {}", installer_path.display()))?;
    Ok(())
}

/// Pure-Rust FIPS 180-4 SHA-256 hex digest (zero extra crypto dependencies).
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut hex = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{word:08x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(tag: &str) -> ReleaseInfo {
        ReleaseInfo {
            tag_name: tag.into(),
            version: tag.trim_start_matches('v').into(),
            html_url: format!("{GITHUB_RELEASES_PAGE}/tag/{tag}"),
            body: String::new(),
            published_at: None,
            prerelease: false,
            installer_name: Some("setup.exe".into()),
            installer_url: Some(format!("{ALLOWED_DOWNLOAD_PREFIX}{tag}/setup.exe")),
            checksums_url: Some(format!("{ALLOWED_DOWNLOAD_PREFIX}{tag}/SHA256SUMS.txt")),
        }
    }

    #[test]
    fn update_button_tracks_the_offer_and_requires_a_separate_install_click() {
        let mut release = offer("v2.1.0");
        let path = std::env::current_exe().unwrap();
        let ready = (release.clone(), path.clone(), true);
        let first_click = release.action(None, false);
        assert_eq!(first_click, UpdateAction::Download);
        assert_eq!(release.action(None, true), UpdateAction::Downloading);
        let after_download = release.action(Some(&ready), false);
        assert_ne!(first_click, after_download);
        assert_eq!(after_download, UpdateAction::Install { path, verified: true });

        release.installer_url = None;
        assert_eq!(release.action(Some(&ready), false), UpdateAction::ReleaseNotes);
    }

    #[test]
    fn update_button_never_offers_a_stale_missing_or_unverified_installer() {
        let release = offer("v2.1.0");
        let path = std::env::current_exe().unwrap();
        let mut different_asset = release.clone();
        different_asset.installer_url = Some(format!("{ALLOWED_DOWNLOAD_PREFIX}v2.1.0/other.exe"));
        for stale in [
            (offer("v2.0.0"), path.clone(), true),
            (different_asset, path.clone(), true),
            (release.clone(), path.join("missing.exe"), true),
            (release.clone(), path, false),
        ] {
            assert_eq!(release.action(Some(&stale), false), UpdateAction::Download);
        }
    }

    #[test]
    fn prefer_ternlet_setup_regardless_of_release_asset_order() {
        let asset = |name: &str| GhAsset {
            name: name.into(),
            browser_download_url: String::new(),
        };
        let assets = [
            asset("ternlet.exe"),
            asset("mcpbrowser-Setup-1.14.0-x64.exe"),
            asset("Ternlet-Setup-1.14.0-x64.exe"),
        ];
        assert!(installer_asset(&assets[..1]).is_none());
        assert!(installer_asset(&assets[..2]).is_none());
        assert_eq!(installer_asset(&assets).unwrap().name, assets[2].name);
    }

    #[test]
    fn semver_ordering_handles_v_prefix_and_prereleases() {
        assert!(is_newer_version("1.2.0", "v1.2.1"));
        assert!(is_newer_version("1.2.0", "v1.10.0"));
        assert!(is_newer_version("1.2.0-beta.1", "v1.2.0"));
        assert!(!is_newer_version("1.2.0", "v1.2.0"));
        assert!(!is_newer_version("1.2.0", "v1.1.9"));
        assert!(!is_newer_version("1.2.0", "v1.2.0-rc.1"));
    }

    #[test]
    fn sha256_and_checksums_parser_verify_expected_hashes() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let sums = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  Ternlet-Setup-1.3.0-x64.exe\n";
        assert_eq!(
            find_expected_sha256(sums, "Ternlet-Setup-1.3.0-x64.exe").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert!(find_expected_sha256(sums, "other.exe").is_none());
    }

    #[test]
    fn release_download_url_allowlist_blocks_untrusted_hosts() {
        assert!(is_allowed_release_download_url(
            "https://github.com/ThomasRohde/ternlet/releases/download/v1.14.0/Ternlet-Setup-1.14.0-x64.exe"
        ));
        assert!(!is_allowed_release_download_url(
            "https://github.com/ThomasRohde/mcpbrowser/releases/download/v1.14.0/setup.exe"
        ));
        assert!(!is_allowed_release_download_url(
            "https://evil.example/ThomasRohde/ternlet/releases/download/v1.3.0/setup.exe"
        ));
    }
}
