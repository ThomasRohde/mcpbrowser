//! Protect against a stale proposal even when its approval arrives long after
//! another tab changed the pack. File-level compare/replace is in ProfileTools.
//! Independent named additions merge, replacing a pack conflicts with any edit.
//! Deletions leave a revision behind until all older turns have been retired.
use super::*;

#[derive(Default)]
pub(super) struct ToolVersions {
    revision: u64,
    changes: Vec<Change>,
}

struct Change {
    revision: u64,
    scope: String,
    names: Option<Vec<String>>,
    turn: Option<Uuid>,
}

impl ToolVersions {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn record(&mut self, scope: &str, names: Option<Vec<String>>, turn: Option<Uuid>) {
        self.revision += 1;
        self.changes.push(Change {
            revision: self.revision,
            scope: scope.to_owned(),
            names,
            turn,
        });
    }

    fn conflicts(
        &self,
        scope: &str,
        names: Option<&[&str]>,
        turn: Option<(Uuid, u64)>,
        offered: u64,
    ) -> bool {
        self.changes
            .iter()
            .rev()
            .take_while(|c| c.revision > turn.map_or(offered, |(_, rev)| rev))
            .any(|c| {
                let own_earlier_change =
                    turn.is_some_and(|(id, _)| Some(id) == c.turn && c.revision <= offered);
                !own_earlier_change
                    && c.scope.eq_ignore_ascii_case(scope)
                    && names
                        .zip(c.names.as_ref())
                        .is_none_or(|(proposed, changed)| {
                            changed.iter().any(|name| proposed.contains(&name.as_str()))
                        })
            })
    }
}

impl BrowserApp {
    pub(super) fn record_tool_change(
        &mut self,
        scope: &str,
        names: Option<Vec<String>>,
        stamp: Option<mcp_hub::TurnStamp>,
    ) {
        let turn = stamp
            .and_then(|t| self.agents.owner(t))
            .and_then(|id| self.agents[id].task.as_ref().map(|t| t.turn));
        self.tool_versions.record(scope, names, turn);
        let oldest = self
            .agents
            .sessions
            .values()
            .filter_map(|s| s.task.as_ref().map(|t| t.tool_revision))
            .chain(self.pending_approvals.iter().map(|p| p.revision))
            .min()
            .unwrap_or(self.tool_versions.revision);
        self.tool_versions.changes.retain(|c| c.revision > oldest);
    }

    pub(super) fn stale_proposal(&self, request: &PendingApproval) -> bool {
        let task = request
            .turn
            .and_then(|stamp| self.agents.owner(stamp))
            .and_then(|id| self.agents[id].task.as_ref())
            .map(|t| (t.turn, t.tool_revision));
        let names = match &request.action {
            PendingApprovalAction::SaveCustomTools {
                replace_all, tools, ..
            } => (!replace_all).then(|| {
                tools
                    .iter()
                    .map(|tool| tool.name.as_str())
                    .collect::<Vec<_>>()
            }),
            PendingApprovalAction::DeleteCustomTools { tool_name, .. } => {
                tool_name.as_deref().map(|name| vec![name])
            }
            PendingApprovalAction::WebMcp { registration, .. }
                if registration.source.is_custom() =>
            {
                return self.tool_versions.conflicts(
                    &request.origin,
                    Some(&[registration.name.as_str()]),
                    None,
                    request.revision,
                );
            }
            _ => return false,
        };
        self.tool_versions
            .conflicts(&request.origin, names.as_deref(), task, request.revision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn disjoint_additions_merge_but_stale_replacements_and_resurrections_are_rejected() {
        let mut v = ToolVersions::default();
        let a = (Uuid::new_v4(), v.revision());
        let b = (Uuid::new_v4(), v.revision());
        v.record("https://a.test", Some(vec!["read".into()]), Some(a.0));
        assert!(!v.conflicts("https://b.test", None, Some(b), 0));
        assert!(!v.conflicts("https://a.test", Some(&["find"]), Some(b), 0));
        assert!(v.conflicts("https://a.test", Some(&["read"]), Some(b), 1));
        assert!(v.conflicts("https://a.test", None, Some(b), 1));
        assert!(v.conflicts("https://a.test", None, None, 0));
        assert!(!v.conflicts("https://a.test", Some(&["read"]), Some(a), 1));
        assert!(v.conflicts("https://a.test", Some(&["read"]), Some(a), 0));
        v.record("https://a.test", None, None);
        assert!(v.conflicts("https://a.test", Some(&["read"]), Some(a), 2));
        assert!(v.conflicts("https://a.test", Some(&["find"]), Some(b), 2));
        assert!(!v.conflicts("https://a.test", None, Some((Uuid::new_v4(), 2)), 2));
    }
}
