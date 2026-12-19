//! Favicons for favorites, keyed by host and optional non-default port.
//!
//! Icons come from two places: the WebView2 `FaviconChanged` event while the user
//! browses, and the `Favicons` databases of other Chromium-based browsers on this PC
//! (for imported favorites that were never opened here). Only icons of hosts that
//! have a favorite are written to disk, under `<profile>\favicons\<host>.png`; icons
//! of other hosts stay in memory for this session, so a page that gets a favorite
//! later can still show its icon.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;

use crate::favorites::host_of;
use crate::settings::Bookmark;

pub struct FaviconCache {
    dir: PathBuf,
    /// Icons on disk (hosts with a favorite, now or earlier).
    saved: HashMap<String, Vec<u8>>,
    /// Icons seen this session that are not on disk.
    session: HashMap<String, Vec<u8>>,
    images: HashMap<String, Arc<gpui_kit::Image>>,
    /// Hosts already looked up in other browsers this session.
    looked_up: HashSet<String>,
}

/// File name for a host's icon. Hosts are ASCII (IDNs come as punycode); anything
/// else is replaced so a host can never name a path outside the folder.
fn file_name(host: &str) -> String {
    let safe: String = host
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '@') {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let safe = safe.trim_matches('.');
    format!("{safe}.png")
}

fn to_image(png: &[u8]) -> Arc<gpui_kit::Image> {
    Arc::new(gpui_kit::Image::from_bytes(
        gpui_kit::ImageFormat::Png,
        png.to_vec(),
    ))
}

/// Host key for a page URL, or `None` for pages that should not get an icon.
pub fn host_key(url: &str) -> Option<String> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let host = host_of(url);
    // IPv6 literals (`[::1]`) are not split correctly by `host_of`; they get no icon.
    if host.is_empty() || host.starts_with('[') {
        return None;
    }
    // Non-default ports commonly host unrelated apps, including Ternlet's own
    // loopback pages. Keep the existing disk keys for ordinary web favorites.
    let authority = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    if let Some((_, port)) = authority.rsplit_once(':') {
        let port = port.parse::<u16>().ok()?;
        let default = if scheme.eq_ignore_ascii_case("https") { 443 } else { 80 };
        if port != default {
            return Some(format!("{host}@{port}"));
        }
    }
    Some(host)
}

/// Hosts of the given favorites, without repeats.
pub fn bookmark_hosts(bookmarks: &[Bookmark]) -> Vec<String> {
    let mut seen = HashSet::new();
    bookmarks
        .iter()
        .filter_map(|b| host_key(&b.url))
        .filter(|h| seen.insert(h.clone()))
        .collect()
}

impl FaviconCache {
    /// Load the icons saved in `dir`. A missing folder gives an empty cache.
    pub fn load(dir: PathBuf) -> Self {
        let mut saved = HashMap::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("png") {
                    continue;
                }
                let Some(host) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if let Ok(bytes) = std::fs::read(&path)
                    && edge_import::is_png_favicon(&bytes)
                {
                    saved.insert(host.to_string(), bytes);
                }
            }
        }
        let images = saved
            .iter()
            .map(|(host, png)| (host.clone(), to_image(png)))
            .collect();
        Self {
            dir,
            saved,
            session: HashMap::new(),
            images,
            looked_up: HashSet::new(),
        }
    }

    /// The icon to draw for a favorite URL.
    pub fn image_for_url(&self, url: &str) -> Option<Arc<gpui_kit::Image>> {
        self.images.get(&host_key(url)?).cloned()
    }

    fn png(&self, host: &str) -> Option<&Vec<u8>> {
        self.saved.get(host).or_else(|| self.session.get(host))
    }

    /// `data:` URLs for the hosts that have an icon, for the Favorites page.
    pub fn data_urls(&self, hosts: &[String]) -> serde_json::Map<String, serde_json::Value> {
        let engine = base64::engine::general_purpose::STANDARD;
        hosts
            .iter()
            .filter_map(|h| {
                let png = self.png(h)?;
                Some((
                    h.clone(),
                    serde_json::Value::String(format!(
                        "data:image/png;base64,{}",
                        engine.encode(png)
                    )),
                ))
            })
            .collect()
    }

    fn write(&mut self, host: &str, png: Vec<u8>) {
        if self.saved.get(host) == Some(&png) {
            return;
        }
        let _ = std::fs::create_dir_all(&self.dir);
        if let Err(err) = std::fs::write(self.dir.join(file_name(host)), &png) {
            tracing::debug!("Could not save favicon for {host}: {err}");
        }
        self.session.remove(host);
        self.saved.insert(host.to_string(), png);
    }

    /// Record an icon a page showed. It is saved to disk when `keep` is true (the
    /// host has a favorite). Returns true when the icon for this host changed.
    pub fn record(&mut self, host: &str, png: Vec<u8>, keep: bool) -> bool {
        if host.is_empty() || !edge_import::is_png_favicon(&png) {
            return false;
        }
        if self.png(host) == Some(&png) {
            if keep && !self.saved.contains_key(host) {
                self.write(host, png);
            }
            return false;
        }
        self.images.insert(host.to_string(), to_image(&png));
        if keep {
            self.write(host, png);
        } else {
            self.session.insert(host.to_string(), png);
        }
        true
    }

    /// Save session icons of hosts that now have a favorite.
    pub fn keep_hosts(&mut self, hosts: &[String]) {
        for host in hosts {
            if let Some(png) = self.session.remove(host) {
                self.write(host, png);
            }
        }
    }

    /// Hosts with no icon that were not looked up in other browsers yet. They are
    /// marked as looked up, so each host is looked up at most once per session.
    pub fn take_hosts_to_look_up(&mut self, hosts: &[String]) -> Vec<String> {
        let wanted: Vec<String> = hosts
            .iter()
            .filter(|h| !h.contains('@') && self.png(h).is_none() && !self.looked_up.contains(*h))
            .cloned()
            .collect();
        self.looked_up.extend(wanted.iter().cloned());
        wanted
    }

    /// Store icons found in other browsers. Icons the user's own browsing gave are
    /// kept. Returns true when anything was added.
    pub fn add_found(&mut self, found: HashMap<String, Vec<u8>>) -> bool {
        let mut added = false;
        for (host, png) in found {
            if self.png(&host).is_some() || !edge_import::is_png_favicon(&png) {
                continue;
            }
            self.images.insert(host.clone(), to_image(&png));
            self.write(&host, png);
            added = true;
        }
        added
    }

    #[cfg(test)]
    fn dir(&self) -> &Path {
        &self.dir
    }
}

