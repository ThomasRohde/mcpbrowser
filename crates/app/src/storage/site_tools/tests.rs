use super::*;
use serde_json::json;

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("ternlet-tools-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn legacy(&self, packs: Vec<Value>) -> Vec<u8> {
        let bytes = serde_json::to_vec(&json!({"packs": packs})).unwrap();
        fs::write(self.0.join("custom-tools.json"), &bytes).unwrap();
        bytes
    }

    fn site(&self, name: &str) -> PathBuf {
        self.0.join("tools/sites").join(format!("{name}.json"))
    }

    fn load(&self) -> ProfileTools {
        ProfileTools::load(&self.0)
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const A: &str = "https://github.com";
const B: &str = "https://www.youtube.com";

fn pack(scope: &str) -> Value {
    let (origin, path) = super::super::split_scope_key(scope);
    json!({
        "origin": origin, "pathPrefix": path, "createdBy": "Claude Code",
        "createdAt": "2025-11-29T01:23:45.123Z", "updatedAt": "2026-01-03T08:29:00+02:00",
        "mode": "useCustom", "preferCustom": false,
        "tools": [{
            "name": "inspect", "description": "Résumé 🐦", "code": "const v = args.n;\nreturn {v};",
            "inputSchema": {"type":"object", "properties":{"n":{"type":"number"}}, "required":["n"]},
            "annotations": {"title":"Inspect", "readOnlyHint":true, "destructiveHint":false}
        }]
    })
}

fn tool(name: &str) -> CustomToolSpec {
    let mut t = parse_pack(&pack(A)).unwrap().tools.remove(0);
    t.name = name.to_string();
    t
}

#[test]
fn splits_packs_losslessly_and_preserves_opaque_metadata_on_edits() {
    let p = Profile::new();
    let mut github = pack(A);
    github["mode"] = json!("preferNative");
    github["permissions"] = json!({"read":["repo"]});
    github["tools"][0]["outputSchema"] = json!({"type":"object"});
    github["tools"][0]["annotations"]["extra"] = json!("preserve");
    let mut youtube = pack(B);
    youtube["preferCustom"] = json!(true);
    let source = p.legacy(vec![github.clone(), youtube.clone()]);
    let mut sites = p.load();
    assert_eq!(sites.packs.len(), 2);
    let path = p.site("https_github.com");
    assert_eq!(read_json(&path).unwrap(), github);
    assert!(fs::read_to_string(&path).unwrap().contains("\n  \""));
    assert_eq!(
        read_json(&p.site("https_www.youtube.com")).unwrap(),
        youtube
    );
    assert_eq!(fs::read(p.0.join("custom-tools.json.bak")).unwrap(), source);
    assert!(!p.0.join("custom-tools.json").exists());
    assert!(!sites.get(A).unwrap().use_custom(false));
    assert!(sites.get(B).unwrap().use_custom(true));
    sites.set_mode(A, SiteToolMode::UseCustom).unwrap();
    let changed = read_json(&path).unwrap();
    assert_eq!(changed["permissions"], github["permissions"]);
    assert_eq!(changed["tools"], github["tools"]);
    assert_eq!(changed["createdAt"], github["createdAt"]);
    assert!(p.load().get(A).unwrap().use_custom(true));
    let mut replacement = tool("inspect");
    replacement.annotations = Default::default();
    sites
        .upsert_tools(A, "agent", vec![replacement], true)
        .unwrap();
    let saved = p.load();
    assert_eq!(
        saved.get(A).unwrap().tools[0].annotations.read_only_hint,
        None
    );
}

#[test]
fn google_scope_inference_and_explicit_prefixes_keep_their_own_files_and_skill() {
    let p = Profile::new();
    let mut docs = pack("https://docs.google.com");
    docs["tools"][0]["name"] = json!("get_doc_state");
    docs["tools"][0]["code"] = json!("return document.querySelector('.kix-appview-editor');");
    let sheets = pack("https://docs.google.com/spreadsheets");
    p.legacy(vec![
        sheets.clone(),
        docs,
        pack(A),
        pack("https://github.com/org"),
        pack("https://github.com/org/repo"),
    ]);
    let skill = p.0.join("skills/sites/https_docs.google.com.md");
    super::super::write_profile_file(&skill, "# Site Skill — https://docs.google.com\nNotes")
        .unwrap();
    let sites = p.load();
    assert_eq!(sites.packs.len(), 5);
    assert_eq!(
        read_json(&p.site("https_docs.google.com_spreadsheets")).unwrap(),
        sheets
    );
    assert_eq!(
        read_json(&p.site("https_docs.google.com_document")).unwrap()["pathPrefix"],
        "/document"
    );
    assert!(!skill.exists());
    assert_eq!(
        fs::read_to_string(skill.with_file_name("https_docs.google.com_document.md")).unwrap(),
        "# Site Skill — https://docs.google.com/document\nNotes"
    );
    assert_eq!(
        sites
            .match_url("https://docs.google.com/spreadsheets/d/id")
            .unwrap()
            .tools[0]
            .name,
        "inspect"
    );
    assert_eq!(
        sites
            .match_url("https://docs.google.com/document/d/id")
            .unwrap()
            .tools[0]
            .name,
        "get_doc_state"
    );
    let restarted = p.load();
    assert_eq!(
        restarted
            .match_url("https://github.com/org/repo/issues")
            .unwrap()
            .path_prefix
            .as_deref(),
        Some("/org/repo")
    );
    assert_eq!(
        restarted
            .match_url("https://github.com/organic")
            .unwrap()
            .path_prefix,
        None
    );
}

#[test]
fn resumes_partial_migration_without_rewriting_or_reimporting_deleted_tools() {
    let p = Profile::new();
    let source = p.legacy(vec![pack(A), pack(B)]);
    let site = p.site("https_github.com");
    let compact = serde_json::to_vec(&pack(A)).unwrap();
    super::super::write_profile_file(&site, &compact).unwrap();
    fs::write(site.with_extension("orphan.tmp"), b"partial").unwrap();
    fs::write(p.0.join("custom-tools.json.bak"), b"previous backup").unwrap();
    let mut sites = p.load();
    assert_eq!(fs::read(&site).unwrap(), compact);
    assert_eq!(
        fs::read(p.0.join("custom-tools.json.bak")).unwrap(),
        b"previous backup"
    );
    assert_eq!(
        fs::read(p.0.join("custom-tools.json.1.bak")).unwrap(),
        source
    );
    assert_eq!(sites.packs.len(), 2);
    assert!(sites.delete(A, Some("inspect")).unwrap());
    assert!(!site.exists());
    for _ in 0..2 {
        let after = p.load();
        assert_eq!(after.packs.len(), 1);
        assert!(after.get(A).is_none());
        assert!(after.get(B).is_some());
    }
}

#[test]
fn conflicting_site_wins_without_losing_legacy_source_and_retry_verifies_every_pack() {
    let p = Profile::new();
    let bytes = p.legacy(vec![pack(A), pack(B)]);
    let mut newer = pack(A);
    newer["updatedAt"] = json!("2026-07-01T00:00:00Z");
    newer["tools"][0]["code"] = json!("return 'newer';");
    let site = p.site("https_github.com");
    save_json(&site, &newer).unwrap();
    let mut loaded = p.load();
    assert_eq!(loaded.get(A).unwrap().tools[0].code, "return 'newer';");
    assert_eq!(read_json(&site).unwrap(), newer);
    assert!(loaded.get(B).is_some());
    assert!(loaded.delete(A, None).is_err());
    assert_eq!(fs::read(p.0.join("custom-tools.json")).unwrap(), bytes);
    assert!(!p.0.join("custom-tools.json.bak").exists());
    fs::rename(&site, p.0.join("conflict.json")).unwrap();
    assert_eq!(p.load().packs.len(), 2);
    assert_eq!(fs::read(p.0.join("custom-tools.json.bak")).unwrap(), bytes);
}

#[test]
fn slug_collisions_survive_restart_and_deleting_the_unsuffixed_site() {
    let p = Profile::new();
    let left = "https://github.com/one/two";
    let right = "https://github.com/one_two";
    assert_eq!(site_skill_slug(left), site_skill_slug(right));
    p.legacy(vec![pack(left), pack(right)]);
    assert_eq!(p.load().packs.len(), 2);
    let mut sites = p.load();
    sites.delete(left, None).unwrap();
    sites
        .upsert_tools(right, "agent", vec![tool("new")], false)
        .unwrap();
    assert!(!p.site("https_github.com_one_two").exists());
    assert!(p.site("https_github.com_one_two-2").exists());
    let mut reloaded = p.load();
    assert_eq!(reloaded.get(right).unwrap().tools.len(), 2);
    assert!(reloaded.get(left).is_none());
    reloaded
        .upsert_tools(left, "agent", vec![tool("left")], false)
        .unwrap();
    assert_eq!(p.load().packs.len(), 2);
}

#[test]
fn malformed_destination_is_isolated_and_never_clobbered() {
    let p = Profile::new();
    let bad = p.site("https_github.com");
    super::super::write_profile_file(&bad, b"{").unwrap();
    save_json(&p.site("https_www.youtube.com"), &pack(B)).unwrap();
    let mut sites = p.load();
    assert!(sites.get(A).is_none());
    assert!(sites.get(B).is_some());
    assert!(
        sites
            .upsert_tools(A, "agent", vec![tool("test")], false)
            .is_err()
    );
    sites
        .upsert_tools(B, "agent", vec![tool("more")], false)
        .unwrap();
    assert_eq!(p.load().get(B).unwrap().tools.len(), 2);
    p.legacy(vec![pack(A)]);
    assert!(p.load().get(A).is_some());
    assert!(p.0.join("custom-tools.json").exists());
    assert_eq!(fs::read(&bad).unwrap(), b"{");
    assert!(!p.site("https_github.com-2").exists());
    fs::rename(&bad, p.0.join("unreadable.json")).unwrap();
    assert_eq!(p.load().packs.len(), 2);
    assert!(p.0.join("custom-tools.json.bak").exists());
}

#[test]
fn migration_write_failure_keeps_legacy_tools_available_and_retries() {
    let p = Profile::new();
    let blocked = p.0.join("tools");
    fs::write(&blocked, "blocked").unwrap();
    let original = p.legacy(vec![pack(A), pack(B)]);
    let mut sites = p.load();
    assert_eq!(sites.packs.len(), 2);
    assert!(sites.delete(A, None).is_err());
    assert!(sites.get(A).is_some());
    assert_eq!(fs::read(p.0.join("custom-tools.json")).unwrap(), original);
    assert!(!p.0.join("custom-tools.json.bak").exists());
    fs::remove_file(blocked).unwrap();
    assert_eq!(p.load().packs.len(), 2);
    assert_eq!(
        fs::read(p.0.join("custom-tools.json.bak")).unwrap(),
        original
    );
}

#[test]
fn rejected_changes_leave_disk_and_in_memory_matcher_intact() {
    let p = Profile::new();
    let mut sites = p.load();
    let blocked = p.0.join("tools");
    fs::write(&blocked, "blocked").unwrap();
    assert!(
        sites
            .upsert_tools(A, "agent", vec![tool("test")], false)
            .is_err()
    );
    assert!(sites.get(A).is_none());
    fs::remove_file(blocked).unwrap();
    sites
        .upsert_tools(A, "agent", vec![tool("test")], false)
        .unwrap();
    let mut stale = p.load();
    sites
        .upsert_tools(A, "agent", vec![tool("more")], false)
        .unwrap();
    assert!(stale.delete(A, None).is_err());
    assert_eq!(p.load().get(A).unwrap().tools.len(), 2);
    let path = p.site("https_github.com");
    fs::write(&path, "{bad").unwrap();
    assert!(sites.set_mode(A, SiteToolMode::PreferNative).is_err());
    assert!(sites.delete(A, None).is_err());
    assert_eq!(sites.get(A).unwrap().mode, SiteToolMode::UseCustom);
    assert_eq!(fs::read_to_string(path).unwrap(), "{bad");
}

#[test]
fn independent_updates_deletes_and_preferences_stay_with_their_profile() {
    let p = Profile::new();
    let other = Profile::new();
    let mut sites = p.load();
    sites
        .upsert_tools(A, "agent", vec![tool("x"), tool("y")], false)
        .unwrap();
    sites
        .upsert_tools(B, "agent", vec![tool("inspect")], false)
        .unwrap();
    other
        .load()
        .upsert_tools(A, "other", vec![tool("other")], true)
        .unwrap();
    let path = p.site("https_www.youtube.com");
    let bytes = fs::read(&path).unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let mut x = tool("x");
    x.code = "return 43;".to_string();
    sites.upsert_tools(A, "agent", vec![x], false).unwrap();
    sites.delete(A, Some("y")).unwrap();
    let mut restarted = p.load();
    let a = restarted.get(A).unwrap();
    assert_eq!(a.tools.len(), 1);
    assert_eq!(a.tools[0].code, "return 43;");
    restarted.delete(A, Some("x")).unwrap();
    assert!(!p.site("https_github.com").exists());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    assert_eq!(other.load().get(A).unwrap().tools[0].name, "other");
    restarted.set_mode(B, SiteToolMode::PreferNative).unwrap();
    restarted.delete(B, Some("inspect")).unwrap();
    let mut again = p.load();
    assert_eq!(again.get(B).unwrap().mode, SiteToolMode::PreferNative);
    assert!(again.get(B).unwrap().tools.is_empty());
    again.delete(B, None).unwrap();
    assert!(!path.exists());
    assert!(p.load().packs.is_empty());
}

#[test]
fn broken_combined_file_and_invalid_entries_never_get_backed_up_as_complete() {
    let p = Profile::new();
    save_json(&p.site("https_github.com"), &pack(A)).unwrap();
    let old = p.0.join("custom-tools.json");
    for broken in ["{", "{}", r#"{"packs":null}"#] {
        fs::write(&old, broken).unwrap();
        assert_eq!(p.load().packs.len(), 1);
        assert_eq!(fs::read_to_string(&old).unwrap(), broken);
        assert!(!p.0.join("custom-tools.json.bak").exists());
    }
    let bytes = p.legacy(vec![json!({"origin": "broken"}), pack(B)]);
    assert_eq!(p.load().packs.len(), 2);
    assert_eq!(fs::read(&old).unwrap(), bytes);
    assert!(!p.0.join("custom-tools.json.bak").exists());
}

#[test]
fn publishing_never_overwrites_a_destination_created_by_another_writer() {
    let p = Profile::new();
    let file = p.0.join("occupied");
    fs::write(&file, b"newer").unwrap();
    assert!(create_file(&file, b"older").is_err());
    assert_eq!(fs::read(&file).unwrap(), b"newer");
    assert_eq!(fs::read_dir(&p.0).unwrap().count(), 1);
}

#[test]
fn permissions_outlive_the_last_tool_but_not_explicit_site_deletion() {
    let p = Profile::new();
    let mut scoped = pack(A);
    scoped["permissions"] = json!({"read":["repo"]});
    p.legacy(vec![scoped]);
    p.load().delete(A, Some("inspect")).unwrap();
    let path = p.site("https_github.com");
    let empty = read_json(&path).unwrap();
    assert_eq!(empty["permissions"], json!({"read":["repo"]}));
    assert_eq!(empty["tools"], json!([]));
    let mut loaded = p.load();
    assert!(!loaded.get(A).unwrap().use_custom(false));
    loaded.delete(A, None).unwrap();
    assert!(!path.exists());
}

#[test]
fn google_skill_failure_never_discards_source_and_retries_with_the_scoped_pack() {
    let p = Profile::new();
    let mut docs = pack("https://docs.google.com");
    docs["tools"][0]["code"] = json!("return document.querySelector('.kix-appview-editor');");
    p.legacy(vec![docs]);
    let dir = p.0.join("skills/sites");
    let old = dir.join("https_docs.google.com.md");
    let new = dir.join("https_docs.google.com_document.md");
    fs::create_dir_all(&new).unwrap();
    fs::write(&old, "private notes").unwrap();
    let first = p.load();
    assert!(first.get("https://docs.google.com/document").is_some());
    assert_eq!(fs::read_to_string(&old).unwrap(), "private notes");
    assert!(p.0.join("custom-tools.json").is_file());
    fs::remove_dir(&new).unwrap();
    assert_eq!(p.load().packs.len(), 1);
    assert_eq!(fs::read_to_string(&new).unwrap(), "private notes");
    assert!(p.0.join("custom-tools.json.bak").is_file());
}
