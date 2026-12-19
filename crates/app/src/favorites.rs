//! Favorites page logic: the operations behind the built-in `ternlet://favorites`
//! page and its WebMCP tools. Pure functions over the bookmark list so they are easy
//! to test; `browser.rs` owns persistence, approval and the network-bound link check.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};

use crate::settings::Bookmark;
use crate::storage::HistoryEntry;

/// Alias the user can type in the address bar.
pub const FAVORITES_ALIAS: &str = "ternlet://favorites";
/// Path of the page on the local playground server.
pub const FAVORITES_PATH: &str = "/favorites";
/// The page HTML (tools are registered in its script).
pub const FAVORITES_HTML: &str = include_str!("favorites_page.html");

/// The engine op behind a Favorites page tool name.
pub fn op_for_tool(tool_name: &str) -> Option<&'static str> {
    Some(match tool_name {
        "add_favorite" => "add",
        "update_favorite" => "update",
        "move_favorites" => "move",
        "rename_favorite_folder" => "rename_folder",
        "delete_favorite_folder" => "delete_folder",
        "sort_favorites" => "sort",
        "delete_favorites" => "delete",
        "remove_duplicate_favorites" => "remove_duplicates",
        "undo_favorites_change" => "undo",
        "import_favorites" => "import",
        _ => return None,
    })
}

/// Result of one engine operation.
#[derive(Debug, Clone, PartialEq)]
pub struct OpOutcome {
    pub result: Value,
    pub changed: bool,
}

impl OpOutcome {
    fn read(result: Value) -> Self {
        Self {
            result,
            changed: false,
        }
    }
    fn write(result: Value) -> Self {
        Self {
            result,
            changed: true,
        }
    }
}

/// True if `url` is the Favorites page served from `server_base` (for example
/// `http://127.0.0.1:5123/`).
pub fn is_favorites_url(url: &str, server_base: &str) -> bool {
    let base = server_base.trim_end_matches('/');
    if base.is_empty() {
        return false;
    }
    let Some(rest) = url.strip_prefix(base) else {
        return false;
    };
    let path = rest.split(['?', '#']).next().unwrap_or("");
    path == FAVORITES_PATH || path == "/favorites/"
}

/// Page URL for the alias, or `None` if `raw` is not the alias.
pub fn resolve_alias(raw: &str, server_base: &str) -> Option<String> {
    let t = raw.trim().trim_end_matches('/').to_ascii_lowercase();
    matches!(t.as_str(), FAVORITES_ALIAS | "ternlet://bookmarks" | "mcpbrowser://favorites" | "mcpbrowser://bookmarks")
        .then(|| format!("{}{}", server_base.trim_end_matches('/'), FAVORITES_PATH))
}

/// Normalize a URL so near-identical favorites compare equal: lowercase scheme and
/// host, no `www.`, no default port, no simple anchor, no `utm_*` tracking params,
/// no trailing slash. Keep routes and document IDs that live in the fragment.
pub fn normalize_url(url: &str) -> String {
    let trimmed = url.trim();
    let (no_frag, fragment) = trimmed.split_once('#').unwrap_or((trimmed, ""));
    let (scheme, rest) = match no_frag.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r),
        None => return no_frag.trim_end_matches('/').to_string(),
    };
    let (authority, path_q) = match rest.find(['/', '?']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let mut host = authority.to_ascii_lowercase();
    if let Some(h) = host.strip_prefix("www.") {
        host = h.to_string();
    }
    if (scheme == "http" && host.ends_with(":80")) || (scheme == "https" && host.ends_with(":443"))
    {
        host.truncate(host.rfind(':').unwrap_or(host.len()));
    }
    let (path, query) = match path_q.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path_q, None),
    };
    let path = path.trim_end_matches('/');
    let kept: Vec<&str> = query
        .unwrap_or("")
        .split('&')
        .filter(|kv| {
            let k = kv.split('=').next().unwrap_or("").to_ascii_lowercase();
            !kv.is_empty() && !k.starts_with("utm_") && k != "fbclid" && k != "gclid"
        })
        .collect();
    let mut out = format!("{scheme}://{host}{path}");
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if fragment.contains(['/', '=', '?']) || fragment.starts_with('!') {
        out.push('#');
        out.push_str(fragment);
    }
    out
}

/// Host of a URL without `www.` (empty if none).
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("").to_ascii_lowercase();
    host.strip_prefix("www.").unwrap_or(&host).to_string()
}

/// A readable folder name for a host, for example `docs.rs` -> `Docs.rs`,
/// `github.com` -> `Github`.
fn folder_name_for_host(host: &str) -> String {
    let labels: Vec<&str> = host.split('.').collect();
    let core = if labels.len() >= 2 {
        let tld = labels[labels.len() - 1];
        let sld = labels[labels.len() - 2];
        if matches!(tld, "com" | "org" | "net" | "io" | "dev" | "app") || labels.len() > 2 {
            sld.to_string()
        } else {
            format!("{sld}.{tld}")
        }
    } else {
        host.to_string()
    };
    let mut chars = core.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => core,
    }
}

#[derive(Default, Clone, Copy)]
struct Visits {
    count: u64,
    last: Option<DateTime<Utc>>,
}

fn visit_index(history: &[HistoryEntry]) -> HashMap<String, Visits> {
    let mut map: HashMap<String, Visits> = HashMap::new();
    for e in history {
        let v = map.entry(normalize_url(&e.url)).or_default();
        v.count = v.count.saturating_add(e.visit_count);
        if v.last.is_none_or(|l| e.last_visited > l) {
            v.last = Some(e.last_visited);
        }
    }
    map
}

