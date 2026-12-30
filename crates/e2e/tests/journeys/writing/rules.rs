//! What a writer who is the admin of the server as well sets about groups of the sign-in provider. Nobody signs in
//! there, so the rules are stored and give nobody anything.

use std::collections::BTreeMap;

use anyhow::{Context as _, anyhow};
use proptest::prelude::Rng;
use serde_json::{Value, json};
use zettel_api::{SsoRule, SsoRulePreview, StoredSsoRule};
use zettel_e2e::{CallError, Person};

/// The writer's own name for a rule, as for a page.
type Key = u32;

/// A server has 200 at most, and several write at once.
const MOST: usize = 20;

/// One change of the rules. Each is possible with the notes that it was made for.
#[derive(Debug, Clone, Copy)]
pub(super) enum RuleChange {
    Set,
    /// The other effect for it.
    Turn(Key),
    Remove(Key),
}

#[derive(Debug, Clone)]
struct Rule {
    /// The group of the provider that it is for, which no other rule has.
    group: String,
    follows: bool,
}

/// The rules of one writer. `None` for somebody who may not set any.
#[derive(Debug, Clone, Default)]
pub(super) struct Rules(Option<BTreeMap<Key, Rule>>);

impl Rules {
    /// Of somebody who is the admin of the server as well.
    pub(super) fn of_an_admin_of_the_server() -> Self {
        Self(Some(BTreeMap::new()))
    }

    pub(super) fn may_be_set(&self) -> bool {
        self.0.is_some()
    }

    /// A change of this kind, if there is something to do it with.
    pub(super) fn think_of(&self, kind: u32, dice: &mut impl Rng) -> Option<RuleChange> {
        let rules = self.0.as_ref()?;
        let at = usize::try_from(dice.next_u32()).unwrap();
        let one = || rules.keys().nth(at.checked_rem(rules.len())?).copied();
        Some(match kind {
            0 if rules.len() < MOST => RuleChange::Set,
            1 => RuleChange::Turn(one()?),
            _ => RuleChange::Remove(one()?),
        })
    }

    /// The rules after a change. `key` and `group` are for one that is new.
    pub(super) fn change(&mut self, change: RuleChange, key: Key, group: String) {
        let rules = self.0.get_or_insert_default();
        match change {
            RuleChange::Set => {
                let follows = true;
                rules.insert(key, Rule { group, follows });
            }
            RuleChange::Turn(rule) => {
                rules.entry(rule).and_modify(|it| it.follows = !it.follows);
            }
            RuleChange::Remove(rule) => {
                rules.remove(&rule);
            }
        }
    }

    /// The same lines that [`PICTURE`] makes of the database.
    pub(super) fn picture(&self) -> impl Iterator<Item = String> {
        let rules = self.0.iter().flat_map(BTreeMap::values);
        rules.map(|Rule { group, follows }| format!("rule {group}, follows {follows}"))
    }

    /// Has the server show what the change does, and says yes to it. `group` is for one that is new.
    pub(super) async fn send(
        &self,
        change: RuleChange,
        root: Option<&Person>,
        group: &str,
    ) -> Result<(), CallError> {
        let root = root.ok_or_else(|| anyhow!("{change:?} is for the admin of the server"))?;
        let edit = match change {
            RuleChange::Set => {
                let rule = json!({ "gives": "workspace", "group": group, "workspace": "nowhere",
                                   "role": "guest", "effect": "follow", "make": null });
                json!({ "edit": "add", "rule": rule })
            }
            RuleChange::Turn(rule) => {
                let effect = if self.known(rule)?.follows {
                    "add"
                } else {
                    "follow"
                };
                let id = self.id(rule, root).await?;
                json!({ "edit": "change", "rule_id": id, "role": "guest", "effect": effect })
            }
            RuleChange::Remove(rule) => {
                json!({ "edit": "remove", "rule_id": self.id(rule, root).await? })
            }
        };
        let shown = root.call("preview_sso_rules", &[]).body(&edit);
        let shown: SsoRulePreview = shown.get().await?;
        let yes = json!({ "edit": edit, "seen": shown.seen });
        root.call("change_sso_rules", &[]).body(&yes).done().await
    }

    fn known(&self, rule: Key) -> anyhow::Result<&Rule> {
        let rules = self.0.as_ref();
        let rule = rules.and_then(|rules| rules.get(&rule));
        rule.context("a rule that nobody has set")
    }

    /// The answer to a new one does not say it.
    async fn id(&self, rule: Key, root: &Person) -> Result<Value, CallError> {
        let group = &self.known(rule)?.group;
        let all = root.call("list_sso_rules", &[]);
        let all: Vec<StoredSsoRule> = all.get().await?;
        let its = all.iter().find(|it| match &it.rule {
            SsoRule::Workspace { rule } => rule.group == *group,
            SsoRule::Group { .. } => false,
        });
        let its = its.with_context(|| format!("the server has no rule for {group}"))?;
        Ok(json!(its.id))
    }
}

/// The rules for groups whose names begin with `$1`: one line for each.
pub(super) const PICTURE: &str = "
    SELECT 'rule ' || provider_group || ', follows ' || follows FROM sso_rules
     WHERE starts_with(provider_group, $1 || '-')";
