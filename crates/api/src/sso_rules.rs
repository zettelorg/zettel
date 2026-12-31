//! Rules about groups of the sign-in provider that admins of the server set in the browser.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::newtypes::is_forbidden;
use crate::parts::wire_list;
use crate::text::wire_text;
use crate::{
    DisplayName, GroupEffect, GroupFill, GroupName, GroupRule, InviteRole, SsoRuleId, Timestamp,
    UserId, WorkspaceName, WorkspaceRole, WorkspaceSlug,
};

wire_text! {
    /// A group of the provider, letter by letter as it is written there. `*` is everyone who signs in.
    #[derive(Debug)]
    ProviderGroup {
        what: "group of the provider",
        rule: "characters on one line",
        format: "single-line",
        chars: 1..=500,
        normalize: |raw| raw.trim().to_owned(),
        accept: |text| !text.chars().any(is_forbidden),
        read: as_str,
        typescript: (type = "string"),
    }
}

/// What a rule gives the people in a group of the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "gives", rename_all = "snake_case")]
pub enum SsoRule {
    /// A place in a workspace.
    Workspace { rule: GroupRule },
    /// A place in a group of a workspace.
    Group { rule: GroupFill },
}

impl std::fmt::Display for SsoRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Workspace { rule } => rule.fmt(f),
            Self::Group { rule } => rule.fmt(f),
        }
    }
}

/// A rule that is to be made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "gives", rename_all = "snake_case")]
pub enum NewSsoRule {
    Workspace {
        group: ProviderGroup,
        workspace: WorkspaceSlug,
        role: InviteRole,
        effect: GroupEffect,
        /// Makes the workspace as well, with this name. Whoever makes the rule owns it.
        make: Option<WorkspaceName>,
    },
    Group {
        group: ProviderGroup,
        workspace: WorkspaceSlug,
        /// The group in the workspace, letter by letter. It has to be there for the rule to do something.
        fills: GroupName,
    },
}

impl NewSsoRule {
    /// The rule without what is made along with it.
    #[must_use]
    pub fn rule(&self) -> SsoRule {
        match self {
            Self::Workspace {
                group,
                workspace,
                role,
                effect,
                make: _,
            } => SsoRule::Workspace {
                rule: GroupRule {
                    group: group.as_str().to_owned(),
                    workspace: workspace.clone(),
                    role: *role,
                    effect: *effect,
                },
            },
            Self::Group {
                group,
                workspace,
                fills,
            } => SsoRule::Group {
                rule: GroupFill {
                    group: group.as_str().to_owned(),
                    workspace: workspace.clone(),
                    fills: fills.clone(),
                },
            },
        }
    }
}

/// One change of the rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub enum SsoRuleEdit {
    Add {
        rule: NewSsoRule,
    },
    /// For a rule that gives a workspace. Whom it is for and where it leads stay.
    Change {
        rule_id: SsoRuleId,
        role: InviteRole,
        effect: GroupEffect,
    },
    /// What the rule gave stays, until somebody takes it away or another rule that follows its group fits.
    Remove {
        rule_id: SsoRuleId,
    },
}

/// A change of the rules, by somebody who was shown what it does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ChangeSsoRules {
    pub edit: SsoRuleEdit,
    /// `seen` of the preview. If the change would do something else by now, it is refused.
    pub seen: String,
}

/// Whether a rule does something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SsoRuleStanding {
    Counts,
    /// The settings of the server have a rule for the same group and place, which counts in its place.
    Overruled,
    /// There is no workspace with this address.
    NoWorkspace,
    /// The workspace has no group of this name.
    NoGroup,
}

/// A rule that was set in the browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct StoredSsoRule {
    pub id: SsoRuleId,
    pub rule: SsoRule,
    pub standing: SsoRuleStanding,
    /// `null` if the account is gone.
    pub made_by: Option<DisplayName>,
    pub made_at: Timestamp,
}

wire_list! {
    /// The rules, by where they lead.
    SsoRuleList of StoredSsoRule, whole
}

/// Where a rule leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum SsoRulePlace {
    There,
    WillBeMade,
    NoWorkspace,
    NoGroup,
}

/// What a rule does for somebody.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum SsoRuleOutcome {
    Joins {
        role: WorkspaceRole,
    },
    GetsRole {
        from: WorkspaceRole,
        to: WorkspaceRole,
    },
    /// They lose their place in the workspace, with all that goes with it.
    Leaves,
    JoinsGroup {
        group: GroupName,
    },
    LeavesGroup {
        group: GroupName,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SsoRuleEffect {
    pub user_id: UserId,
    pub display_name: DisplayName,
    pub outcome: SsoRuleOutcome,
}

/// What a change of the rules would do, for the groups that the provider named last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct SsoRulePreview {
    /// Send it back with the change.
    pub seen: String,
    pub place: SsoRulePlace,
    /// Those that lose something first, and then by name. At most 200.
    pub effects: Vec<SsoRuleEffect>,
    /// How many there are in all.
    pub effect_count: u32,
    /// For how many people that is: one can join a workspace and two of its groups.
    pub people_count: u32,
    /// Connected accounts whose groups nobody knows yet, if a rule about this workspace names a group: it looks at them
    /// at their next sign-in, or within minutes if the server can ask the provider about them again.
    pub unknown: u32,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    ChangeSsoRules::export_all(config)?;
    SsoRuleEdit::export_all(config)?;
    SsoRuleList::export_all(config)?;
    SsoRulePreview::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Letter by letter: a group whose name is written with an accent of its own is another one than what looks the same.
    #[test]
    fn a_group_is_kept_as_the_provider_writes_it() {
        let read = |text: &str| serde_json::from_value::<ProviderGroup>(json!(text));
        for name in ["family", "*", "a=b, c:d", "Cafe\u{301}", "Mum & Dad"] {
            assert_eq!(read(name).unwrap().as_str(), name);
        }
        assert_eq!(read(" family ").unwrap().as_str(), "family");
        assert!(read(&"é".repeat(500)).is_ok());
        for bad in ["", "  ", "a\nb", "a\u{202e}b", &"é".repeat(501)] {
            assert!(read(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn no_rule_makes_an_owner() {
        let rule = |role: &str| {
            json!({ "edit": "add", "rule": { "gives": "workspace", "group": "family", "workspace": "home",
                    "role": role, "effect": "follow", "make": null } })
        };
        assert!(serde_json::from_value::<SsoRuleEdit>(rule("admin")).is_ok());
        assert!(serde_json::from_value::<SsoRuleEdit>(rule("owner")).is_err());
    }
}