fn bookmark_json(b: &Bookmark, visits: &HashMap<String, Visits>) -> Value {
    let v = visits
        .get(&normalize_url(&b.url))
        .copied()
        .unwrap_or_default();
    json!({
        "id": b.id,
        "title": b.title,
        "url": b.url,
        "folder": b.folder,
        "onBar": b.on_bar,
        "addedAt": b.added_at,
        "visits": v.count,
        "lastVisited": v.last,
    })
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn bool_arg(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

fn usize_arg(args: &Value, key: &str, default: usize, max: usize) -> usize {
    args.get(key)
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(default)
        .min(max)
}

/// Folder argument: missing -> `None` (no change), `""` or `null` -> `Some(None)`
/// (no folder), text -> `Some(Some(name))`.
fn folder_arg(args: &Value, key: &str) -> Option<Option<String>> {
    match args.get(key) {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(s)) if s.trim().is_empty() => Some(None),
        Some(Value::String(s)) => Some(Some(s.trim().to_string())),
        Some(_) => None,
    }
}

fn ids_arg(args: &Value) -> Result<Vec<String>, String> {
    let ids: Vec<String> = match args.get("ids") {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => match args.get("id").and_then(Value::as_str) {
            Some(id) => vec![id.to_string()],
            None => return Err("Pass `ids` (an array of favorite ids).".into()),
        },
    };
    if ids.is_empty() {
        return Err("`ids` is empty.".into());
    }
    Ok(ids)
}

/// Native save/edit must recognize the same URL after Chromium supplies
/// a slash, normalizes the host, or removes a default port. Cleanup's
/// broader heuristic also folds www, anchors and tracking parameters.
/// Those are meaningful when a user explicitly saves an exact destination.
pub fn destination_key(url: &str) -> String {
    if crate::playground_server::is_alias(url) {
        return crate::playground_server::PLAYGROUND_ALIAS.to_owned();
    }
    reqwest::Url::parse(url.trim())
        .map(String::from)
        .unwrap_or_else(|_| url.trim().to_owned())
}

fn validate_url(url: &str) -> Result<String, String> {
    let u = url.trim();
    if crate::playground_server::is_alias(u) {
        return Ok(crate::playground_server::PLAYGROUND_ALIAS.to_string());
    }
    let lower = u.to_ascii_lowercase();
    let invalid = "Enter a complete web or local file address.".to_owned();
    if u.is_empty()
        || u.chars()
            .any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return Err(invalid);
    }
    let value = if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
    {
        u.to_owned()
    } else {
        let host = u.split(['/', '?', '#']).next().unwrap_or_default();
        if !host.contains('.')
            || host.contains('@')
            || u.contains(char::is_whitespace)
            || u.contains('\\')
            || host
                .split_once(':')
                .is_some_and(|(_, port)| port.parse::<u16>().is_err())
        {
            return Err(invalid);
        }
        format!("https://{u}")
    };
    let parsed = reqwest::Url::parse(&value).map_err(|_| invalid.clone())?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Remove the username and password from the address before saving.".into());
    }
    match parsed.scheme() {
        "http" | "https" if parsed.has_host() && !value.contains('\\') => Ok(value),
        "file" if !parsed.has_host() && !parsed.path().is_empty() => Ok(value),
        _ => Err(invalid),
    }
}

fn matches_folder(b: &Bookmark, folder: &Option<String>) -> bool {
    match folder {
        None => b.folder.as_deref().is_none_or(str::is_empty),
        Some(f) => b
            .folder
            .as_deref()
            .is_some_and(|bf| bf.eq_ignore_ascii_case(f)),
    }
}

fn unknown_ids(bookmarks: &[Bookmark], ids: &[String]) -> Vec<String> {
    ids.iter()
        .filter(|id| !bookmarks.iter().any(|b| &b.id == *id))
        .cloned()
        .collect()
}

/// Groups of favorites whose normalized URL is the same (each group in list order).
pub fn duplicate_groups(bookmarks: &[Bookmark]) -> Vec<Vec<&Bookmark>> {
    let mut by_url: BTreeMap<String, Vec<&Bookmark>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for b in bookmarks {
        let key = normalize_url(&b.url);
        let entry = by_url.entry(key.clone()).or_default();
        if entry.is_empty() {
            order.push(key);
        }
        entry.push(b);
    }
    order
        .into_iter()
        .filter_map(|k| by_url.remove(&k))
        .filter(|g| g.len() > 1)
        .collect()
}

