//! The offline menu is a hint. Only a fresh session can authorize a choice.
use super::{SessionSelector, SessionSelectorRole};
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

const PERSISTED_ROLES: [SessionSelectorRole; 2] =
    [SessionSelectorRole::Model, SessionSelectorRole::ThinkingLevel];

/// Only model and effort are personal preferences. Never replay a permission,
/// session mode or arbitrary adapter setting when a new chat is opened.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentPreferences(Vec<SessionSelector>);

impl AgentPreferences {
    pub fn from_selectors(selectors: &[SessionSelector]) -> Self {
        let mut saved = Vec::new();
        for role in PERSISTED_ROLES {
            let Some(selector) = selectors.iter().find(|s| s.role == role && !s.is_mode) else {
                continue;
            };
            // Bound adapter-provided metadata written to the profile. Always keep
            // the selected item, even in a very large model catalog.
            let valid = |s: &str| !s.trim().is_empty() && s.len() <= 512 && !s.contains(char::is_control);
            if !valid(&selector.config_id) || !valid(&selector.label) {
                continue;
            }
            let mut menu = SessionSelector {
                config_id: selector.config_id.clone(),
                label: selector.label.clone(),
                role,
                is_mode: false,
                current_id: selector.current_id.clone(),
                choices: Vec::new(),
            };
            for choice in &selector.choices {
                if valid(&choice.id) && valid(&choice.name)
                    && (menu.choices.len() < 255 || choice.id == selector.current_id)
                {
                    menu.choices.push(choice.clone());
                    if menu.choices.len() == 256 {
                        break;
                    }
                }
            }
            if menu.current_name().is_some() {
                saved.push(menu);
            }
        }
        Self(saved)
    }

    pub fn selectors(&self) -> Vec<SessionSelector> {
        Self::from_selectors(&self.0).0
    }

