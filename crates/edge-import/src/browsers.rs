//! Favorites (bookmarks) import from other browsers on this PC: Chromium-based browsers
//! (Edge, Chrome, Brave, Vivaldi, Opera, Chromium) read their `Bookmarks` JSON file,
//! Firefox-based browsers read `places.sqlite` through a shadow copy, and any browser's
//! exported bookmarks HTML file (Netscape format) can be parsed too.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::{ImportedBookmark, discover_edge_profiles_in, open_sqlite_shadow_copy};

/// A browser family that `mcpbrowser` can import favorites from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrowserKind {
    Edge,
    Chrome,
    Brave,
    Vivaldi,
    Opera,
    OperaGx,
    Chromium,
    Firefox,
    LibreWolf,
    Waterfox,
}

impl BrowserKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Edge => "Microsoft Edge",
            Self::Chrome => "Google Chrome",
            Self::Brave => "Brave",
            Self::Vivaldi => "Vivaldi",
            Self::Opera => "Opera",
            Self::OperaGx => "Opera GX",
            Self::Chromium => "Chromium",
            Self::Firefox => "Firefox",
            Self::LibreWolf => "LibreWolf",
            Self::Waterfox => "Waterfox",
        }
    }

    /// Short stable key, used in source ids.
    pub fn key(self) -> &'static str {
        match self {
            Self::Edge => "edge",
            Self::Chrome => "chrome",
            Self::Brave => "brave",
            Self::Vivaldi => "vivaldi",
            Self::Opera => "opera",
            Self::OperaGx => "opera-gx",
            Self::Chromium => "chromium",
            Self::Firefox => "firefox",
            Self::LibreWolf => "librewolf",
            Self::Waterfox => "waterfox",
        }
    }

    pub fn is_firefox_family(self) -> bool {
        matches!(self, Self::Firefox | Self::LibreWolf | Self::Waterfox)
    }
}

/// One browser profile that holds favorites.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserProfile {
    pub browser: BrowserKind,
    /// Profile folder name, for example `Default` or `abcd1234.default-release`.
    pub profile_id: String,
    pub display_name: String,
    /// The profile folder (holds `Bookmarks` or `places.sqlite`).
    pub path: PathBuf,
}

impl BrowserProfile {
    /// Stable id for this source, for example `chrome:Default`.
    pub fn source_id(&self) -> String {
        format!("{}:{}", self.browser.key(), self.profile_id)
    }

    /// Label for the user, for example `Google Chrome (Work)`.
    pub fn label(&self) -> String {
        format!("{} ({})", self.browser.label(), self.display_name)
    }
}

/// Chromium-based browsers with a `User Data` folder under `%LOCALAPPDATA%`.
const CHROMIUM_USER_DATA: &[(BrowserKind, &[&str])] = &[
    (BrowserKind::Edge, &["Microsoft", "Edge", "User Data"]),
    (BrowserKind::Chrome, &["Google", "Chrome", "User Data"]),
    (
        BrowserKind::Brave,
        &["BraveSoftware", "Brave-Browser", "User Data"],
    ),
    (BrowserKind::Vivaldi, &["Vivaldi", "User Data"]),
    (BrowserKind::Chromium, &["Chromium", "User Data"]),
];

/// Opera keeps its profile directly under `%APPDATA%\Opera Software\<name>`.
const OPERA_DIRS: &[(BrowserKind, &str)] = &[
    (BrowserKind::Opera, "Opera Stable"),
    (BrowserKind::OperaGx, "Opera GX Stable"),
];

/// Firefox-based browsers with a `profiles.ini` under `%APPDATA%`.
const FIREFOX_DIRS: &[(BrowserKind, &[&str])] = &[
    (BrowserKind::Firefox, &["Mozilla", "Firefox"]),
    (BrowserKind::LibreWolf, &["librewolf"]),
    (BrowserKind::Waterfox, &["Waterfox"]),
];

fn env_dir(name: &str) -> Option<PathBuf> {
    let v = std::env::var(name).ok()?;
    let t = v.trim();
    (!t.is_empty()).then(|| PathBuf::from(t))
}

/// Find every browser profile on this PC that has favorites to import.
pub fn discover_browser_profiles() -> Vec<BrowserProfile> {
    discover_browser_profiles_in(
        env_dir("LOCALAPPDATA").as_deref(),
        env_dir("APPDATA").as_deref(),
    )
}

