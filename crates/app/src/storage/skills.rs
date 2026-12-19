//! Site skill filenames are readable, but the slug alone is not a site identity.
//! Keep the requested scope through the actual read, including the read under
//! the writer lock. Two colliding scopes can both have been opened before either
//! editor saves its first change.
use super::{
    default_app_path_prefix, format_scope_key, read_skill, site_skill_slug,
    site_skills_dir_for_profile, site_tools, skill_lock, split_scope_key, write_profile_file,
};
use std::io;
use std::path::{Path, PathBuf};

const HEADING: &str = "# Site Skill — ";

pub struct SiteSkillPath {
    primary: PathBuf,
    scope: String,
}

pub fn site_skill_path_for_origin(profile_name: &str, scope: &str) -> SiteSkillPath {
    SiteSkillPath::new(&site_skills_dir_for_profile(profile_name), scope)
}

fn valid_scope(scope: &str) -> bool {
    let (origin, prefix) = split_scope_key(scope);
    let Some((scheme, host)) = origin.split_once("://") else {
        return false;
    };
    matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
        && !host.is_empty()
        && !host.contains('@')
        && !scope.chars().any(|c| c.is_control() || c.is_whitespace())
        && format_scope_key(&origin, prefix.as_deref()) == scope
}

fn heading(raw: &str) -> Option<&str> {
    raw.trim_start_matches('\u{feff}')
        .trim_start()
        .lines()
        .next()?
        .trim()
        .strip_prefix(HEADING)
        .map(|s| s.trim().trim_end_matches('/'))
}

fn file_scope(path: &Path, raw: &str) -> Option<String> {
    if let Some(scope) = heading(raw) {
        return valid_scope(scope).then(|| scope.to_string());
    }
    // Older manually edited Markdown can lack a heading. Recognize plain
    // hosts and the existing built-in app names, including Docs migration.
    // Never guess a port, arbitrary path or truncated scope from underscores.
    let slug = path.file_stem()?.to_str()?;
    if slug.len() >= 96 || slug.contains('~') {
        return None;
    }
    let (scheme, tail) = slug.split_once('_')?;
    let scope = if let Some((host, app)) = tail.split_once('_') {
        let candidate = format!("{scheme}://{host}/{app}");
        if default_app_path_prefix(&candidate)? != format!("/{app}") {
            return None;
        }
        candidate
    } else {
        format!("{scheme}://{tail}")
    };
    (valid_scope(&scope) && site_skill_slug(&scope) == slug).then_some(scope)
}

impl SiteSkillPath {
    pub(super) fn new(dir: &Path, scope: &str) -> Self {
        let scope = scope.trim().trim_end_matches('/');
        Self {
            primary: dir.join(format!("{}.md", site_skill_slug(scope))),
            scope: scope.to_string(),
        }
    }