/// A one-line, human summary of what a mutating op will do. Shown on the approval card.
pub fn describe_op(op: &str, args: &Value, bookmarks: &[Bookmark]) -> Option<String> {
    let name_of = |id: &str| {
        bookmarks
            .iter()
            .find(|b| b.id == id)
            .map(|b| format!("{} ({})", b.title, host_of(&b.url)))
            .unwrap_or_else(|| format!("unknown id {id}"))
    };
    let list = |ids: &[String]| {
        let mut names: Vec<String> = ids.iter().take(12).map(|id| name_of(id)).collect();
        if ids.len() > 12 {
            names.push(format!("and {} more", ids.len() - 12));
        }
        names.join("; ")
    };
    match op {
        "delete" => ids_arg(args)
            .ok()
            .map(|ids| format!("Delete {} favorite(s): {}", ids.len(), list(&ids))),
        "move" => ids_arg(args).ok().map(|ids| {
            let folder = str_arg(args, "folder").map(str::trim).filter(|f| !f.is_empty());
            format!(
                "Move {} favorite(s) to {}: {}",
                ids.len(),
                folder
                    .map(|f| format!("'{f}'"))
                    .unwrap_or("no folder".into()),
                list(&ids)
            )
        }),
        "remove_duplicates" => {
            let n: usize = duplicate_groups(bookmarks)
                .iter()
                .map(|g| g.len() - 1)
                .sum();
            Some(format!(
                "Delete {n} duplicate favorite(s), keep one of each"
            ))
        }
        "delete_folder" => {
            let key = folder_arg(args, "folder")?;
            let folder = key.as_deref()?;
            let count = bookmarks.iter().filter(|b| matches_folder(b, &key)).count();
            Some(if bool_arg(args, "deleteFavorites").unwrap_or(false) {
                format!("Delete folder '{folder}' and its {count} favorite(s)")
            } else {
                format!("Remove folder '{folder}' (its {count} favorite(s) stay, with no folder)")
            })
        }
        "rename_folder" => Some(format!(
            "Rename folder '{}' to '{}'",
            str_arg(args, "from").unwrap_or("").trim(),
            str_arg(args, "to").unwrap_or("").trim()
        )),
        "update" => str_arg(args, "id").map(|id| format!("Edit {}", name_of(id))),
        "add" => str_arg(args, "url").map(|u| format!("Add favorite {u}")),
        "sort" => Some(format!(
            "Sort favorites{} by {}",
            str_arg(args, "folder")
                .map(|f| format!(" in '{f}'"))
                .unwrap_or_default(),
            str_arg(args, "by").unwrap_or("title")
        )),
        "undo" => Some("Undo the last change to favorites".into()),
        "import" => str_arg(args, "source")
            .map(|src| format!("Import favorites from {src} (existing favorites are kept)")),
        _ => None,
    }
}

/// One favorite read from another browser or a bookmarks file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportItem {
    pub title: String,
    pub url: String,
    pub folder: Option<String>,
    pub on_bar: bool,
}

/// Counts from [`merge_imported`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImportCounts {
    pub added: usize,
    pub already_present: usize,
    pub on_bar: usize,
}

/// Add imported favorites that are not favorites yet (compared with [`normalize_url`],
/// also within the import itself). Existing favorites are never changed.
pub fn merge_imported(bookmarks: &mut Vec<Bookmark>, items: Vec<ImportItem>) -> ImportCounts {
    let mut have: HashSet<String> = bookmarks.iter().map(|b| normalize_url(&b.url)).collect();
    let mut counts = ImportCounts::default();
    for item in items {
        if !have.insert(normalize_url(&item.url)) {
            counts.already_present += 1;
            continue;
        }
        let folder = item
            .folder
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty());
        let mut bm = Bookmark::new(item.title, item.url, folder, item.on_bar);
        bm.added_at = None;
        while bookmarks.iter().any(|b| b.id == bm.id) {
            bm.id = crate::settings::new_bookmark_id();
        }
        if bm.on_bar {
            counts.on_bar += 1;
        }
        bookmarks.push(bm);
        counts.added += 1;
    }
    counts
}