/// Same as [`discover_browser_profiles`], with explicit `%LOCALAPPDATA%` and `%APPDATA%`.
pub fn discover_browser_profiles_in(
    local_app_data: Option<&Path>,
    roaming_app_data: Option<&Path>,
) -> Vec<BrowserProfile> {
    let mut out = Vec::new();
    if let Some(local) = local_app_data {
        for (kind, parts) in CHROMIUM_USER_DATA {
            let user_data = parts.iter().fold(local.to_path_buf(), |p, s| p.join(s));
            if !user_data.is_dir() {
                continue;
            }
            for p in discover_edge_profiles_in(&user_data) {
                if p.path.join("Bookmarks").is_file() {
                    out.push(BrowserProfile {
                        browser: *kind,
                        profile_id: p.id,
                        display_name: p.display_name,
                        path: p.path,
                    });
                }
            }
        }
    }
    if let Some(roaming) = roaming_app_data {
        for (kind, dir) in OPERA_DIRS {
            let root = roaming.join("Opera Software").join(dir);
            for (id, path) in [("Default", root.clone()), ("Default", root.join("Default"))] {
                if path.join("Bookmarks").is_file() {
                    out.push(BrowserProfile {
                        browser: *kind,
                        profile_id: id.to_string(),
                        display_name: id.to_string(),
                        path,
                    });
                    break;
                }
            }
        }
        for (kind, parts) in FIREFOX_DIRS {
            let base = parts.iter().fold(roaming.to_path_buf(), |p, s| p.join(s));
            out.extend(discover_firefox_profiles_in(*kind, &base));
        }
    }
    out
}

/// Read `profiles.ini` in a Firefox-family app folder and list profiles with `places.sqlite`.
fn discover_firefox_profiles_in(kind: BrowserKind, base: &Path) -> Vec<BrowserProfile> {
    let Ok(ini) = std::fs::read_to_string(base.join("profiles.ini")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for section in parse_ini_sections(&ini) {
        if !section.name.starts_with("Profile") {
            continue;
        }
        let Some(rel) = section.values.get("Path") else {
            continue;
        };
        let is_relative = section
            .values
            .get("IsRelative")
            .is_none_or(|v| v.trim() == "1");
        let path = if is_relative {
            rel.split(['/', '\\'])
                .filter(|s| !s.is_empty())
                .fold(base.to_path_buf(), |p, s| p.join(s))
        } else {
            PathBuf::from(rel)
        };
        if !path.join("places.sqlite").is_file() {
            continue;
        }
        let profile_id = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| rel.clone());
        let display_name = section
            .values
            .get("Name")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| profile_id.clone());
        out.push(BrowserProfile {
            browser: kind,
            profile_id,
            display_name,
            path,
        });
    }
    out.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    out
}

struct IniSection {
    name: String,
    values: HashMap<String, String>,
}

fn parse_ini_sections(text: &str) -> Vec<IniSection> {
    let mut out: Vec<IniSection> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.push(IniSection {
                name: name.trim().to_string(),
                values: HashMap::new(),
            });
        } else if let (Some(section), Some((k, v))) = (out.last_mut(), line.split_once('=')) {
            section
                .values
                .insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    out
}

/// Read all favorites from one browser profile.
pub fn import_browser_bookmarks(profile: &BrowserProfile) -> Result<Vec<ImportedBookmark>> {
    if profile.browser.is_firefox_family() {
        import_firefox_bookmarks(&profile.path)
    } else {
        let path = profile.path.join("Bookmarks");
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("Bookmarks file not found at {}", path.display()))?;
        parse_chromium_bookmarks_json(&raw)
    }
}

/// Parse a Chromium `Bookmarks` JSON file. Favorites directly on the bookmarks bar get
/// `on_bar` and no folder; other items keep the name of the folder that holds them.
pub fn parse_chromium_bookmarks_json(raw: &str) -> Result<Vec<ImportedBookmark>> {
    let mut out = crate::parse_edge_bookmarks_json(raw)?;
    for b in out.iter_mut().filter(|b| b.on_bar) {
        b.folder = None;
    }
    Ok(out)
}