/// Folder for a profile's favicons.
pub fn favicons_dir(profile_dir: &Path) -> PathBuf {
    profile_dir.join("favicons")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(tag: u8) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
        v.push(tag);
        v
    }

    fn temp_cache() -> FaviconCache {
        let dir =
            std::env::temp_dir().join(format!("Ternlet-favicons-{}", uuid::Uuid::new_v4()));
        FaviconCache::load(dir)
    }

    #[test]
    fn host_keys_and_file_names() {
        assert_eq!(
            host_key("https://www.GitHub.com/x").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            host_key("http://localhost:8080/").as_deref(),
            Some("localhost@8080")
        );
        assert_eq!(host_key("file:///C:/x.html"), None);
        assert_eq!(host_key("ternlet://favorites"), None);
        assert_eq!(host_key("http://[2001:db8::1]:8080/"), None);
        assert_eq!(file_name("docs.rs"), "docs.rs.png");
        assert_eq!(file_name("..\\..\\evil"), "_.._evil.png");
    }

    #[test]
    fn another_loopback_service_cannot_replace_the_browsers_icon() {
        let mut cache = temp_cache();
        let local = "http://127.0.0.1:5000/";
        let other = "http://127.0.0.1:5010/favorites";
        assert_eq!(
            host_key("https://www.GitHub.com:443/a"),
            host_key("https://github.com")
        );
        let key = host_key(local).unwrap();
        assert!(cache.take_hosts_to_look_up(&[key.clone()]).is_empty());
        assert!(cache.record(&key, png(2), true));
        let reloaded = FaviconCache::load(cache.dir().to_path_buf());
        assert!(reloaded.image_for_url(local).is_some());
        assert!(reloaded.image_for_url(other).is_none());
        let _ = std::fs::remove_dir_all(cache.dir());
    }

    #[test]
    fn keeps_only_favorite_hosts_on_disk_and_reloads() {
        let mut cache = temp_cache();
        assert!(cache.record("github.com", png(1), true));
        assert!(cache.record("news.example", png(2), false));
        assert!(!cache.record("github.com", png(1), true));
        assert!(!cache.record("bad.example", b"<svg/>".to_vec(), true));
        assert!(cache.image_for_url("https://news.example/a").is_some());
        assert_eq!(
            cache
                .data_urls(&["news.example".into(), "none.example".into()])
                .len(),
            1
        );

        let reloaded = FaviconCache::load(cache.dir().to_path_buf());
        assert!(reloaded.image_for_url("https://github.com/").is_some());
        assert!(reloaded.image_for_url("https://news.example/").is_none());

        cache.keep_hosts(&["news.example".into()]);
        let reloaded = FaviconCache::load(cache.dir().to_path_buf());
        assert!(reloaded.image_for_url("https://news.example/").is_some());
        let _ = std::fs::remove_dir_all(cache.dir());
    }

    #[test]
    fn looks_up_each_missing_host_once_and_keeps_own_icons() {
        let mut cache = temp_cache();
        cache.record("a.example", png(1), true);
        let hosts = vec!["a.example".to_string(), "b.example".to_string()];
        assert_eq!(
            cache.take_hosts_to_look_up(&hosts),
            vec!["b.example".to_string()]
        );
        assert!(cache.take_hosts_to_look_up(&hosts).is_empty());

        let found = HashMap::from([
            ("a.example".to_string(), png(9)),
            ("b.example".to_string(), png(2)),
        ]);
        assert!(cache.add_found(found));
        assert_eq!(cache.png("a.example"), Some(&png(1)));
        assert_eq!(cache.png("b.example"), Some(&png(2)));
        let _ = std::fs::remove_dir_all(cache.dir());
    }
}
