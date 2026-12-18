//! Microsoft Edge profile discovery & migration (Bookmarks, History, `v10` DPAPI cookies)
//! plus standard Netscape `cookies.txt` and JSON cookie importers.
//!
//! Edge 127+ uses Windows App-Bound Encryption (`v20`) for many cookies, which is
//! restricted by Windows `IElevationService` to `msedge.exe`. This crate never attempts
//! to bypass OS encryption: it transparently reports how many `v20` cookies were skipped
//! so `mcpbrowser` can guide the user to the bundled Manifest V3 Edge Companion Extension
//! for 100% live session transfer.

use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{Context, Result, anyhow};
use base64::Engine as _;
use chrono::{DateTime, TimeZone, Utc};
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use uuid::Uuid;
use webmcp_protocol::{CookieSameSite, CookieSpec};

mod browsers;
pub use browsers::{
    BrowserKind, BrowserProfile, FirefoxRow, discover_browser_profiles, discover_browser_profiles_in,
    firefox_rows_to_bookmarks, import_browser_bookmarks, import_firefox_bookmarks,
    parse_bookmarks_html, parse_chromium_bookmarks_json,
};
mod favicons;
pub use favicons::{
    MAX_FAVICON_BYTES, find_local_favicons, find_local_favicons_in, is_png_favicon,
    read_chromium_favicons, read_favicons_from_connection,
};

/// Number of seconds between Windows FILETIME/Chromium epoch (1601-01-01) and Unix epoch (1970-01-01).
const CHROMIUM_EPOCH_OFFSET_SECS: i64 = 11_644_473_600;

/// Discovered Microsoft Edge user profile on this Windows machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeProfile {
    pub id: String,
    pub display_name: String,
    pub user_name: Option<String>,
    pub path: PathBuf,
    pub user_data_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedBookmark {
    pub title: String,
    pub url: String,
    pub folder: Option<String>,
    /// True only for direct top-level URLs placed directly on Edge's Favorites bar.
    pub on_bar: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedHistoryEntry {
    pub url: String,
    pub title: String,
    pub visit_count: u64,
    pub last_visited: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct CookieImportReport {
    pub cookies: Vec<CookieSpec>,
    pub total_rows: usize,
    pub v10_decrypted: usize,
    pub plaintext_count: usize,
    pub v20_app_bound_skipped: usize,
    pub failed: usize,
}

/// Returns `%LOCALAPPDATA%\Microsoft\Edge\User Data` if present on Windows.
pub fn default_edge_user_data_dir() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let trimmed = local.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = PathBuf::from(trimmed)
        .join("Microsoft")
        .join("Edge")
        .join("User Data");
    path.is_dir().then_some(path)
}

/// Discover installed Microsoft Edge profiles from `Local State` (with directory fallback).
pub fn discover_edge_profiles() -> Vec<EdgeProfile> {
    let Some(user_data_dir) = default_edge_user_data_dir() else {
        return Vec::new();
    };
    discover_edge_profiles_in(&user_data_dir)
}

/// Discover Edge profiles inside a specific Edge `User Data` directory.
pub fn discover_edge_profiles_in(user_data_dir: &Path) -> Vec<EdgeProfile> {
    let mut profiles = Vec::new();
    let local_state_path = user_data_dir.join("Local State");

    if let Ok(raw) = std::fs::read_to_string(&local_state_path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(info_cache) = val
                .get("profile")
                .and_then(|p| p.get("info_cache"))
                .and_then(|c| c.as_object())
            {
                for (dir_name, meta) in info_cache {
                    let profile_path = user_data_dir.join(dir_name);
                    if !profile_path.is_dir() {
                        continue;
                    }
                    let display_name = meta
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| dir_name.clone());
                    let user_name = meta
                        .get("user_name")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    profiles.push(EdgeProfile {
                        id: dir_name.clone(),
                        display_name,
                        user_name,
                        path: profile_path,
                        user_data_dir: user_data_dir.to_path_buf(),
                    });
                }
            }
        }
    }

    if profiles.is_empty() {
        let default_dir = user_data_dir.join("Default");
        if default_dir.is_dir() {
            profiles.push(EdgeProfile {
                id: "Default".to_string(),
                display_name: "Default".to_string(),
                user_name: None,
                path: default_dir,
                user_data_dir: user_data_dir.to_path_buf(),
            });
        }
    }

    profiles.sort_by(|a, b| {
        let a_default = a.id.eq_ignore_ascii_case("Default");
        let b_default = b.id.eq_ignore_ascii_case("Default");
        b_default
            .cmp(&a_default)
            .then_with(|| a.display_name.cmp(&b.display_name))
    });
    profiles
}

