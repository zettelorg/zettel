//! The rules that were set in the browser, beside those in the settings of the server.
//!
//! Both count, and for the same group of the provider and the same place the settings do: whoever has access to the
//! machine has the last word.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    DisplayName, GroupEffect, GroupFill, GroupRule, SsoRule, SsoRuleEdit, SsoRuleId, WorkspaceSlug,
};

use super::GroupRules;
use crate::codec::decode;
use crate::{Db, DbError};

/// All rules that count now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllRules {
    issuer: String,
    workspaces: Vec<GroupRule>,
    groups: Vec<GroupFill>,
}

/// Whether two rules are for the same group of the provider and lead to the same place, so that one of them counts.
fn is_same(rule: &SsoRule, other: &SsoRule) -> bool {
    match (rule, other) {
        (SsoRule::Workspace { rule }, SsoRule::Workspace { rule: other }) => {
            (&rule.group, &rule.workspace) == (&other.group, &other.workspace)
        }
        (SsoRule::Group { rule }, SsoRule::Group { rule: other }) => rule == other,
        (SsoRule::Workspace { .. }, SsoRule::Group { .. })
        | (SsoRule::Group { .. }, SsoRule::Workspace { .. }) => false,
    }
}

impl AllRules {
    pub(super) fn new<'a>(
        settings: GroupRules<'_>,
        stored: impl IntoIterator<Item = &'a SsoRule>,
    ) -> Self {
        let mut all = Self {
            issuer: settings.issuer.to_owned(),
            workspaces: settings.workspaces.to_vec(),
            groups: settings.groups.to_vec(),
        };
        for rule in stored {
            if all.has(rule) {
                continue;
            }
            match rule {
                SsoRule::Workspace { rule } => all.workspaces.push(rule.clone()),
                SsoRule::Group { rule } => all.groups.push(rule.clone()),
            }
        }
        all
    }

    /// Whether there is a rule for the same group and place.
    pub(super) fn has(&self, rule: &SsoRule) -> bool {
        match rule {
            SsoRule::Workspace { .. } => self.workspaces.iter().any(|it| {
                let it = SsoRule::Workspace { rule: it.clone() };
                is_same(&it, rule)
            }),
            SsoRule::Group { rule } => self.groups.contains(rule),
        }
    }

    #[must_use]
    pub fn rules(&self) -> GroupRules<'_> {
        GroupRules {
            issuer: &self.issuer,
            workspaces: &self.workspaces,
            groups: &self.groups,
        }
    }
}

/// One that was set in the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stored {
    pub(super) id: SsoRuleId,
    pub(super) rule: SsoRule,
    pub(super) made_by: Option<DisplayName>,
    pub(super) made_at: OffsetDateTime,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    provider_group: String,
    workspace_slug: String,
    role: Option<String>,
    follows: Option<bool>,
    fills: Option<String>,
    made_by: Option<String>,
    made_at: OffsetDateTime,
}

impl TryFrom<Row> for Stored {
    type Error = DbError;

    fn try_from(row: Row) -> Result<Self, DbError> {
        let (group, workspace) = (row.provider_group, decode(row.workspace_slug)?);
        let rule = match (row.fills, row.role) {
            (Some(fills), _) => SsoRule::Group {
                rule: GroupFill {
                    group,
                    workspace,
                    fills: decode(fills)?,
                },
            },
            (None, role) => SsoRule::Workspace {
                rule: GroupRule {
                    group,
                    workspace,
                    role: decode(role.as_deref().unwrap_or_default())?,
                    effect: if row.follows == Some(true) {
                        GroupEffect::Follow
                    } else {
                        GroupEffect::Add
                    },
                },
            },
        };
        Ok(Self {
            id: SsoRuleId(row.id),
            rule,
            made_by: row.made_by.map(decode).transpose()?,
            made_at: row.made_at,
        })
    }
}

/// All of them, by where they lead.
pub(super) async fn stored(conn: &mut PgConnection) -> Result<Vec<Stored>, DbError> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT r.id, r.provider_group, r.workspace_slug, r.role, r.follows, r.fills,
                u.display_name AS made_by, r.made_at
           FROM sso_rules r LEFT JOIN users u ON u.id = r.made_by
          ORDER BY r.workspace_slug, r.fills NULLS FIRST, r.provider_group COLLATE \"C\"",
    )
    .fetch_all(conn)
    .await?;
    rows.into_iter().map(Stored::try_from).collect()
}

/// What the rules are after a change, and the rule that it is about. `None` if there is no such rule.
pub(super) fn edited(stored: &[Stored], edit: &SsoRuleEdit) -> Option<(Vec<SsoRule>, SsoRule)> {
    let find = |id: SsoRuleId| stored.iter().position(|it| it.id == id);
    let mut rules: Vec<SsoRule> = stored.iter().map(|it| it.rule.clone()).collect();
    let about = match edit {
        SsoRuleEdit::Add { rule } => {
            rules.push(rule.rule());
            rule.rule()
        }
        SsoRuleEdit::Change {
            rule_id,
            role,
            effect,
        } => {
            let at = find(*rule_id)?;
            let changed = match rules.get(at)? {
                SsoRule::Workspace { rule } => SsoRule::Workspace {
                    rule: GroupRule {
                        role: *role,
                        effect: *effect,
                        ..rule.clone()
                    },
                },
                // It gives a place in a group, and has neither.
                SsoRule::Group { .. } => return None,
            };
            rules[at] = changed.clone();
            changed
        }
        SsoRuleEdit::Remove { rule_id } => rules.remove(find(*rule_id)?),
    };
    Some((rules, about))
}

/// The address that a rule is about.
pub(super) fn slug_of(rule: &SsoRule) -> &WorkspaceSlug {
    match rule {
        SsoRule::Workspace { rule } => &rule.workspace,
        SsoRule::Group { rule } => &rule.workspace,
    }
}

impl Db {
    /// The rules that count now: those in the settings, and those that were set in the browser.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn sso_rules_with(&self, settings: GroupRules<'_>) -> Result<AllRules, DbError> {
        let mut conn = self.pool.acquire().await?;
        let stored = stored(&mut conn).await?;
        Ok(AllRules::new(settings, stored.iter().map(|it| &it.rule)))
    }
}