    fn alternate(&self) -> PathBuf {
        // Stable FNV-1a suffix keeps a colliding file discoverable even after
        // the first file is deleted. The exact heading is still authoritative.
        let suffix = self
            .scope
            .to_ascii_lowercase()
            .bytes()
            .fold(0xcbf29ce484222325_u64, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
            });
        self.primary
            .with_file_name(format!("{}~{suffix:016x}.md", site_skill_slug(&self.scope)))
    }

    fn matches(&self, path: &Path, raw: &str) -> bool {
        file_scope(path, raw).is_some_and(|s| s.eq_ignore_ascii_case(&self.scope))
    }

    fn locate(&self) -> io::Result<(PathBuf, Option<String>)> {
        if !valid_scope(&self.scope) {
            return Err(io::Error::other(
                "A valid website scope is required for a site skill.",
            ));
        }
        let first = read_skill(&self.primary)?;
        if let Some(raw) = &first
            && self.matches(&self.primary, raw)
        {
            return Ok((self.primary.clone(), first));
        }
        let alternate = self.alternate();
        let other = read_skill(&alternate)?;
        if let Some(raw) = &other
            && !self.matches(&alternate, raw)
        {
            return Err(io::Error::other(
                "The alternate skill file has no matching site heading.",
            ));
        }
        if first.is_none() && other.is_none() {
            Ok((self.primary.clone(), None))
        } else {
            Ok((alternate, other))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteSkillSummary {
    pub origin: String,
    pub path: PathBuf,
    pub bytes: usize,
    pub content: String,
}

pub struct SiteSkillStore;

impl SiteSkillStore {
    pub fn load(site: &SiteSkillPath) -> Option<String> {
        site.locate().ok()?.1.filter(|s| !s.trim().is_empty())
    }

    pub fn exists_non_empty(site: &SiteSkillPath) -> bool {
        Self::load(site).is_some()
    }

    pub fn save_if_current(
        site: &SiteSkillPath,
        expected: Option<&str>,
        content: &str,
    ) -> io::Result<()> {
        let _lock = skill_lock(&site.primary)?;
        let (path, current) = site.locate()?;
        if current.as_deref().filter(|s| !s.trim().is_empty()) != expected {
            return Err(io::Error::other(
                "Skill changed since editing began. Reopen it before saving.",
            ));
        }
        if content.trim().is_empty() {
            if current.is_some() {
                std::fs::remove_file(path)?;
            }
            return Ok(());
        }
        if !site.matches(&path, content) {
            return Err(io::Error::other(format!(
                "Keep “{HEADING}{}” on the first line.",
                site.scope
            )));
        }
        write_profile_file(&path, content)
    }

    pub fn append_lesson(
        site: &SiteSkillPath,
        origin: &str,
        title: &str,
        rationale: &str,
        rule_markdown: &str,
    ) -> io::Result<String> {
        if !site
            .scope
            .eq_ignore_ascii_case(origin.trim().trim_end_matches('/'))
        {
            return Err(io::Error::other(
                "The requested skill belongs to a different site.",
            ));
        }
        let _lock = skill_lock(&site.primary)?;
        let (path, current) = site.locate()?;
        let base = current.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
            format!(
                "{HEADING}{}\n\nSite-specific DOM notes, state schemas, tool usage tips, and workflows for `{}`.\n",
                site.scope, site.scope
            )
        });
        let next = format!(
            "{}\n\n## {}\n_{}_\n\n{}\n",
            base.trim_end(),
            title.trim(),
            rationale.trim(),
            rule_markdown.trim()
        );
        write_profile_file(&path, &next)?;
        Ok(next)
    }

    pub fn list_for_profile(profile_name: &str) -> Vec<SiteSkillSummary> {
        let dir = site_skills_dir_for_profile(profile_name);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(&path) else {
                continue;
            };
            if content.trim().is_empty() {
                continue;
            }
            let Some(origin) = file_scope(&path, &content) else {
                continue;
            };
            let site = SiteSkillPath::new(&dir, &origin);
            if path != site.primary && path != site.alternate() {
                continue;
            }
            out.push(SiteSkillSummary {
                origin,
                path,
                bytes: content.len(),
                content,
            });
        }
        out.sort_by(|a, b| a.origin.cmp(&b.origin));
        out
    }
}

