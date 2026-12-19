//! Per-profile storage for AI-authored tools. The scope inside a pack owns
//! the file. Slugs are only filenames, never identities or URL match keys.
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde_json::Value;
use webmcp_protocol::CustomToolSpec;

use super::{
    CustomToolStore, SiteCustomToolPack, SiteToolMode, atomic_write, origin_from_url, save_json,
    site_skill_slug,
};

// Unlike std::fs::rename, never replace a destination created between checking
// and publishing. Source and destination are always in the same directory.
#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use windows::{Win32::Storage::FileSystem::MoveFileW, core::HSTRING};
    let from = HSTRING::from(from.as_os_str());
    let to = HSTRING::from(to.as_os_str());
    // SAFETY: both UTF-16 buffers are alive and nul-terminated for the call.
    unsafe { MoveFileW(&from, &to) }.map_err(|_| io::Error::last_os_error())
}

#[cfg(not(windows))]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

pub(super) fn create_file(path: &Path, data: &[u8]) -> io::Result<()> {
    atomic_write(path, data, |temp| move_new(temp, path))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

fn parse_pack(raw: &Value) -> io::Result<SiteCustomToolPack> {
    let pack: SiteCustomToolPack = serde_json::from_value(raw.clone())?;
    if origin_from_url(&pack.origin) != pack.origin.trim_end_matches('/')
        || pack.origin.is_empty()
        || pack
            .path_prefix
            .as_deref()
            .is_some_and(|p| p.split('/').any(|s| s.trim() == ".."))
    {
        return Err(invalid("Invalid custom tool scope"));
    }
    Ok(pack)
}

fn read_json(path: &Path) -> io::Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

struct SiteFile {
    path: PathBuf,
    // Preserve extension fields and check for external edits before replacing a file.
    raw: Value,
}

pub struct ProfileTools {
    store: CustomToolStore,
    dir: PathBuf,
    files: BTreeMap<String, SiteFile>,
    // Don't report successful edits that an outstanding migration or duplicate
    // file could undo on restart.
    protected: BTreeSet<String>,
}

// Expose the existing matcher read-only. Mutations must go through edit().
impl std::ops::Deref for ProfileTools {
    type Target = CustomToolStore;
    fn deref(&self) -> &Self::Target {
        &self.store
    }
}

impl ProfileTools {
    pub fn load(profile: &Path) -> Self {
        let mut sites = Self {
            store: CustomToolStore::default(),
            dir: profile.join("tools").join("sites"),
            files: BTreeMap::new(),
            protected: BTreeSet::new(),
        };
        let legacy = profile.join("custom-tools.json");
        let migrating = legacy.try_exists().unwrap_or(true);
        let lock = migrating.then(|| sites.lock());
        let scan = sites.scan();
        if let Err(error) = &scan {
            tracing::warn!(%error, dir = ?sites.dir, "Could not enumerate all custom tool files");
        }
        if let Some(lock) = lock {
            let ready = scan.and(lock);
            if let Err(error) = sites.migrate(profile, &legacy, ready) {
                tracing::warn!(%error, ?legacy, "Custom tool migration incomplete; original retained for retry");
            }
        }
        sites.store.packs.sort_by_key(|p| p.scope_key());
        sites
    }

    // Serialize migration and read/compare/write across Ternlet processes.
    fn lock(&self) -> io::Result<File> {
        fs::create_dir_all(&self.dir)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.parent().unwrap().join(".lock"))?;
        lock.try_lock()?;
        Ok(lock)
    }

    fn scan(&mut self) -> io::Result<()> {
        let entries = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            other => other?,
        };
        let mut paths = Vec::new();
        let mut failure = None;
        for entry in entries {
            match entry {
                Ok(entry) => {
                    let path = entry.path();
                    if path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                    {
                        paths.push(path);
                    }
                }
                Err(error) => failure = Some(error),
            }
        }
        paths.sort();
        for path in paths {
            let loaded = read_json(&path).and_then(|raw| Ok((parse_pack(&raw)?, raw)));
            match loaded {
                Ok((pack, raw)) => {
                    let key = pack.scope_key().to_ascii_lowercase();
                    if self.files.contains_key(&key) {
                        tracing::warn!(?path, %key, "Duplicate tool scope; keeping the first file read-only");
                        self.protected.insert(key);
                        continue;
                    }
                    self.files.insert(key, SiteFile { path, raw });
                    self.store.packs.push(pack);
                }
                Err(error) => tracing::warn!(%error, ?path, "Skipping unreadable custom tool file"),
            }
        }
        failure.map_or(Ok(()), Err)
    }

    fn create_site(&self, key: &str, raw: &Value) -> io::Result<SiteFile> {
        let slug = site_skill_slug(key);
        let mut path = self.dir.join(format!("{slug}.json"));
        let mut suffix = 2;
        while path.try_exists()? {
            // Only a *known different* scope is a slug collision. Never guess
            // that a malformed file belongs to a different site.
            let other = parse_pack(&read_json(&path)?)?;
            if other.scope_key().eq_ignore_ascii_case(key) {
                return Err(invalid(
                    "Site file appeared since startup; reload before editing",
                ));
            }
            path = self.dir.join(format!("{slug}-{suffix}.json"));
            suffix += 1;
        }
        create_file(&path, &serde_json::to_vec_pretty(raw)?)?;
        Ok(SiteFile {
            path,
            raw: raw.clone(),
        })
    }

    fn migrate(&mut self, profile: &Path, legacy: &Path, lock: io::Result<File>) -> io::Result<()> {
        let bytes = fs::read(legacy)?;
        let combined: Value = serde_json::from_slice(&bytes)?;
        let entries = combined["packs"]
            .as_array()
            .ok_or_else(|| invalid("Expected a packs array"))?;
        let mut old = CustomToolStore::default();
        let mut originals = Vec::new();
        let mut incomplete = lock.is_err();
        if let Err(error) = &lock {
            tracing::warn!(%error, "Cannot safely write site files; loading legacy tools in memory");
        }
        for (index, raw) in entries.iter().enumerate() {
            match parse_pack(raw) {
                Ok(pack) => {
                    old.packs.push(pack);
                    originals.push(raw.clone());
                }
                Err(error) => {
                    tracing::warn!(%error, index, "Invalid legacy tool pack");
                    incomplete = true;
                }
            }
        }
        // Keep the original JSON paired with each typed pack, including fields
        // an older or newer authoring agent may have added.
        let skills = profile.join("skills/sites");
        if let Err(error) =
            old.migrate_legacy_multi_app_packs(lock.is_ok().then_some(skills.as_path()))
        {
            tracing::warn!(%error, "Could not migrate companion site skill");
            incomplete = true;
        }

        let mut expected = BTreeMap::new();
        for (pack, mut raw) in old.packs.into_iter().zip(originals) {
            let scope = pack.scope_key();
            let key = scope.to_ascii_lowercase();
            if let Some(prefix) = &pack.path_prefix {
                raw["pathPrefix"] = Value::String(prefix.clone());
            }
            if self.protected.contains(&key) || expected.contains_key(&key) {
                tracing::warn!(%scope, "Ambiguous tool scope; keeping the original");
                incomplete = true;
            }
            if !self.files.contains_key(&key) && self.store.get(&scope).is_none() {
                self.store.packs.push(pack);
                if lock.is_ok() {
                    match self.create_site(&key, &raw) {
                        Ok(file) => {
                            self.files.insert(key.clone(), file);
                        }
                        Err(error) => {
                            tracing::warn!(%error, %scope, "Could not migrate site tools");
                            incomplete = true;
                        }
                    }
                }
            }
            expected.insert(key, raw);
        }
        // Re-read every destination after the last write. A prior interrupted
        // run is accepted only when the complete original pack matches.
        for (key, raw) in &expected {
            let Some(file) = self.files.get(key) else {
                incomplete = true;
                continue;
            };
            if !read_json(&file.path).is_ok_and(|saved| saved == *raw) {
                tracing::warn!(path = ?file.path, %key, "Conflicting or unverifiable site file; left unchanged");
                incomplete = true;
            }
        }
        if !incomplete {
            match backup(legacy, &bytes) {
                Ok(()) => return Ok(()),
                Err(error) => tracing::warn!(%error, "Could not back up combined custom tools"),
            }
        }
        self.protected.extend(expected.into_keys());
        Err(invalid(
            "Unverified migration; legacy scopes are read-only until retry",
        ))
    }
    pub fn upsert_tools(
        &mut self,
        scope: &str,
        author: &str,
        tools: Vec<CustomToolSpec>,
        replace_all: bool,
    ) -> io::Result<usize> {
        self.edit(scope, |store| {
            store.upsert_tools(scope, author, tools, replace_all)
        })
    }

    pub fn set_mode(&mut self, scope: &str, mode: SiteToolMode) -> io::Result<bool> {
        self.edit(scope, |store| store.set_mode(scope, mode))
    }

    pub fn delete(&mut self, scope: &str, tool: Option<&str>) -> io::Result<bool> {
        self.edit(scope, |store| store.delete(scope, tool))
    }

    fn edit<T>(
        &mut self,
        scope: &str,
        change: impl FnOnce(&mut CustomToolStore) -> T,
    ) -> io::Result<T> {
        // Stage only this scope. Publish to the in-memory matcher after the
        // corresponding disk operation succeeds, never on a failed approval.
        let before = self.store.get(scope);
        let mut staged = CustomToolStore {
            packs: before.cloned().into_iter().collect(),
        };
        let result = change(&mut staged);
        let after = staged.packs.pop();
        if after.as_ref() == before {
            return Ok(result);
        }
        let key = before
            .or(after.as_ref())
            .unwrap()
            .scope_key()
            .to_ascii_lowercase();
        if self.protected.contains(&key) {
            return Err(invalid(
                "Resolve the pending tool migration or duplicate site file and restart",
            ));
        }
        let _lock = self.lock()?;
        let existing = self.files.get(&key);
        if let Some(file) = existing {
            if read_json(&file.path)? != file.raw {
                return Err(invalid(
                    "Site tools changed on disk; restart before editing",
                ));
            }
        }
        match after {
            Some(pack) => {
                let mut raw = serde_json::to_value(&pack)?;
                let file = if let Some(file) = existing {
                    retain_extensions(&mut raw, &file.raw);
                    save_json(&file.path, &raw)?;
                    SiteFile {
                        path: file.path.clone(),
                        raw,
                    }
                } else {
                    self.create_site(&key, &raw)?
                };
                self.files.insert(key.clone(), file);
                if let Some(pos) = self
                    .store
                    .packs
                    .iter()
                    .position(|p| p.scope_key().eq_ignore_ascii_case(&key))
                {
                    self.store.packs[pos] = pack;
                } else {
                    self.store.packs.push(pack);
                    self.store.packs.sort_by_key(|p| p.scope_key());
                }
            }
            None => {
                let file = existing.ok_or_else(|| invalid("Missing tool file"))?;
                fs::remove_file(&file.path)?;
                self.files.remove(&key);
                self.store
                    .packs
                    .retain(|p| !p.scope_key().eq_ignore_ascii_case(&key));
            }
        }
        Ok(result)
    }
}