/// Import bookmarks from an Edge profile's `Bookmarks` JSON file.
pub fn import_edge_bookmarks(profile_dir: &Path) -> Result<Vec<ImportedBookmark>> {
    let path = profile_dir.join("Bookmarks");
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Edge Bookmarks file not found at {}", path.display()))?;
    parse_edge_bookmarks_json(&raw)
}

/// Parse Chromium/Edge `Bookmarks` JSON text into a flat list of bookmarks preserving folder names.
/// Only direct top-level items inside `roots.bookmark_bar` are marked `on_bar = true`.
pub fn parse_edge_bookmarks_json(raw: &str) -> Result<Vec<ImportedBookmark>> {
    let root: serde_json::Value =
        serde_json::from_str(raw).context("failed to parse Edge Bookmarks JSON")?;
    let mut out = Vec::new();
    if let Some(roots) = root.get("roots").and_then(|r| r.as_object()) {
        for (root_key, node) in roots {
            let is_bar_root = root_key == "bookmark_bar";
            collect_bookmark_node(node, None, is_bar_root, 0, &mut out);
        }
    }
    Ok(out)
}

fn collect_bookmark_node(
    node: &serde_json::Value,
    folder: Option<&str>,
    is_bar_root: bool,
    depth: usize,
    out: &mut Vec<ImportedBookmark>,
) {
    let node_type = node.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let name = node
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");

    if node_type == "url" {
        if let Some(url) = node.get("url").and_then(|v| v.as_str()) {
            let trimmed = url.trim();
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                out.push(ImportedBookmark {
                    title: if name.is_empty() {
                        trimmed.to_string()
                    } else {
                        name.to_string()
                    },
                    url: trimmed.to_string(),
                    folder: folder.map(String::from),
                    // Depth 1 = direct child of `roots.bookmark_bar` (not nested inside subfolders)
                    on_bar: is_bar_root && depth == 1,
                });
            }
        }
    } else if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
        let next_folder = if name.is_empty() {
            folder
        } else {
            Some(name)
        };
        for child in children {
            collect_bookmark_node(child, next_folder, is_bar_root, depth + 1, out);
        }
    }
}

/// Convert Chromium microsecond epoch (since 1601-01-01 UTC) to `DateTime<Utc>`.
pub fn chromium_micros_to_utc(micros: i64) -> Option<DateTime<Utc>> {
    if micros <= 0 {
        return None;
    }
    let unix_secs = (micros / 1_000_000) - CHROMIUM_EPOCH_OFFSET_SECS;
    if unix_secs <= 0 || unix_secs > 4_102_444_800 {
        return None;
    }
    Utc.timestamp_opt(unix_secs, 0).single()
}