fn is_web_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Read bookmarks from a Firefox profile's `places.sqlite` (copied first, as Firefox
/// keeps it locked while it runs).
pub fn import_firefox_bookmarks(profile_dir: &Path) -> Result<Vec<ImportedBookmark>> {
    let (conn, _guard) = open_sqlite_shadow_copy(&profile_dir.join("places.sqlite"))?;
    let mut stmt = conn.prepare(
        "SELECT b.id, b.parent, b.type, b.title, b.guid, p.url
         FROM moz_bookmarks b LEFT JOIN moz_places p ON b.fk = p.id
         ORDER BY b.parent, b.position",
    )?;
    let rows: Vec<FirefoxRow> = stmt
        .query_map([], |r| {
            Ok(FirefoxRow {
                id: r.get(0)?,
                parent: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                kind: r.get(2)?,
                title: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                guid: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                url: r.get(5)?,
            })
        })?
        .flatten()
        .collect();
    Ok(firefox_rows_to_bookmarks(&rows))
}

/// One row of `moz_bookmarks` joined with `moz_places.url`.
#[derive(Debug, Clone)]
pub struct FirefoxRow {
    pub id: i64,
    pub parent: i64,
    /// 1 = bookmark, 2 = folder, 3 = separator.
    pub kind: i64,
    pub title: String,
    pub guid: String,
    pub url: Option<String>,
}

const FIREFOX_TOOLBAR_GUID: &str = "toolbar_____";
const FIREFOX_TAGS_GUID: &str = "tags________";
const FIREFOX_ROOT_GUID: &str = "root________";

fn firefox_root_name(guid: &str) -> Option<&'static str> {
    Some(match guid {
        "menu________" => "Bookmarks Menu",
        "unfiled_____" => "Other Bookmarks",
        "mobile______" => "Mobile Bookmarks",
        FIREFOX_TOOLBAR_GUID => "Bookmarks Toolbar",
        _ => return None,
    })
}

/// Turn Firefox bookmark rows into favorites. Tags and separators are skipped; items
/// directly on the toolbar get `on_bar`; others keep their nearest folder name.
pub fn firefox_rows_to_bookmarks(rows: &[FirefoxRow]) -> Vec<ImportedBookmark> {
    let by_id: HashMap<i64, &FirefoxRow> = rows.iter().map(|r| (r.id, r)).collect();
    let mut out = Vec::new();
    for row in rows.iter().filter(|r| r.kind == 1) {
        let Some(url) = row.url.as_deref().map(str::trim).filter(|u| is_web_url(u)) else {
            continue;
        };
        // Walk up to the root; skip anything filed under Tags.
        let mut parent = by_id.get(&row.parent).copied();
        let direct_parent = parent;
        let mut under_tags = false;
        let mut steps = 0;
        while let Some(p) = parent {
            if p.guid == FIREFOX_TAGS_GUID {
                under_tags = true;
                break;
            }
            if p.guid == FIREFOX_ROOT_GUID || steps > 64 {
                break;
            }
            parent = by_id.get(&p.parent).copied();
            steps += 1;
        }
        if under_tags {
            continue;
        }
        let (folder, on_bar) = match direct_parent {
            Some(p) if p.guid == FIREFOX_TOOLBAR_GUID => (None, true),
            Some(p) => match firefox_root_name(&p.guid) {
                Some(name) => (Some(name.to_string()), false),
                None => {
                    let t = p.title.trim();
                    ((!t.is_empty()).then(|| t.to_string()), false)
                }
            },
            None => (None, false),
        };
        let title = row.title.trim();
        out.push(ImportedBookmark {
            title: if title.is_empty() {
                url.to_string()
            } else {
                title.to_string()
            },
            url: url.to_string(),
            folder,
            on_bar,
        });
    }
    out
}