// Preserve opaque site/tool metadata on subsequent edits. Match tools by
// name, since an upsert can sort the list or remove individual tools.
fn retain_extensions(next: &mut Value, original: &Value) {
    fn copy_missing(next: &mut Value, original: &Value) {
        if let (Some(next), Some(old)) = (next.as_object_mut(), original.as_object()) {
            for (key, value) in old {
                if !next.contains_key(key) {
                    next.insert(key.clone(), value.clone());
                }
            }
        }
    }
    // Keep the original precision and offset even though the matcher uses UTC.
    next["createdAt"] = original["createdAt"].clone();
    if let (Some(tools), Some(old)) = (next["tools"].as_array_mut(), original["tools"].as_array()) {
        for tool in tools {
            if let Some(prior) = old.iter().find(|t| t["name"] == tool["name"]) {
                copy_missing(tool, prior);
                // Only carry forward unknown annotations. A replacement can
                // deliberately remove a previously known read-only hint.
                let known: webmcp_protocol::ToolAnnotations =
                    serde_json::from_value(prior["annotations"].clone()).unwrap_or_default();
                let known = serde_json::to_value(known).unwrap();
                if let Some(fields) = prior["annotations"].as_object() {
                    for (name, value) in fields {
                        if known.get(name).is_none() {
                            tool["annotations"][name] = value.clone();
                        }
                    }
                }
            }
        }
    }
}

fn backup(legacy: &Path, original: &[u8]) -> io::Result<()> {
    if fs::read(legacy)? != original {
        return Err(invalid("Combined custom tools changed during migration"));
    }
    let mut path = legacy.with_file_name("custom-tools.json.bak");
    let mut suffix = 1;
    while path.try_exists()? {
        path = legacy.with_file_name(format!("custom-tools.json.{suffix}.bak"));
        suffix += 1;
    }
    move_new(legacy, &path)
}

#[cfg(test)]
mod tests;