/// RAII guard that removes a temporary shadow-copy directory on drop (including error paths).
struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Copy a possibly-locked SQLite database (and optional `-wal` / `-shm`) to a temp file and open read-only.
fn open_sqlite_shadow_copy(db_path: &Path) -> Result<(Connection, TempDirGuard)> {
    if !db_path.exists() {
        return Err(anyhow!("SQLite database not found: {}", db_path.display()));
    }
    let temp_dir = std::env::temp_dir().join(format!("mcpbrowser-edge-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir)?;
    let guard = TempDirGuard(temp_dir.clone());
    let dest = temp_dir.join("db.sqlite");
    std::fs::copy(db_path, &dest).with_context(|| {
        format!(
            "failed to shadow-copy {} (Edge may hold an exclusive lock — try closing Edge or use the Edge Companion Extension)",
            db_path.display()
        )
    })?;
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{}", db_path.display(), suffix));
        if sidecar.exists() {
            let _ = std::fs::copy(&sidecar, temp_dir.join(format!("db.sqlite{suffix}")));
        }
    }
    let conn = Connection::open_with_flags(&dest, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .context("failed to open copied Edge SQLite database")?;
    Ok((conn, guard))
}

/// Import top browsing history entries from an Edge profile's `History` SQLite database.
pub fn import_edge_history(profile_dir: &Path, limit: usize) -> Result<Vec<ImportedHistoryEntry>> {
    let history_db = profile_dir.join("History");
    let (conn, _temp_guard) = open_sqlite_shadow_copy(&history_db)?;
    let mut stmt = conn.prepare(
        "SELECT url, title, visit_count, last_visit_time
         FROM urls
         WHERE url LIKE 'http://%' OR url LIKE 'https://%'
         ORDER BY last_visit_time DESC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit as i64], |row| {
        let url: String = row.get(0)?;
        let title: String = row.get::<_, Option<String>>(1)?.unwrap_or_default();
        let visit_count: i64 = row.get(2)?;
        let last_visit_micros: i64 = row.get(3)?;
        Ok((url, title, visit_count, last_visit_micros))
    })?;

    let mut out = Vec::new();
    for item in rows.flatten() {
        let (url, title, visit_count, last_visit_micros) = item;
        let last_visited = chromium_micros_to_utc(last_visit_micros).unwrap_or_else(Utc::now);
        out.push(ImportedHistoryEntry {
            title: if title.trim().is_empty() {
                url.clone()
            } else {
                title
            },
            url,
            visit_count: visit_count.max(1) as u64,
            last_visited,
        });
    }
    drop(stmt);
    drop(conn);
    Ok(out)
}

/// Decrypt a `v10`/`v11` Chromium AES-256-GCM cookie blob using the 32-byte master key.
pub fn decrypt_v10_cookie_value(master_key: &[u8], encrypted: &[u8]) -> Result<String> {
    if encrypted.len() < 3 + 12 + 16 {
        return Err(anyhow!("encrypted cookie payload too short"));
    }
    let prefix = &encrypted[..3];
    if prefix != b"v10" && prefix != b"v11" {
        return Err(anyhow!("unsupported cookie prefix"));
    }
    let cipher = Aes256Gcm::new_from_slice(master_key)
        .map_err(|_| anyhow!("invalid AES-256-GCM master key length"))?;
    let nonce = Nonce::from_slice(&encrypted[3..15]);
    let plaintext = cipher
        .decrypt(nonce, &encrypted[15..])
        .map_err(|_| anyhow!("AES-GCM decryption failed"))?;

    match String::from_utf8(plaintext.clone()) {
        Ok(s) => Ok(s),
        Err(_) if plaintext.len() >= 32 => String::from_utf8(plaintext[32..].to_vec())
            .map_err(|_| anyhow!("decrypted cookie is not valid UTF-8")),
        Err(_) => Err(anyhow!("decrypted cookie is not valid UTF-8")),
    }
}

/// Import standard `v10` DPAPI + plaintext cookies from an Edge profile.
/// Transparently counts and skips Edge 127+ `v20` App-Bound Encrypted rows.
pub fn import_edge_cookies(
    user_data_dir: &Path,
    profile_dir: &Path,
) -> Result<CookieImportReport> {
    let cookies_db = {
        let net_path = profile_dir.join("Network").join("Cookies");
        if net_path.exists() {
            net_path
        } else {
            profile_dir.join("Cookies")
        }
    };

    let master_key = load_edge_dpapi_master_key(user_data_dir).ok();
    let (conn, _temp_guard) = open_sqlite_shadow_copy(&cookies_db)?;

    let mut stmt = conn.prepare(
        "SELECT host_key, name, value, encrypted_value, path, expires_utc, is_secure, is_httponly, samesite
         FROM cookies",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Vec<u8>>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, i64>(5)?,
            row.get::<_, i64>(6)?,
            row.get::<_, i64>(7)?,
            row.get::<_, i64>(8)?,
        ))
    })?;

    let mut report = CookieImportReport::default();
    let now_unix = Utc::now().timestamp() as f64;

    for row in rows.flatten() {
        let (
            host_key,
            name,
            plain_value,
            encrypted_value,
            path,
            expires_utc,
            is_secure,
            is_httponly,
            samesite,
        ) = row;
        report.total_rows += 1;

        let expires_unix = if expires_utc <= 0 {
            None
        } else {
            let secs = (expires_utc / 1_000_000) - CHROMIUM_EPOCH_OFFSET_SECS;
            if (secs as f64) < now_unix {
                // Skip expired cookies
                continue;
            }
            Some(secs as f64)
        };

        let value = if !plain_value.is_empty() {
            report.plaintext_count += 1;
            plain_value
        } else if encrypted_value.starts_with(b"v20") {
            report.v20_app_bound_skipped += 1;
            continue;
        } else if encrypted_value.starts_with(b"v10") || encrypted_value.starts_with(b"v11") {
            if let Some(key) = master_key.as_deref() {
                match decrypt_v10_cookie_value(key, &encrypted_value) {
                    Ok(v) => {
                        report.v10_decrypted += 1;
                        v
                    }
                    Err(_) => {
                        report.failed += 1;
                        continue;
                    }
                }
            } else {
                report.failed += 1;
                continue;
            }
        } else {
            report.failed += 1;
            continue;
        };

        let same_site = match samesite {
            0 => CookieSameSite::None,
            2 => CookieSameSite::Strict,
            _ => CookieSameSite::Lax,
        };

        report.cookies.push(CookieSpec {
            name,
            value,
            domain: host_key,
            path: if path.is_empty() {
                "/".to_string()
            } else {
                path
            },
            expires_unix,
            is_http_only: is_httponly != 0,
            is_secure: is_secure != 0,
            same_site,
        });
    }

    drop(stmt);
    drop(conn);
    Ok(report)
}