/// Parse an exported bookmarks HTML file (the Netscape format that Chrome, Edge,
/// Firefox, Safari and others export). Items directly in the folder marked
/// `PERSONAL_TOOLBAR_FOLDER="true"` get `on_bar`; others keep their nearest folder name.
pub fn parse_bookmarks_html(html: &str) -> Vec<ImportedBookmark> {
    // Folder stack: (name, is_toolbar). A folder name (<H3>) applies to the next <DL>.
    let mut stack: Vec<(Option<String>, bool)> = Vec::new();
    let mut pending_folder: Option<(Option<String>, bool)> = None;
    let mut out = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut i = 0;
    while let Some(off) = lower[i..].find('<') {
        let start = i + off;
        let Some(tag_end_off) = lower[start..].find('>') else {
            break;
        };
        let tag_end = start + tag_end_off;
        let tag_lower = &lower[start + 1..tag_end];
        let tag_raw = &html[start + 1..tag_end];
        i = tag_end + 1;
        let name = tag_lower
            .split(|c: char| c.is_whitespace() || c == '/')
            .find(|s| !s.is_empty())
            .unwrap_or("");
        let closing = tag_lower.starts_with('/');
        match (name, closing) {
            ("h3", false) => {
                let text_end = lower[i..].find("</h3").map_or(lower.len(), |o| i + o);
                let title = decode_entities(html[i..text_end].trim());
                let toolbar = attr_value(tag_raw, "PERSONAL_TOOLBAR_FOLDER")
                    .is_some_and(|v| v.eq_ignore_ascii_case("true"));
                pending_folder = Some(((!title.is_empty()).then_some(title), toolbar));
                i = text_end;
            }
            ("dl", false) => {
                stack.push(pending_folder.take().unwrap_or((None, false)));
            }
            ("dl", true) => {
                stack.pop();
            }
            ("a", false) => {
                let text_end = lower[i..].find("</a").map_or(lower.len(), |o| i + o);
                let title = decode_entities(html[i..text_end].trim());
                i = text_end;
                let Some(url) = attr_value(tag_raw, "HREF").map(|u| decode_entities(u.trim()))
                else {
                    continue;
                };
                if !is_web_url(&url) {
                    continue;
                }
                // The outer <DL> of the file has no folder; the toolbar is its own folder.
                let (folder, on_bar) = match stack.last() {
                    Some((_, true)) => (None, true),
                    Some((name, false)) => (name.clone(), false),
                    None => (None, false),
                };
                out.push(ImportedBookmark {
                    title: if title.is_empty() { url.clone() } else { title },
                    url,
                    folder,
                    on_bar,
                });
            }
            _ => {}
        }
    }
    out
}

