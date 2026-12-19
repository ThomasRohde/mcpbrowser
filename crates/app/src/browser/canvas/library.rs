//! Local, per-profile installation ledger. Never infer trust from a document
//! title, a slot, the active tab or an imported file. Pin reviewed content so
//! later editor changes do not silently update a running application.
use crate::storage;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(super) const SLOTS: [&str; 3] = ["newTab", "dashboard", "sidebar"];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Grant {
    pub defs: Value,
    pub actions: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Installation {
    pub doc: String,
    pub content: Value,
    pub version: String,
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Data {
    grants: BTreeMap<String, Grant>,
    slots: BTreeMap<String, Installation>,
    // Remember only opaque ids, never the old permissions or their contents.
    #[serde(default)]
    revoked: Vec<String>,
}

#[derive(Default)]
pub(super) struct Library {
    data: Data,
    path: PathBuf,
    damaged: bool,
}

pub(super) fn valid_doc(id: &str) -> bool {
    id.starts_with("c_")
        && (3..=40).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

impl Library {
    pub fn load(settings: &Path) -> Self {
        let path = settings.with_file_name("canvas-apps.json");
        match std::fs::read(&path) {
            Ok(raw) => match serde_json::from_slice::<Data>(&raw) {
                Ok(data) => Self {
                    path,
                    data,
                    damaged: false,
                },
                Err(_) => Self {
                    path,
                    damaged: true,
                    ..Self::default()
                },
            },
            Err(err) => Self {
                path,
                damaged: err.kind() != std::io::ErrorKind::NotFound,
                ..Self::default()
            },
        }
    }

    fn change(&mut self, edit: impl FnOnce(&mut Data)) -> Result<(), String> {
        if self.damaged {
            return Err("Cannot read the Canvas library. The original file is untouched.".into());
        }
        let mut next = self.data.clone();
        edit(&mut next);
        if next.grants.len() > 128 {
            return Err("Revoke an unused connection before adding another.".into());
        }
        storage::save_json(&self.path, &next)
            .map_err(|_| "Could not save your Canvas library. No change was made.")?;
        self.data = next;
        Ok(())
    }

    pub fn slot(&self, slot: &str) -> Option<&Installation> {
        self.data.slots.get(slot)
    }

    pub fn inventory(&self) -> Value {
        json!({"damaged":self.damaged, "slots":self.data.slots.iter().map(|(slot,app)|json!({
            "slot":slot,"doc":app.doc,"title":app.content["title"],"version":app.version,
        })).collect::<Vec<_>>(), "granted":self.data.grants.keys().collect::<Vec<_>>()})
    }

    pub fn access(&self, id: &str, defs: &Value) -> Option<&Grant> {
        self.data.grants.get(id).filter(|g| g.defs == *defs)
    }

    pub fn missing_access(&self, id: &str) -> &'static str {
        if self.data.grants.contains_key(id) {
            "changed"
        } else if self.data.revoked.iter().any(|key| key == id) {
            "revoked"
        } else {
            "required"
        }
    }

    pub fn grant(&mut self, id: &str, defs: &Value, actions: bool) -> Result<(), String> {
        if !valid_doc(id)
            || !defs
                .as_array()
                .is_some_and(|d| !d.is_empty() && d.len() <= 40)
            || defs.to_string().len() > 65536
        {
            return Err("Invalid connection request.".into());
        }
        self.change(|d| {
            d.revoked.retain(|key| key != id);
            d.grants.insert(
                id.to_string(),
                Grant {
                    defs: defs.clone(),
                    actions,
                },
            );
        })
    }

    pub fn revoke(&mut self, id: &str) -> Result<(), String> {
        self.change(|d| {
            if d.grants.remove(id).is_some() {
                d.revoked.insert(0, id.to_owned());
                d.revoked.truncate(128);
            }
        })
    }

    pub fn install(&mut self, slot: &str, id: &str, content: &Value) -> Result<(), String> {
        if !valid_doc(id)
            || !SLOTS.contains(&slot)
            || content["title"].as_str().is_none_or(|s| s.len() > 1024)
            || !content["blocks"]
                .as_array()
                .is_some_and(|v| !v.is_empty() && v.len() <= 2000)
            || content.to_string().len() > 8 * 1024 * 1024
        {
            return Err("Invalid or empty application. Check the document and try again.".into());
        }
        self.change(|d| {
            d.slots.insert(
                slot.to_string(),
                Installation {
                    doc: id.to_string(),
                    content: content.clone(),
                    version: uuid::Uuid::new_v4().to_string(),
                },
            );
        })
    }

    pub fn remove(&mut self, slot: &str) -> Result<(), String> {
        self.change(|d| {
            d.slots.remove(slot);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_grants_and_snapshots_survive_only_here() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let file = dir.join("settings.json");
        let mut lib = Library::load(&file);
        let defs = json!([{"id":"a","live":{"source":"tabs"}}]);
        assert!(lib.grant("../profile", &defs, true).is_err());
        lib.grant("c_work", &defs, false).unwrap();
        assert!(!lib.access("c_work", &defs).unwrap().actions);
        assert!(lib.access("c_import", &defs).is_none());
        assert_eq!(lib.missing_access("c_import"), "required");
        assert_eq!(lib.missing_access("c_work"), "changed");
        assert!(
            lib.access("c_work", &json!([{"id":"a","live":{"source":"favorites"}}]))
                .is_none()
        );
        assert!(
            Library::load(&dir.join("Other/settings.json"))
                .access("c_work", &defs)
                .is_none()
        );
        let mut content = json!({"blocks":[{"id":"a"}],"title":"First"});
        assert!(lib.install("toolbar", "c_work", &content).is_err());
        lib.install("newTab", "c_work", &content).unwrap();
        content["title"] = json!("Later");
        let mut reopened = Library::load(&file);
        assert_eq!(reopened.slot("newTab").unwrap().content["title"], "First");
        reopened.revoke("c_work").unwrap();
        reopened.remove("newTab").unwrap();
        let mut other = Library::load(&file);
        assert!(other.access("c_work", &defs).is_none() && other.slot("newTab").is_none());
        assert_eq!(other.missing_access("c_work"), "revoked");
        other.grant("c_work", &defs, false).unwrap();
        assert!(other.data.revoked.is_empty());
        std::fs::write(&lib.path, "broken").unwrap();
        let mut broken = Library::load(&file);
        assert!(broken.grant("c_work", &defs, true).is_err());
        assert_eq!(std::fs::read_to_string(&lib.path).unwrap(), "broken");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