/// Move only a verified unscoped Docs skill. Leave differing copies in place.
pub(super) fn migrate_docs_skill(dir: &Path, target_scope: &str) -> io::Result<()> {
    let source = SiteSkillPath::new(dir, "https://docs.google.com");
    if !source.primary.try_exists()? {
        return Ok(());
    }
    let target = SiteSkillPath::new(dir, target_scope);
    let _source_lock = skill_lock(&source.primary)?;
    let _target_lock = skill_lock(&target.primary)?;
    let (from, Some(raw)) = source.locate()? else {
        return Ok(());
    };
    let (to, existing) = target.locate()?;
    let updated = if let Some(previous) = heading(&raw) {
        raw.replacen(previous, target_scope, 1)
    } else if to == target.primary {
        raw.clone()
    } else {
        format!("{HEADING}{target_scope}\n\n{raw}")
    };
    if existing.is_none() {
        site_tools::create_file(&to, updated.as_bytes())?;
    }
    if std::fs::read(&to)? == updated.as_bytes() && std::fs::read(&from)? == raw.as_bytes() {
        std::fs::remove_file(from)?;
    } else {
        tracing::warn!(?to, "Kept both differing Google Docs site skills");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!("Ternlet-skills-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn colliding_skills_stay_separate_after_editing_deletion_and_restart() {
        let long = format!("https://example.test/{}", "word".repeat(24));
        let long_left = format!("{long}/one");
        let long_right = format!("{long}/two");
        for (left, right) in [
            ("https://example.test/a/b", "https://example.test/a_b"),
            ("http://example.test:8080", "http://example.test/8080"),
            (long_left.as_str(), long_right.as_str()),
        ] {
            let dir = scratch();
            let a = SiteSkillPath::new(&dir, left);
            let b = SiteSkillPath::new(&dir, right);
            assert_eq!(a.primary, b.primary);
            assert_eq!(SiteSkillStore::load(&a), None);
            assert_eq!(SiteSkillStore::load(&b), None);

            let one = format!("{HEADING}{left}\n\nPrivate to A");
            let two = format!("{HEADING}{right}\n\nPrivate to B");
            let lock = skill_lock(&a.primary).unwrap();
            assert!(SiteSkillStore::save_if_current(&b, None, &two).is_err());
            drop(lock);
            SiteSkillStore::save_if_current(&a, None, &one).unwrap();
            assert_eq!(SiteSkillStore::load(&b), None);
            assert!(SiteSkillStore::save_if_current(&b, None, &one).is_err());
            SiteSkillStore::save_if_current(&b, None, &two).unwrap();
            let appended = SiteSkillStore::append_lesson(&b, right, "B", "why", "more").unwrap();
            assert!(appended.starts_with(&two));
            assert!(!appended.contains("Private to A"));
            assert!(SiteSkillStore::append_lesson(&b, left, "A", "", "crossed").is_err());
            assert!(SiteSkillStore::save_if_current(&b, Some(&two), "").is_err());
            assert_eq!(fs::read_to_string(&a.primary).unwrap(), one);
            SiteSkillStore::save_if_current(&a, Some(&one), "").unwrap();
            let reopened = SiteSkillPath::new(&dir, right);
            assert_eq!(SiteSkillStore::load(&reopened).unwrap(), appended);
            SiteSkillStore::save_if_current(&a, None, &one).unwrap();
            assert_eq!(SiteSkillStore::load(&reopened).unwrap(), appended);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn legacy_docs_and_unknown_headers_do_not_cross_site_scopes() {
        let dir = scratch();
        let docs = "https://docs.google.com/document";
        let target = SiteSkillPath::new(&dir, docs);
        let source = SiteSkillPath::new(&dir, "https://docs.google.com");
        write_profile_file(&source.primary, "original notes").unwrap();
        let lock = skill_lock(&target.primary).unwrap();
        assert!(migrate_docs_skill(&dir, docs).is_err());
        assert_eq!(
            fs::read_to_string(&source.primary).unwrap(),
            "original notes"
        );
        drop(lock);
        migrate_docs_skill(&dir, docs).unwrap();
        assert!(!source.primary.exists());
        assert_eq!(SiteSkillStore::load(&target).unwrap(), "original notes");

        let left = SiteSkillPath::new(&dir, "https://example.test/a/b");
        let right = SiteSkillPath::new(&dir, "https://example.test/a_b");
        write_profile_file(&left.primary, "ambiguous notes").unwrap();
        for site in [&left, &right] {
            assert!(SiteSkillStore::load(site).is_none());
            let text = SiteSkillStore::append_lesson(site, &site.scope, "new", "", "safe").unwrap();
            assert!(!text.contains("ambiguous notes"));
        }
        assert_eq!(
            fs::read_to_string(&left.primary).unwrap(),
            "ambiguous notes"
        );
        write_profile_file(
            &right.alternate(),
            format!("{HEADING}{}\nother", left.scope),
        )
        .unwrap();
        assert!(SiteSkillStore::load(&right).is_none());
        assert!(SiteSkillStore::append_lesson(&right, &right.scope, "new", "", "unsafe").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clearing_site_is_idempotent_and_empty_global_does_not_remove_the_file() {
        let dir = scratch();
        let site = SiteSkillPath::new(&dir, "https://example.test");
        SiteSkillStore::save_if_current(&site, None, "  ").unwrap();
        assert!(!site.primary.exists());
        SiteSkillStore::save_if_current(&site, None, "notes").unwrap();
        SiteSkillStore::save_if_current(&site, Some("notes"), "").unwrap();
        assert!(!site.primary.exists());
        SiteSkillStore::save_if_current(&site, None, "again").unwrap();

        let global = dir.join("global.md");
        let before = super::super::CustomToolSkillStore::load_or_seed(&global);
        assert!(super::super::save_skill_if_current(&global, Some(&before), "\n").is_err());
        assert_eq!(fs::read_to_string(&global).unwrap(), before);
        super::super::save_skill_if_current(&global, Some(&before), "new").unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}