    /// Check the live catalog each time. Selecting a model can replace the
    /// entire effort menu, including its available values.
    pub(super) fn requested<'a>(
        &'a self,
        live: &[SessionSelector],
        role: SessionSelectorRole,
    ) -> Result<Option<&'a SessionSelector>> {
        let Some(saved) = self.0.iter().find(|s| !s.is_mode && s.role == role) else {
            return Ok(None);
        };
        let matching = live.iter().find(|s| {
            !s.is_mode && s.role == role && s.config_id == saved.config_id
                && s.choices.iter().any(|c| c.id == saved.current_id)
        });
        let Some(current) = matching else {
            let what = if role == SessionSelectorRole::Model { "model" } else { "effort" };
            bail!("The saved {what} “{}” is unavailable.", saved.current_name().unwrap_or(&saved.current_id));
        };
        Ok((current.current_id != saved.current_id).then_some(saved))
    }

    pub(super) async fn restore<F, Fut>(
        &self,
        live: &mut Vec<SessionSelector>,
        mut select: F,
    ) -> Result<bool>
    where
        F: FnMut(String, String) -> Fut,
        Fut: Future<Output = Result<Vec<super::SessionConfigOption>>>,
    {
        let mut changed = false;
        for role in PERSISTED_ROLES {
            let Some(saved) = self.requested(live, role)? else {
                continue;
            };
            let options = select(saved.config_id.clone(), saved.current_id.clone()).await?;
            changed = true;
            super::update_selectors(live, &options);
            if self.requested(live, role)?.is_some() {
                bail!("The agent did not accept the saved {}.", saved.label);
            }
        }
        // An effort change may also rebuild the model list.
        if self.requested(live, SessionSelectorRole::Model)?.is_some() {
            bail!("The agent changed the saved model while applying the effort.");
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SessionConfigOption, SessionOptionChoice, extract_session_selectors};
    use agent_client_protocol::v1::schema::SessionConfigSelectOption;

    fn options(model: &str, effort: &str) -> Vec<SessionConfigOption> {
        let option = |id: &str, name: &str, active: &str, choices: &[&str]| {
            SessionConfigOption::select(
                id.to_owned(),
                name,
                active.to_owned(),
                choices.iter().map(|&choice| SessionConfigSelectOption::new(choice.to_owned(), choice)).collect::<Vec<_>>(),
            )
        };
        // This provider changes the effort menu when the model changes.
        let levels: &[&str] = if model == "large" { &["low", "high"] } else { &["low"] };
        vec![
            option("effort", "Effort", effort, levels),
            option("model", "Model", model, &["small", "large"]),
            option("mode", "Mode", "ask", &["ask", "full"]),
            option("extra", "Something else", "off", &["off", "on"]),
        ]
    }

    fn menu(model: &str, effort: &str) -> Vec<SessionSelector> {
        extract_session_selectors(None, Some(&options(model, effort)))
    }

    #[tokio::test]
    async fn applies_model_before_reading_the_new_effort_menu_and_skips_unchanged_values() {
        let saved = AgentPreferences::from_selectors(&menu("large", "high"));
        let mut live = menu("small", "low");
        let mut changes = Vec::new();
        for pass in 0..2 {
            let changed = saved.restore(&mut live, |id, value| {
                let updated = if id == "model" { options("large", "low") } else { options("large", "high") };
                changes.push((id, value));
                std::future::ready(Ok(updated))
            }).await.unwrap();
            assert_eq!(changed, pass == 0);
        }
        assert_eq!(changes, [("model".into(), "large".into()), ("effort".into(), "high".into())]);
        assert_eq!(AgentPreferences::from_selectors(&live), saved);
    }

    #[tokio::test]
    async fn stale_rejected_and_unconfirmed_choices_never_count_as_restored() {
        let saved = AgentPreferences::from_selectors(&menu("large", "high"));
        let mut missing = menu("small", "low");
        missing[1].choices.retain(|c| c.id != "large");
        assert!(saved.restore(&mut missing, |_, _| async {
            panic!("must not send a retired choice");
        }).await.is_err());
        let mut live = menu("small", "low");
        assert!(saved.restore(&mut live, |_, _| async { bail!("rejected") }).await.is_err());
        assert!(saved.restore(&mut live, |_, _| async { Ok(options("small", "low")) }).await.is_err());
        assert_eq!(live, menu("small", "low"));
    }

    #[test]
    fn legacy_effort_aliases_are_distinct_from_permission_or_mode_selectors() {
        let option = |id: &'static str, name: &'static str| {
            SessionConfigOption::select(
                id, name, "default",
                vec![SessionConfigSelectOption::new("default", "Default")],
            )
        };
        let options = [
            option("permissionMode", "Reasoning mode"),
            option("approval_policy", "Model"),
            option("sandbox", "Thinking permissions"),
            option("model_reasoning_effort", "Reasoning Effort"),
        ];
        let live = extract_session_selectors(None, Some(&options));
        let saved = AgentPreferences::from_selectors(&live).selectors();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].config_id, "model_reasoning_effort");
    }

    #[test]
    fn cache_includes_only_known_picks_and_bounds_long_catalogs() {
        let mut source = menu("large", "high");
        source[1].choices = (0..400).map(|id| SessionOptionChoice {
            id: id.to_string(), name: format!("Model {id}"),
        }).collect();
        source[1].current_id = "399".into();
        let saved = AgentPreferences::from_selectors(&source);
        let json = serde_json::to_string(&saved).unwrap();
        assert!(!json.contains("full") && !json.contains("extra"));
        let restored: AgentPreferences = serde_json::from_str(&json).unwrap();
        let cached = restored.selectors();
        assert_eq!(cached.len(), 2);
        assert_eq!(cached[0].choices.len(), 256);
        assert_eq!(cached[0].current_name(), Some("Model 399"));
        assert_eq!(cached[1].current_name(), Some("high"));
        source[0].is_mode = true;
        source[1].current_id = "missing".into();
        assert!(AgentPreferences::from_selectors(&source).selectors().is_empty());
    }
}