#[cfg(windows)]
fn load_edge_dpapi_master_key(user_data_dir: &Path) -> Result<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptUnprotectData};

    let local_state_path = user_data_dir.join("Local State");
    let raw = std::fs::read_to_string(&local_state_path)
        .with_context(|| format!("failed to read {}", local_state_path.display()))?;
    let val: serde_json::Value = serde_json::from_str(&raw)?;
    let b64 = val
        .get("os_crypt")
        .and_then(|o| o.get("encrypted_key"))
        .and_then(|k| k.as_str())
        .ok_or_else(|| anyhow!("os_crypt.encrypted_key not found in Edge Local State"))?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .context("invalid base64 in os_crypt.encrypted_key")?;
    let dpapi_blob = decoded
        .strip_prefix(b"DPAPI")
        .ok_or_else(|| anyhow!("encrypted_key missing DPAPI prefix"))?;

    let mut in_buf = dpapi_blob.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: in_buf.len() as u32,
        pbData: in_buf.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();

    unsafe {
        CryptUnprotectData(&in_blob, None, None, None, None, 0, &mut out_blob)
            .context("CryptUnprotectData failed for Edge DPAPI master key")?;
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let key = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData as *mut std::ffi::c_void)));
        Ok(key)
    }
}

#[cfg(not(windows))]
fn load_edge_dpapi_master_key(_user_data_dir: &Path) -> Result<Vec<u8>> {
    Err(anyhow!("Windows DPAPI is only available on Windows"))
}

/// Parse Netscape `cookies.txt` format (including `#HttpOnly_` prefixed rows).
pub fn parse_netscape_cookies(text: &str) -> Vec<CookieSpec> {
    let mut out = Vec::new();
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (is_http_only, line) = if let Some(rest) = trimmed.strip_prefix("#HttpOnly_") {
            (true, rest)
        } else if trimmed.starts_with('#') {
            continue;
        } else {
            (false, trimmed)
        };

        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 7 {
            continue;
        }
        let domain = cols[0].trim().to_string();
        let path = cols[2].trim().to_string();
        let is_secure = cols[3].trim().eq_ignore_ascii_case("TRUE");
        let expires = cols[4].trim().parse::<f64>().ok().filter(|&v| v > 0.0);
        let name = cols[5].trim().to_string();
        let value = cols[6].to_string();
        if domain.is_empty() || name.is_empty() {
            continue;
        }
        out.push(CookieSpec {
            name,
            value,
            domain,
            path: if path.is_empty() { "/".into() } else { path },
            expires_unix: expires,
            is_http_only,
            is_secure,
            same_site: CookieSameSite::Lax,
        });
    }
    out
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawJsonCookie {
    name: String,
    value: String,
    domain: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default, alias = "expirationDate", alias = "expires")]
    expires_unix: Option<f64>,
    #[serde(default, alias = "httpOnly")]
    is_http_only: bool,
    #[serde(default, alias = "secure")]
    is_secure: bool,
    #[serde(default)]
    same_site: Option<String>,
}

/// Parse cookies exported as JSON (from `chrome.cookies.getAll`, Cookie-Editor, or EditThisCookie).
pub fn parse_json_cookies(text: &str) -> Result<Vec<CookieSpec>> {
    let trimmed = text.trim();
    let raw_list: Vec<RawJsonCookie> = if trimmed.starts_with('[') {
        serde_json::from_str(trimmed).context("invalid JSON cookie array")?
    } else {
        let val: serde_json::Value =
            serde_json::from_str(trimmed).context("invalid JSON cookie object")?;
        if let Some(arr) = val.get("cookies") {
            serde_json::from_value(arr.clone()).context("invalid 'cookies' array in JSON")?
        } else {
            return Err(anyhow!("expected a JSON array or object with a 'cookies' field"));
        }
    };

    Ok(raw_list
        .into_iter()
        .filter(|c| !c.name.is_empty() && !c.domain.is_empty())
        .map(|c| {
            let same_site = match c.same_site.as_deref().map(str::to_ascii_lowercase).as_deref() {
                Some("none") | Some("no_restriction") => CookieSameSite::None,
                Some("strict") => CookieSameSite::Strict,
                _ => CookieSameSite::Lax,
            };
            CookieSpec {
                name: c.name,
                value: c.value,
                domain: c.domain,
                path: c
                    .path
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| "/".to_string()),
                expires_unix: c.expires_unix.filter(|&v| v > 0.0),
                is_http_only: c.is_http_only,
                is_secure: c.is_secure,
                same_site,
            }
        })
        .collect())
}