/// Value of an HTML attribute (case-insensitive name; quoted or bare value).
fn attr_value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let needle = name.to_ascii_lowercase();
    let mut from = 0;
    while let Some(off) = lower[from..].find(&needle) {
        let pos = from + off;
        from = pos + needle.len();
        let before_ok = pos == 0 || lower.as_bytes()[pos - 1].is_ascii_whitespace();
        let rest = lower[from..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let value_start = tag.len() - rest.len() + 1;
        let value = tag[value_start..].trim_start();
        let vs = tag.len() - value.len();
        return Some(match value.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let inner = &tag[vs + 1..];
                &inner[..inner.find(q).unwrap_or(inner.len())]
            }
            _ => {
                let end = value.find(char::is_whitespace).unwrap_or(value.len());
                &tag[vs..vs + end]
            }
        });
    }
    None
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let decoded = after.find(';').filter(|&e| e <= 10).and_then(|end| {
            let ent = &after[..end];
            let ch = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => ent
                    .strip_prefix("#x")
                    .or_else(|| ent.strip_prefix("#X"))
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                    .and_then(char::from_u32),
            }?;
            Some((ch, end))
        });
        match decoded {
            Some((ch, end)) => {
                out.push(ch);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bookmarks_html_with_toolbar_and_folders() {
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<TITLE>Bookmarks</TITLE>
<H1>Bookmarks</H1>
<DL><p>
    <DT><H3 ADD_DATE="1" PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
    <DL><p>
        <DT><A HREF="https://github.com/" ADD_DATE="1">GitHub</A>
        <DT><H3>Dev &amp; Docs</H3>
        <DL><p>
            <DT><A HREF="https://docs.rs/?q=a&amp;b=c">Docs.rs</A>
            <DT><A HREF="javascript:void(0)">Bookmarklet</A>
        </DL><p>
        <DT><A HREF="https://example.com/after">After nested</A>
    </DL><p>
    <DT><A HREF='https://top.example'></A>
    <DT><H3>Reading</H3>
    <DL><p>
        <DT><A HREF="https://news.example/">News &#8211; daily</A>
    </DL><p>
</DL><p>"#;
        let bms = parse_bookmarks_html(html);
        let got: Vec<(&str, &str, Option<&str>, bool)> = bms
            .iter()
            .map(|b| {
                (
                    b.title.as_str(),
                    b.url.as_str(),
                    b.folder.as_deref(),
                    b.on_bar,
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("GitHub", "https://github.com/", None, true),
                (
                    "Docs.rs",
                    "https://docs.rs/?q=a&b=c",
                    Some("Dev & Docs"),
                    false
                ),
                ("After nested", "https://example.com/after", None, true),
                ("https://top.example", "https://top.example", None, false),
                (
                    "News – daily",
                    "https://news.example/",
                    Some("Reading"),
                    false
                ),
            ]
        );
    }

    fn row(
        id: i64,
        parent: i64,
        kind: i64,
        title: &str,
        guid: &str,
        url: Option<&str>,
    ) -> FirefoxRow {
        FirefoxRow {
            id,
            parent,
            kind,
            title: title.into(),
            guid: guid.into(),
            url: url.map(String::from),
        }
    }

    #[test]
    fn maps_firefox_rows_and_skips_tags() {
        let rows = vec![
            row(1, 0, 2, "", "root________", None),
            row(2, 1, 2, "menu", "menu________", None),
            row(3, 1, 2, "toolbar", "toolbar_____", None),
            row(4, 1, 2, "tags", "tags________", None),
            row(5, 3, 1, "MDN", "a", Some("https://developer.mozilla.org/")),
            row(6, 3, 2, "Rust", "b", None),
            row(7, 6, 1, "", "c", Some("https://www.rust-lang.org/")),
            row(8, 2, 1, "Menu item", "d", Some("https://menu.example/")),
            row(9, 4, 2, "mytag", "e", None),
            row(10, 9, 1, "Tagged", "f", Some("https://tagged.example/")),
            row(11, 3, 1, "Smart", "g", Some("place:sort=8")),
            row(12, 3, 3, "", "h", None),
        ];
        let bms = firefox_rows_to_bookmarks(&rows);
        let got: Vec<(&str, Option<&str>, bool)> = bms
            .iter()
            .map(|b| (b.title.as_str(), b.folder.as_deref(), b.on_bar))
            .collect();
        assert_eq!(
            got,
            vec![
                ("MDN", None, true),
                ("https://www.rust-lang.org/", Some("Rust"), false),
                ("Menu item", Some("Bookmarks Menu"), false),
            ]
        );
    }

    #[test]
    fn chromium_bar_items_have_no_folder() {
        let raw = r#"{"roots":{
            "bookmark_bar":{"type":"folder","name":"Bookmarks bar","children":[
                {"type":"url","name":"A","url":"https://a.example/"}]},
            "other":{"type":"folder","name":"Other bookmarks","children":[
                {"type":"url","name":"B","url":"https://b.example/"}]}}}"#;
        let bms = parse_chromium_bookmarks_json(raw).unwrap();
        assert_eq!(bms[0].folder, None);
        assert!(bms[0].on_bar);
        assert_eq!(bms[1].folder.as_deref(), Some("Other bookmarks"));
    }

    #[test]
    fn discovers_chromium_opera_and_firefox_profiles() {
        let tmp =
            std::env::temp_dir().join(format!("mcpbrowser-discover-{}", uuid::Uuid::new_v4()));
        let local = tmp.join("Local");
        let roaming = tmp.join("Roaming");
        let chrome = local.join("Google").join("Chrome").join("User Data");
        std::fs::create_dir_all(chrome.join("Default")).unwrap();
        std::fs::create_dir_all(chrome.join("Profile 1")).unwrap();
        std::fs::write(chrome.join("Default").join("Bookmarks"), "{}").unwrap();
        // Profile 1 has no Bookmarks file, so it is left out.
        let opera = roaming.join("Opera Software").join("Opera Stable");
        std::fs::create_dir_all(&opera).unwrap();
        std::fs::write(opera.join("Bookmarks"), "{}").unwrap();
        let ff = roaming.join("Mozilla").join("Firefox");
        let ff_prof = ff.join("Profiles").join("abc.default-release");
        std::fs::create_dir_all(&ff_prof).unwrap();
        std::fs::write(ff_prof.join("places.sqlite"), "").unwrap();
        std::fs::write(
            ff.join("profiles.ini"),
            "[General]\nStartWithLastProfile=1\n\n[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\n\n[Profile1]\nName=gone\nIsRelative=1\nPath=Profiles/missing\n",
        )
        .unwrap();

        let found = discover_browser_profiles_in(Some(&local), Some(&roaming));
        let ids: Vec<String> = found.iter().map(|p| p.source_id()).collect();
        assert_eq!(
            ids,
            vec![
                "chrome:Default",
                "opera:Default",
                "firefox:abc.default-release"
            ]
        );
        assert_eq!(found[2].label(), "Firefox (default-release)");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