/// Run one favorites operation. `undo` is handled by the caller (it needs the saved
/// snapshots); every other op is here.
pub fn execute(
    op: &str,
    args: &Value,
    bookmarks: &mut Vec<Bookmark>,
    history: &[HistoryEntry],
    now: DateTime<Utc>,
) -> Result<OpOutcome, String> {
    let visits = visit_index(history);
    match op {
        "list" => {
            let folder = folder_arg(args, "folder");
            let on_bar = bool_arg(args, "onBar");
            let offset = usize_arg(args, "offset", 0, usize::MAX);
            let limit = usize_arg(args, "limit", 200, 1000);
            let filtered: Vec<&Bookmark> = bookmarks
                .iter()
                .filter(|b| folder.as_ref().is_none_or(|f| matches_folder(b, f)))
                .filter(|b| on_bar.is_none_or(|ob| b.on_bar == ob))
                .collect();
            let items: Vec<Value> = filtered
                .iter()
                .skip(offset)
                .take(limit)
                .map(|b| bookmark_json(b, &visits))
                .collect();
            Ok(OpOutcome::read(json!({
                "total": filtered.len(),
                "offset": offset,
                "items": items,
            })))
        }
        "search" => {
            let query = str_arg(args, "query").unwrap_or("").trim().to_lowercase();
            if query.is_empty() {
                return Err("Pass a non-empty `query`.".into());
            }
            let limit = usize_arg(args, "limit", 50, 500);
            let terms: Vec<&str> = query.split_whitespace().collect();
            let mut scored: Vec<(i32, &Bookmark)> = bookmarks
                .iter()
                .filter_map(|b| {
                    let title = b.title.to_lowercase();
                    let url = b.url.to_lowercase();
                    let folder = b.folder.clone().unwrap_or_default().to_lowercase();
                    let mut score = 0;
                    for t in &terms {
                        let s = if title.contains(t) {
                            if title.starts_with(t) { 4 } else { 3 }
                        } else if host_of(&url).contains(t) {
                            2
                        } else if url.contains(t) || folder.contains(t) {
                            1
                        } else {
                            return None;
                        };
                        score += s;
                    }
                    Some((score, b))
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0));
            let items: Vec<Value> = scored
                .iter()
                .take(limit)
                .map(|(_, b)| bookmark_json(b, &visits))
                .collect();
            Ok(OpOutcome::read(
                json!({ "total": scored.len(), "items": items }),
            ))
        }
        "folders" => Ok(OpOutcome::read(
            json!({ "folders": folder_summary(bookmarks) }),
        )),
        "find_duplicates" => {
            let groups: Vec<Value> = duplicate_groups(bookmarks)
                .into_iter()
                .map(|g| {
                    json!({
                        "normalizedUrl": normalize_url(&g[0].url),
                        "favorites": g.iter().map(|b| bookmark_json(b, &visits)).collect::<Vec<_>>(),
                    })
                })
                .collect();
            let extra: usize = groups
                .iter()
                .map(|g| g["favorites"].as_array().map_or(0, |a| a.len() - 1))
                .sum();
            Ok(OpOutcome::read(json!({
                "groups": groups,
                "duplicatesToRemove": extra,
            })))
        }
        "analyze" => Ok(OpOutcome::read(analyze(bookmarks, &visits, now))),
        "prune_candidates" => {
            let stale_days = usize_arg(args, "staleDays", 365, 36_500) as i64;
            let limit = usize_arg(args, "limit", 100, 1000);
            let cutoff = now - Duration::days(stale_days);
            let dup_ids: HashSet<&str> = duplicate_groups(bookmarks)
                .iter()
                .flat_map(|g| g.iter().skip(1).map(|b| b.id.as_str()))
                .collect();
            let mut out = Vec::new();
            for b in bookmarks.iter() {
                let v = visits
                    .get(&normalize_url(&b.url))
                    .copied()
                    .unwrap_or_default();
                let mut reasons = Vec::new();
                if dup_ids.contains(b.id.as_str()) {
                    reasons.push("duplicate".to_string());
                }
                match v.last {
                    None => reasons.push("never visited in Ternlet history".to_string()),
                    Some(l) if l < cutoff => {
                        reasons.push(format!("not visited for {} days", (now - l).num_days()))
                    }
                    _ => {}
                }
                if b.title.trim().is_empty() || b.title.trim() == b.url.trim() {
                    reasons.push("no real title".to_string());
                }
                if !reasons.is_empty() {
                    let mut item = bookmark_json(b, &visits);
                    item["reasons"] = json!(reasons);
                    out.push(item);
                }
            }
            let total = out.len();
            out.truncate(limit);
            Ok(OpOutcome::read(json!({
                "total": total,
                "candidates": out,
                "note": "These are suggestions. Check them with the user, or run check_favorite_links for dead links, before you delete anything.",
            })))
        }
        "suggest_new" => {
            let limit = usize_arg(args, "limit", 15, 100);
            let min_visits = usize_arg(args, "minVisits", 3, 10_000) as u64;
            let have: HashSet<String> = bookmarks.iter().map(|b| normalize_url(&b.url)).collect();
            let mut seen = HashSet::new();
            let mut cands: Vec<&HistoryEntry> = history
                .iter()
                .filter(|e| e.visit_count >= min_visits)
                .filter(|e| {
                    let lower = e.url.to_ascii_lowercase();
                    lower.starts_with("http://") || lower.starts_with("https://")
                })
                .filter(|e| !have.contains(&normalize_url(&e.url)))
                .collect();
            cands.sort_by(|a, b| {
                b.visit_count
                    .cmp(&a.visit_count)
                    .then_with(|| b.last_visited.cmp(&a.last_visited))
            });
            let items: Vec<Value> = cands
                .into_iter()
                .filter(|e| seen.insert(normalize_url(&e.url)))
                .take(limit)
                .map(|e| {
                    json!({
                        "url": e.url,
                        "title": e.title,
                        "visits": e.visit_count,
                        "lastVisited": e.last_visited,
                        "suggestedFolder": suggested_folder(bookmarks, &e.url),
                    })
                })
                .collect();
            Ok(OpOutcome::read(json!({ "suggestions": items })))
        }
        "suggest_folders" => {
            let min_group = usize_arg(args, "minGroupSize", 3, 1000);
            let mut by_host: BTreeMap<String, Vec<&Bookmark>> = BTreeMap::new();
            for b in bookmarks
                .iter()
                .filter(|b| b.folder.as_deref().is_none_or(str::is_empty))
            {
                by_host.entry(host_of(&b.url)).or_default().push(b);
            }
            let mut moves = Vec::new();
            for b in bookmarks
                .iter()
                .filter(|b| b.folder.as_deref().is_none_or(str::is_empty))
            {
                if let Some(f) = suggested_folder(bookmarks, &b.url) {
                    moves.push(json!({ "id": b.id, "title": b.title, "toFolder": f, "reason": "other favorites from this site are in that folder" }));
                }
            }
            let new_folders: Vec<Value> = by_host
                .into_iter()
                .filter(|(h, list)| !h.is_empty() && list.len() >= min_group)
                .filter(|(h, _)| suggested_folder(bookmarks, &format!("https://{h}/")).is_none())
                .map(|(h, list)| {
                    json!({
                        "folder": folder_name_for_host(&h),
                        "site": h,
                        "ids": list.iter().map(|b| b.id.clone()).collect::<Vec<_>>(),
                    })
                })
                .collect();
            Ok(OpOutcome::read(json!({
                "moveIntoExistingFolders": moves,
                "newFoldersBySite": new_folders,
                "note": "Use move_favorites to apply a suggestion. You can also group by topic yourself from list_favorites.",
            })))
        }
        "add" => {
            let url = validate_url(str_arg(args, "url").unwrap_or(""))?;
            let norm = normalize_url(&url);
            if !bool_arg(args, "allowDuplicate").unwrap_or(false) {
                if let Some(existing) = bookmarks.iter().find(|b| normalize_url(&b.url) == norm) {
                    return Err(format!(
                        "Already a favorite: '{}' (id {}). Pass allowDuplicate: true to add it again.",
                        existing.title, existing.id
                    ));
                }
            }
            let title = str_arg(args, "title")
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    history
                        .iter()
                        .find(|e| normalize_url(&e.url) == norm)
                        .map(|e| e.title.clone())
                })
                .unwrap_or_else(|| url.clone());
            let folder = folder_arg(args, "folder").flatten();
            let on_bar = bool_arg(args, "onBar").unwrap_or(folder.is_none());
            let mut bm = Bookmark::new(title, url, folder, on_bar);
            while bookmarks.iter().any(|b| b.id == bm.id) {
                bm.id = crate::settings::new_bookmark_id();
            }
            let out = bookmark_json(&bm, &visits);
            bookmarks.push(bm);
            Ok(OpOutcome::write(json!({ "added": out })))
        }
        "update" => {
            let id = str_arg(args, "id").ok_or("Pass `id`.")?;
            let new_url = match str_arg(args, "url") {
                Some(u) => Some(validate_url(u)?),
                None => None,
            };
            let b = bookmarks
                .iter_mut()
                .find(|b| b.id == id)
                .ok_or_else(|| format!("No favorite with id '{id}'."))?;
            if let Some(t) = str_arg(args, "title") {
                if t.trim().is_empty() {
                    return Err("`title` cannot be empty.".into());
                }
                b.title = t.trim().to_string();
            }
            if let Some(u) = new_url {
                b.url = u;
            }
            if let Some(f) = folder_arg(args, "folder") {
                b.folder = f;
            }
            if let Some(ob) = bool_arg(args, "onBar") {
                b.on_bar = ob;
            }
            let out = bookmark_json(b, &visits);
            Ok(OpOutcome::write(json!({ "updated": out })))
        }
        "move" => {
            let ids = ids_arg(args)?;
            let missing = unknown_ids(bookmarks, &ids);
            if !missing.is_empty() {
                return Err(format!("Unknown favorite id(s): {}", missing.join(", ")));
            }
            let folder =
                folder_arg(args, "folder").ok_or("Pass `folder` (use \"\" for no folder).")?;
            let on_bar = bool_arg(args, "onBar");
            let mut moved = 0;
            for b in bookmarks.iter_mut().filter(|b| ids.contains(&b.id)) {
                b.folder = folder.clone();
                if let Some(ob) = on_bar {
                    b.on_bar = ob;
                }
                moved += 1;
            }
            Ok(OpOutcome::write(
                json!({ "moved": moved, "folder": folder }),
            ))
        }
        "rename_folder" => {
            let from = str_arg(args, "from").map(str::trim).unwrap_or("");
            let to = str_arg(args, "to").map(str::trim).unwrap_or("");
            if from.is_empty() || to.is_empty() {
                return Err("Pass `from` and `to` folder names.".into());
            }
            let key = Some(from.to_string());
            let mut n = 0;
            for b in bookmarks.iter_mut().filter(|b| matches_folder(b, &key)) {
                b.folder = Some(to.to_string());
                n += 1;
            }
            if n == 0 {
                return Err(format!("No folder named '{from}'."));
            }
            Ok(OpOutcome::write(json!({ "renamed": n, "folder": to })))
        }
        "delete_folder" => {
            let key = folder_arg(args, "folder").flatten();
            let folder = key.as_deref().ok_or("Pass `folder`.")?;
            let count = bookmarks.iter().filter(|b| matches_folder(b, &key)).count();
            if count == 0 {
                return Err(format!("No folder named '{folder}'."));
            }
            if bool_arg(args, "deleteFavorites").unwrap_or(false) {
                bookmarks.retain(|b| !matches_folder(b, &key));
                Ok(OpOutcome::write(json!({ "deletedFavorites": count })))
            } else {
                for b in bookmarks.iter_mut().filter(|b| matches_folder(b, &key)) {
                    b.folder = None;
                }
                Ok(OpOutcome::write(json!({ "unfoldered": count })))
            }
        }
        "sort" => {
            let by = str_arg(args, "by").unwrap_or("title");
            let desc = bool_arg(args, "descending").unwrap_or(false);
            let folder = folder_arg(args, "folder");
            let slots: Vec<usize> = bookmarks
                .iter()
                .enumerate()
                .filter(|(_, b)| folder.as_ref().is_none_or(|f| matches_folder(b, f)))
                .map(|(i, _)| i)
                .collect();
            let mut items: Vec<Bookmark> = slots.iter().map(|&i| bookmarks[i].clone()).collect();
            match by {
                "title" => items.sort_by_key(|b| b.title.to_lowercase()),
                "url" => items.sort_by_key(|b| normalize_url(&b.url)),
                "site" => items.sort_by_key(|b| (host_of(&b.url), b.title.to_lowercase())),
                "visits" => items.sort_by_key(|b| {
                    std::cmp::Reverse(visits.get(&normalize_url(&b.url)).map_or(0, |v| v.count))
                }),
                "added" => items.sort_by_key(|b| b.added_at),
                other => {
                    return Err(format!(
                        "Unknown sort key '{other}'. Use title, url, site, visits or added."
                    ));
                }
            }
            if desc {
                items.reverse();
            }
            let n = items.len();
            for (slot, b) in slots.into_iter().zip(items) {
                bookmarks[slot] = b;
            }
            Ok(OpOutcome::write(json!({ "sorted": n, "by": by })))
        }
        "delete" => {
            let ids = ids_arg(args)?;
            let missing = unknown_ids(bookmarks, &ids);
            let before = bookmarks.len();
            bookmarks.retain(|b| !ids.contains(&b.id));
            Ok(OpOutcome {
                changed: bookmarks.len() != before,
                result: json!({ "deleted": before - bookmarks.len(), "unknownIds": missing }),
            })
        }
        "remove_duplicates" => {
            let drop: HashSet<String> = duplicate_groups(bookmarks)
                .iter()
                .flat_map(|g| g.iter().skip(1).map(|b| b.id.clone()))
                .collect();
            let before = bookmarks.len();
            bookmarks.retain(|b| !drop.contains(&b.id));
            Ok(OpOutcome {
                changed: !drop.is_empty(),
                result: json!({ "deleted": before - bookmarks.len() }),
            })
        }
        other => Err(format!("Unknown favorites operation '{other}'.")),
    }
}

