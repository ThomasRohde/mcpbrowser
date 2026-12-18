//! Favicons from the local `Favicons` SQLite database of Chromium-based browsers
//! (Edge, Chrome, Brave, ...). Used to show icons for imported favorites before the
//! user has visited them in mcpbrowser.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use rusqlite::Connection;

use crate::browsers::{BrowserProfile, discover_browser_profiles};
use crate::open_sqlite_shadow_copy;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Largest favicon we keep, in bytes. Real favicons are a few KB.
pub const MAX_FAVICON_BYTES: usize = 64 * 1024;

/// True if `bytes` is a PNG image of a sane size.
pub fn is_png_favicon(bytes: &[u8]) -> bool {
    bytes.starts_with(PNG_SIGNATURE) && bytes.len() <= MAX_FAVICON_BYTES
}

/// The URL prefixes under which Chromium may have stored pages of `host`.
/// `host` has no `www.` prefix (see the app's `favorites::host_of`).
fn page_prefixes(host: &str) -> Vec<String> {
    let mut out = Vec::with_capacity(6);
    for scheme in ["https", "http"] {
        out.push(format!("{scheme}://{host}/"));
        out.push(format!("{scheme}://www.{host}/"));
    }
    // Pages on a non-default port (for example `http://localhost:8080/`). The `:`
    // keeps the match on the host boundary.
    for scheme in ["https", "http"] {
        out.push(format!("{scheme}://{host}:"));
    }
    out
}

/// Pick the best bitmap from `(width, png)` candidates: the largest one up to 32 px,
/// otherwise the smallest larger one.
fn pick_bitmap(mut candidates: Vec<(i64, Vec<u8>)>) -> Option<Vec<u8>> {
    candidates.retain(|(_, png)| is_png_favicon(png));
    let best_small = candidates
        .iter()
        .filter(|(w, _)| *w <= 32)
        .max_by_key(|(w, _)| *w)
        .map(|(_, png)| png.clone());
    best_small.or_else(|| {
        candidates
            .into_iter()
            .min_by_key(|(w, _)| *w)
            .map(|(_, png)| png)
    })
}

/// Read one PNG favicon per host from an open Chromium `Favicons` database.
pub fn read_favicons_from_connection(
    conn: &Connection,
    hosts: &[String],
) -> Result<HashMap<String, Vec<u8>>> {
    // `page_url` is indexed, so a range scan per prefix stays fast on large databases.
    let mut stmt = conn.prepare(
        "SELECT fb.width, fb.image_data
         FROM icon_mapping im
         JOIN favicon_bitmaps fb ON fb.icon_id = im.icon_id
         WHERE im.page_url >= ?1 AND im.page_url < ?2 AND fb.image_data IS NOT NULL
         LIMIT 64",
    )?;
    let mut out = HashMap::new();
    for host in hosts {
        if host.is_empty() {
            continue;
        }
        let mut candidates: Vec<(i64, Vec<u8>)> = Vec::new();
        for prefix in page_prefixes(host) {
            // Every string that starts with `prefix` sorts before `prefix` + U+10FFFF.
            let upper = format!("{prefix}\u{10FFFF}");
            let rows = stmt.query_map([&prefix, &upper], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?))
            })?;
            candidates.extend(rows.flatten());
            if !candidates.is_empty() {
                break;
            }
        }
        if let Some(png) = pick_bitmap(candidates) {
            out.insert(host.clone(), png);
        }
    }
    Ok(out)
}

/// Read favicons for `hosts` from one Chromium-based browser profile.
pub fn read_chromium_favicons(
    profile_dir: &Path,
    hosts: &[String],
) -> Result<HashMap<String, Vec<u8>>> {
    let (conn, _guard) = open_sqlite_shadow_copy(&profile_dir.join("Favicons"))?;
    read_favicons_from_connection(&conn, hosts)
}

/// Look up favicons for `hosts` in every Chromium-based browser profile on this PC.
/// Profiles that fail to read are skipped. Returns PNG bytes per host.
pub fn find_local_favicons(hosts: &[String]) -> HashMap<String, Vec<u8>> {
    find_local_favicons_in(&discover_browser_profiles(), hosts)
}