/// Auto-detect and parse either JSON cookies or Netscape `cookies.txt` text.
pub fn parse_cookies_auto(text: &str) -> Result<Vec<CookieSpec>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        parse_json_cookies(trimmed)
    } else {
        let parsed = parse_netscape_cookies(trimmed);
        if parsed.is_empty() {
            Err(anyhow!(
                "No valid cookies found (expected JSON cookie array or Netscape cookies.txt format)"
            ))
        } else {
            Ok(parsed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_edge_bookmarks_recursively_with_folders() {
        let sample = r#"{
            "roots": {
                "bookmark_bar": {
                    "type": "folder",
                    "name": "Favorites bar",
                    "children": [
                        { "type": "url", "name": "GitHub", "url": "https://github.com" },
                        {
                            "type": "folder",
                            "name": "Dev",
                            "children": [
                                { "type": "url", "name": "Rust", "url": "https://www.rust-lang.org" }
                            ]
                        }
                    ]
                }
            }
        }"#;
        let bms = parse_edge_bookmarks_json(sample).unwrap();
        assert_eq!(bms.len(), 2);
        assert_eq!(bms[0].title, "GitHub");
        assert_eq!(bms[0].folder.as_deref(), Some("Favorites bar"));
        assert!(bms[0].on_bar);
        assert_eq!(bms[1].title, "Rust");
        assert_eq!(bms[1].folder.as_deref(), Some("Dev"));
        assert!(!bms[1].on_bar);
    }

    #[test]
    fn parses_netscape_and_json_cookies() {
        let netscape = "\
# Netscape HTTP Cookie File
.github.com\tTRUE\t/\tTRUE\t1893456000\tlogged_in\tyes
#HttpOnly_.example.com\tTRUE\t/app\tTRUE\t0\tsid\tabc123
";
        let cookies = parse_cookies_auto(netscape).unwrap();
        assert_eq!(cookies.len(), 2);
        assert_eq!(cookies[0].domain, ".github.com");
        assert!(cookies[0].is_secure);
        assert!(!cookies[0].is_http_only);
        assert!(cookies[1].is_http_only);
        assert_eq!(cookies[1].path, "/app");
        assert_eq!(cookies[1].expires_unix, None);

        let json = r#"[
            {"name":"session","value":"xyz","domain":".github.com","path":"/","httpOnly":true,"secure":true,"sameSite":"no_restriction","expirationDate":1893456000}
        ]"#;
        let jcookies = parse_cookies_auto(json).unwrap();
        assert_eq!(jcookies.len(), 1);
        assert_eq!(jcookies[0].same_site, CookieSameSite::None);
        assert!(jcookies[0].is_http_only);
    }

    #[test]
    fn decrypts_v10_aes_gcm_cookie_payload() {
        let key = [0x42u8; 32];
        let nonce_bytes = [0x11u8; 12];
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), b"secret-session-token".as_ref())
            .unwrap();
        let mut blob = Vec::new();
        blob.extend_from_slice(b"v10");
        blob.extend_from_slice(&nonce_bytes);
        blob.extend_from_slice(&ct);

        let decrypted = decrypt_v10_cookie_value(&key, &blob).unwrap();
        assert_eq!(decrypted, "secret-session-token");
    }

    #[test]
    fn converts_chromium_microseconds_to_utc() {
        // 2025-01-01T00:00:00Z -> unix 1735689600 -> chromium micros (1735689600 + 11644473600) * 1_000_000
        let micros = (1_735_689_600i64 + CHROMIUM_EPOCH_OFFSET_SECS) * 1_000_000;
        let dt = chromium_micros_to_utc(micros).unwrap();
        assert_eq!(dt.to_rfc3339(), "2025-01-01T00:00:00+00:00");
    }
}