/// The folder most favorites from the same site are in, if any.
fn suggested_folder(bookmarks: &[Bookmark], url: &str) -> Option<String> {
    let host = host_of(url);
    if host.is_empty() {
        return None;
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for b in bookmarks {
        if let Some(f) = b.folder.as_deref().filter(|f| !f.is_empty()) {
            if host_of(&b.url) == host {
                *counts.entry(f).or_default() += 1;
            }
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(f, _)| f.to_string())
}

fn folder_summary(bookmarks: &[Bookmark]) -> Vec<Value> {
    let mut order: Vec<String> = Vec::new();
    let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
    for b in bookmarks {
        let name = b
            .folder
            .clone()
            .filter(|f| !f.is_empty())
            .unwrap_or_default();
        let e = counts.entry(name.clone()).or_insert_with(|| {
            order.push(name.clone());
            (0, 0)
        });
        e.0 += 1;
        if b.on_bar {
            e.1 += 1;
        }
    }
    order
        .into_iter()
        .map(|name| {
            let (count, bar) = counts[&name];
            json!({
                "name": if name.is_empty() { Value::Null } else { json!(name) },
                "count": count,
                "onBar": bar,
            })
        })
        .collect()
}

fn analyze(bookmarks: &[Bookmark], visits: &HashMap<String, Visits>, now: DateTime<Utc>) -> Value {
    let year_ago = now - Duration::days(365);
    let dup_extra: usize = duplicate_groups(bookmarks)
        .iter()
        .map(|g| g.len() - 1)
        .sum();
    let mut never = 0;
    let mut stale = 0;
    let mut insecure = 0;
    let mut untitled = 0;
    let mut unfoldered = 0;
    for b in bookmarks {
        match visits.get(&normalize_url(&b.url)).and_then(|v| v.last) {
            None => never += 1,
            Some(l) if l < year_ago => stale += 1,
            _ => {}
        }
        if b.url.to_ascii_lowercase().starts_with("http://") {
            insecure += 1;
        }
        if b.title.trim().is_empty() || b.title.trim() == b.url.trim() {
            untitled += 1;
        }
        if b.folder.as_deref().is_none_or(str::is_empty) {
            unfoldered += 1;
        }
    }
    let mut folders = folder_summary(bookmarks);
    folders.sort_by_key(|f| std::cmp::Reverse(f["count"].as_u64().unwrap_or(0)));
    let mut sites: HashMap<String, usize> = HashMap::new();
    for b in bookmarks {
        *sites.entry(host_of(&b.url)).or_default() += 1;
    }
    let mut top_sites: Vec<(String, usize)> = sites.into_iter().collect();
    top_sites.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_sites.truncate(10);
    json!({
        "total": bookmarks.len(),
        "onBar": bookmarks.iter().filter(|b| b.on_bar).count(),
        "folderCount": folders.iter().filter(|f| !f["name"].is_null()).count(),
        "largestFolders": folders.into_iter().take(10).collect::<Vec<_>>(),
        "topSites": top_sites.into_iter().map(|(h, n)| json!({"site": h, "count": n})).collect::<Vec<_>>(),
        "duplicatesToRemove": dup_extra,
        "neverVisited": never,
        "notVisitedForAYear": stale,
        "httpOnly": insecure,
        "withoutRealTitle": untitled,
        "withoutFolder": unfoldered,
        "hint": "Next steps: find_duplicate_favorites, get_prune_candidates, suggest_folders, check_favorite_links.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bm(id: &str, title: &str, url: &str, folder: Option<&str>) -> Bookmark {
        Bookmark {
            id: id.into(),
            title: title.into(),
            url: url.into(),
            folder: folder.map(str::to_string),
            on_bar: folder.is_none(),
            added_at: None,
        }
    }

    fn hist(url: &str, visits: u64, days_ago: i64) -> HistoryEntry {
        HistoryEntry {
            url: url.into(),
            title: format!("T {url}"),
            visit_count: visits,
            last_visited: Utc::now() - Duration::days(days_ago),
        }
    }

    fn run(op: &str, args: Value, b: &mut Vec<Bookmark>, h: &[HistoryEntry]) -> OpOutcome {
        execute(op, &args, b, h, Utc::now()).unwrap()
    }

    fn item(title: &str, url: &str, folder: Option<&str>, on_bar: bool) -> ImportItem {
        ImportItem {
            title: title.into(),
            url: url.into(),
            folder: folder.map(str::to_string),
            on_bar,
        }
    }

    #[test]
    fn merge_imported_skips_existing_and_repeated_urls() {
        let mut b = vec![bm("1", "GitHub", "https://github.com/", None)];
        let counts = merge_imported(
            &mut b,
            vec![
                item("GH again", "https://www.github.com", None, true),
                item("Rust", "https://rust-lang.org/", Some(" Dev "), false),
                item("Rust twice", "https://rust-lang.org", Some("Other"), false),
                item("Bar", "https://bar.example/", None, true),
                item("Blank folder", "https://c.example/", Some("  "), false),
            ],
        );
        assert_eq!(
            counts,
            ImportCounts {
                added: 3,
                already_present: 2,
                on_bar: 1
            }
        );
        assert_eq!(b.len(), 4);
        assert_eq!(b[0].title, "GitHub");
        assert_eq!(b[1].folder.as_deref(), Some("Dev"));
        assert!(b[2].on_bar);
        assert_eq!(b[3].folder, None);
        assert!(b.iter().skip(1).all(|x| x.added_at.is_none()));
        let ids: HashSet<&str> = b.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn import_tool_maps_to_op_with_description() {
        assert_eq!(op_for_tool("import_favorites"), Some("import"));
        let d = describe_op("import", &json!({ "source": "chrome:Default" }), &[]).unwrap();
        assert!(d.contains("chrome:Default"));
    }

    #[test]
    fn import_and_cleanup_preserve_distinct_document_and_route_favorites() {
        let links = [
            "https://example.com/canvas/#doc=one",
            "https://example.com/canvas/#doc=two",
            "https://example.com/canvas/#example=ferry",
            "https://example.com/canvas/#/project/one",
            "https://example.com/canvas/#/project/two",
        ];
        let mut favorites = Vec::new();
        let items = links.iter().map(|url| item(url, url, None, true)).collect();
        let counts = merge_imported(&mut favorites, items);
        assert_eq!(counts.added, links.len());
        run("remove_duplicates", json!({}), &mut favorites, &[]);
        assert_eq!(favorites.len(), links.len());
        let fixture = crate::playground_server::PLAYGROUND_ALIAS;
        run("add", json!({"url": fixture}), &mut favorites, &[]);
        assert_eq!(favorites.last().unwrap().url, fixture);
    }

    #[test]
    fn normalize_url_folds_trivial_differences() {
        assert_eq!(
            normalize_url("https://WWW.Example.com:443/a/?utm_source=x&b=1#top"),
            "https://example.com/a?b=1"
        );
        assert_eq!(normalize_url("https://example.com/"), "https://example.com");
        assert_ne!(
            normalize_url("http://example.com"),
            normalize_url("https://example.com")
        );
    }

    #[test]
    fn favorites_url_and_alias() {
        let base = "http://127.0.0.1:5000/";
        assert!(is_favorites_url("http://127.0.0.1:5000/favorites", base));
        assert!(is_favorites_url(
            "http://127.0.0.1:5000/favorites?x#y",
            base
        ));
        assert!(!is_favorites_url("http://127.0.0.1:5000/", base));
        assert!(!is_favorites_url("http://127.0.0.1:5001/favorites", base));
        assert!(!is_favorites_url("http://127.0.0.1:5000/favoritesX", base));
        assert_eq!(
            resolve_alias(" ternlet://Favorites/ ", base).as_deref(),
            Some("http://127.0.0.1:5000/favorites")
        );
        assert_eq!(resolve_alias("https://x.test", base), None);
    }

    #[test]
    fn duplicates_are_found_and_removed_keeping_the_first() {
        let mut b = vec![
            bm("a", "A", "https://x.test/", None),
            bm("b", "B", "https://www.x.test", Some("Dev")),
            bm("c", "C", "https://y.test", None),
        ];
        let out = run("find_duplicates", json!({}), &mut b, &[]);
        assert_eq!(out.result["duplicatesToRemove"], 1);
        assert!(!out.changed);
        let out = run("remove_duplicates", json!({}), &mut b, &[]);
        assert!(out.changed);
        assert_eq!(
            b.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["a", "c"]
        );
    }

    #[test]
    fn exact_destinations_match_browser_spelling_without_merging_different_links() {
        assert_eq!(
            destination_key("https://EXAMPLE.org:443"),
            destination_key("https://example.org/")
        );
        for other in [
            "https://example.org/#intro",
            "https://example.org/a",
            "https://www.example.org/",
            "https://example.org/?utm_medium=email",
            "http://example.org/",
        ] {
            assert_ne!(
                destination_key(other),
                destination_key("https://example.org/")
            );
        }
    }

    #[test]
    fn unsupported_addresses_are_rejected_before_an_existing_favorite_changes() {
        let mut items = vec![bm("a", "One", "https://one.test/", None)];
        let before = items.clone();
        for url in [
            "https://",
            "javascript:alert(document.domain)",
            "data:text/html,test.org",
            "https://name:secret@example.com",
            "https://ex ample.org",
            "file://server/a.txt",
            "ftp://example.org",
            "https://\u{202e}forged.test",
        ] {
            assert!(
                execute(
                    "update",
                    &json!({"id":"a","url":url,"title":"Changed"}),
                    &mut items,
                    &[],
                    Utc::now()
                )
                .is_err()
            );
            assert_eq!(items, before);
        }
        assert!(validate_url("example.org:8080/report").is_ok());
        assert!(validate_url("file:///C:/Users/Test/Notes.txt").is_ok());
    }

    #[test]
    fn add_rejects_duplicates_and_fills_title_from_history() {
        let mut b = vec![bm("a", "A", "https://x.test", None)];
        let h = [hist("https://new.test/page", 4, 1)];
        assert!(
            execute(
                "add",
                &json!({"url": "https://www.x.test/"}),
                &mut b,
                &h,
                Utc::now()
            )
            .is_err()
        );
        let out = run(
            "add",
            json!({"url": "new.test/page", "folder": "Read"}),
            &mut b,
            &h,
        );
        assert!(out.changed);
        assert_eq!(b[1].title, "T https://new.test/page");
        assert_eq!(b[1].folder.as_deref(), Some("Read"));
        assert!(!b[1].on_bar);
        assert_eq!(b[1].id.len(), 8);
    }

    #[test]
    fn update_move_rename_and_delete_folder() {
        let mut b = vec![
            bm("a", "A", "https://a.test", Some("Old")),
            bm("b", "B", "https://b.test", None),
        ];
        run(
            "update",
            json!({"id": "b", "title": "Bee", "folder": "Old"}),
            &mut b,
            &[],
        );
        assert_eq!(b[1].title, "Bee");
        run(
            "rename_folder",
            json!({"from": "old", "to": "New"}),
            &mut b,
            &[],
        );
        assert!(b.iter().all(|x| x.folder.as_deref() == Some("New")));
        run("move", json!({"ids": ["a"], "folder": ""}), &mut b, &[]);
        assert_eq!(b[0].folder, None);
        assert!(
            execute(
                "move",
                &json!({"ids": ["zz"], "folder": "X"}),
                &mut b,
                &[],
                Utc::now()
            )
            .is_err()
        );
        run("delete_folder", json!({"folder": "New"}), &mut b, &[]);
        assert_eq!(b.len(), 2);
        assert!(b.iter().all(|x| x.folder.is_none()));
    }

    #[test]
    fn delete_reports_unknown_ids() {
        let mut b = vec![bm("a", "A", "https://a.test", None)];
        let out = run("delete", json!({"ids": ["a", "nope"]}), &mut b, &[]);
        assert_eq!(out.result["deleted"], 1);
        assert_eq!(out.result["unknownIds"], json!(["nope"]));
        assert!(b.is_empty());
    }

    #[test]
    fn sort_only_reorders_the_chosen_folder() {
        let mut b = vec![
            bm("z", "Zed", "https://z.test", Some("F")),
            bm("x", "Other", "https://o.test", None),
            bm("a", "Alpha", "https://a.test", Some("F")),
        ];
        run("sort", json!({"folder": "F", "by": "title"}), &mut b, &[]);
        assert_eq!(
            b.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["a", "x", "z"]
        );
    }

    #[test]
    fn suggestions_use_history_and_existing_folders() {
        let mut b = vec![bm("a", "Docs", "https://docs.rs/serde", Some("Rust"))];
        let h = [
            hist("https://docs.rs/tokio", 9, 1),
            hist("https://docs.rs/serde", 20, 1),
            hist("https://rare.test", 1, 1),
        ];
        let out = run("suggest_new", json!({}), &mut b, &h);
        let s = out.result["suggestions"].as_array().unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0]["url"], "https://docs.rs/tokio");
        assert_eq!(s[0]["suggestedFolder"], "Rust");
    }

    #[test]
    fn prune_candidates_flag_stale_and_never_visited() {
        let mut b = vec![
            bm("a", "A", "https://a.test", None),
            bm("b", "B", "https://b.test", None),
            bm("c", "C", "https://c.test", None),
        ];
        let h = [hist("https://a.test", 3, 2), hist("https://b.test", 3, 800)];
        let out = run("prune_candidates", json!({}), &mut b, &h);
        let ids: Vec<&str> = out.result["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["b", "c"]);
    }

    #[test]
    fn suggest_folders_groups_unfoldered_by_site() {
        let mut b = vec![
            bm("1", "a", "https://github.com/a", None),
            bm("2", "b", "https://github.com/b", None),
            bm("3", "c", "https://github.com/c", None),
            bm("4", "d", "https://x.test", None),
        ];
        let out = run("suggest_folders", json!({}), &mut b, &[]);
        let nf = out.result["newFoldersBySite"].as_array().unwrap();
        assert_eq!(nf.len(), 1);
        assert_eq!(nf[0]["folder"], "Github");
        assert_eq!(nf[0]["ids"], json!(["1", "2", "3"]));
    }

    #[test]
    fn folder_approval_counts_the_same_favorites_as_execution() {
        let mut bookmarks = vec![
            bm("a", "Alpha", "https://a.test", Some("Work")),
            bm("b", "Beta", "https://b.test", Some("WORK")),
            bm("c", "Gamma", "https://c.test", None),
        ];
        let args = json!({"folder":" Work ", "deleteFavorites":true});
        let preview = describe_op("delete_folder", &args, &bookmarks).unwrap();
        assert_eq!(preview, "Delete folder 'Work' and its 2 favorite(s)");
        let outcome = run("delete_folder", args, &mut bookmarks, &[]);
        assert_eq!(outcome.result["deletedFavorites"], 2);
        assert_eq!(bookmarks[0].id, "c");
    }

    #[test]
    fn describe_op_names_the_favorites() {
        let b = vec![bm("a", "Alpha", "https://a.test/x", None)];
        let d = describe_op("delete", &json!({"ids": ["a"]}), &b).unwrap();
        assert_eq!(d, "Delete 1 favorite(s): Alpha (a.test)");
    }

    #[test]
    fn page_html_registers_the_tools() {
        for name in [
            "list_favorites",
            "search_favorites",
            "add_favorite",
            "update_favorite",
            "move_favorites",
            "delete_favorites",
            "find_duplicate_favorites",
            "remove_duplicate_favorites",
            "check_favorite_links",
            "suggest_new_favorites",
            "get_prune_candidates",
            "undo_favorites_change",
            "list_favorite_import_sources",
            "import_favorites",
        ] {
            assert!(
                FAVORITES_HTML.contains(&format!("\"{name}\"")),
                "missing {name}"
            );
        }
    }
}