/// Same as [`find_local_favicons`], over the given profiles.
pub fn find_local_favicons_in(
    profiles: &[BrowserProfile],
    hosts: &[String],
) -> HashMap<String, Vec<u8>> {
    let mut found: HashMap<String, Vec<u8>> = HashMap::new();
    let mut seen_dirs = HashSet::new();
    for profile in profiles {
        if profile.browser.is_firefox_family() || !seen_dirs.insert(profile.path.clone()) {
            continue;
        }
        let missing: Vec<String> = hosts
            .iter()
            .filter(|h| !found.contains_key(*h))
            .cloned()
            .collect();
        if missing.is_empty() {
            break;
        }
        if let Ok(icons) = read_chromium_favicons(&profile.path, &missing) {
            found.extend(icons);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(tag: u8) -> Vec<u8> {
        let mut v = PNG_SIGNATURE.to_vec();
        v.push(tag);
        v
    }

    fn favicons_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE icon_mapping (id INTEGER PRIMARY KEY, page_url LONGVARCHAR NOT NULL, icon_id INTEGER);
             CREATE INDEX icon_mapping_page_url_idx ON icon_mapping(page_url);
             CREATE TABLE favicon_bitmaps (id INTEGER PRIMARY KEY, icon_id INTEGER NOT NULL,
               last_updated INTEGER DEFAULT 0, image_data BLOB, width INTEGER DEFAULT 0, height INTEGER DEFAULT 0);",
        )
        .unwrap();
        conn
    }

    fn add(conn: &Connection, page: &str, icon: i64, width: i64, data: &[u8]) {
        conn.execute(
            "INSERT INTO icon_mapping (page_url, icon_id) VALUES (?1, ?2)",
            rusqlite::params![page, icon],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO favicon_bitmaps (icon_id, image_data, width, height) VALUES (?1, ?2, ?3, ?3)",
            rusqlite::params![icon, data, width],
        )
        .unwrap();
    }

    #[test]
    fn reads_best_favicon_per_host() {
        let conn = favicons_db();
        add(&conn, "https://www.github.com/rust-lang", 1, 16, &png(1));
        add(&conn, "https://github.com/", 2, 32, &png(2));
        add(&conn, "https://github.com/x", 3, 64, &png(3));
        add(&conn, "https://docs.rs/serde", 4, 96, &png(4));
        add(&conn, "https://docs.rs/tokio", 5, 48, &png(5));
        add(&conn, "http://plain.example/", 6, 16, b"GIF89a");
        add(&conn, "https://github.community/", 7, 16, &png(7));
        add(&conn, "http://localhost:8080/app", 8, 16, &png(8));
        add(&conn, "http://localhost.example/", 9, 16, &png(9));

        let hosts = vec![
            "github.com".to_string(),
            "docs.rs".to_string(),
            "plain.example".to_string(),
            "missing.example".to_string(),
            "localhost".to_string(),
        ];
        let icons = read_favicons_from_connection(&conn, &hosts).unwrap();
        // https://github.com/ matches first; 32 px wins over 64 px.
        assert_eq!(icons.get("github.com"), Some(&png(2)));
        // Nothing at or under 32 px: the smallest larger one.
        assert_eq!(icons.get("docs.rs"), Some(&png(5)));
        // Not a PNG.
        assert!(!icons.contains_key("plain.example"));
        assert!(!icons.contains_key("missing.example"));
        // A non-default port matches; another host with the same start does not.
        assert_eq!(icons.get("localhost"), Some(&png(8)));
    }

    #[test]
    fn png_check_rejects_other_formats_and_huge_files() {
        assert!(is_png_favicon(&png(0)));
        assert!(!is_png_favicon(b"<svg/>"));
        let mut big = png(0);
        big.resize(MAX_FAVICON_BYTES + 1, 0);
        assert!(!is_png_favicon(&big));
    }
}
