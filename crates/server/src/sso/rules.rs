//! Reading the rules about groups of the provider from the settings.

use anyhow::{Context as _, bail};
use zettel_api::{
    GroupEffect, GroupFill, GroupName, GroupRule, InviteRole, WorkspaceRole, WorkspaceSlug,
};

use super::config::{GROUPS, WORKSPACES};

/// As many characters as the name of a group at the provider may have: it is written into the logs.
const LONGEST_GROUP: usize = 500;

/// Reads `family=smith-family:member, parents=smith-family:admin:follow, *=wiki:guest`. No two in the answer are
/// for the same group and workspace.
pub(super) fn workspace_rules(list: &str) -> anyhow::Result<Vec<GroupRule>> {
    let mut rules: Vec<GroupRule> = Vec::new();
    for entry in entries(list) {
        let rule = workspace_rule(entry).with_context(|| {
            format!(
                "{WORKSPACES}: {entry:?} is not group=workspace:admin, :member or :guest, nor one of them \
                 with :follow after it"
            )
        })?;
        let same = rules
            .iter_mut()
            .find(|other| (&other.group, &other.workspace) == (&rule.group, &rule.workspace));
        match same {
            None => rules.push(rule),
            Some(other) => *other = merged(other, rule)?,
        }
    }
    Ok(rules)
}

/// Reads `parents=smith-family:Parents, kids=smith-family:Family, parents=smith-family:Family`.
pub(super) fn group_fills(list: &str) -> anyhow::Result<Vec<GroupFill>> {
    let mut fills = Vec::new();
    for entry in entries(list) {
        let fill = group_fill(entry).with_context(|| {
            format!("{GROUPS}: {entry:?} is not group=workspace:the name of a group there")
        })?;
        if !fills.contains(&fill) {
            fills.push(fill);
        }
    }
    Ok(fills)
}

fn entries(list: &str) -> impl Iterator<Item = &str> {
    list.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
}

/// The name of a group and what it leads to. A group with a `=` in its name is refused: more likely, a comma was
/// forgotten.
fn group_and_place(entry: &str) -> Option<(String, &str)> {
    let (group, place) = entry.split_once('=')?;
    let group = group.trim();
    let fits = !group.is_empty() && group.chars().count() <= LONGEST_GROUP;
    fits.then(|| (group.to_owned(), place))
}

fn workspace_rule(entry: &str) -> Option<GroupRule> {
    let (group, place) = group_and_place(entry)?;
    let (workspace, gives) = place.split_once(':')?;
    let (role, effect) = match gives.split_once(':') {
        None => (gives, GroupEffect::Add),
        Some((role, word)) if word.trim() == GroupEffect::Follow.as_str() => {
            (role, GroupEffect::Follow)
        }
        Some(_) => return None,
    };
    Some(GroupRule {
        group,
        workspace: WorkspaceSlug::try_from(workspace.trim().to_owned()).ok()?,
        role: InviteRole::try_from(role.trim()).ok()?,
        effect,
    })
}

/// The name of the group may have a `:` in it.
fn group_fill(entry: &str) -> Option<GroupFill> {
    let (group, place) = group_and_place(entry)?;
    let (workspace, fills) = place.split_once(':')?;
    Some(GroupFill {
        group,
        workspace: WorkspaceSlug::try_from(workspace.trim().to_owned()).ok()?,
        fills: GroupName::try_from(fills.trim().to_owned()).ok()?,
    })
}

/// Two rules for one group and one workspace. The higher role counts. What becomes of it when somebody leaves the
/// group has to be clear, so neither of them may follow it.
fn merged(first: &GroupRule, second: GroupRule) -> anyhow::Result<GroupRule> {
    for rule in [first, &second] {
        match rule.effect {
            GroupEffect::Add => {}
            GroupEffect::Follow => bail!(
                "{WORKSPACES}: \"{first}\" and \"{second}\" are for the same group and workspace, and only \
                 one rule can follow a group there"
            ),
        }
    }
    let is_higher = WorkspaceRole::from(second.role) > WorkspaceRole::from(first.role);
    Ok(if is_higher { second } else { first.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(list: &str) -> Vec<String> {
        let rules = workspace_rules(list).unwrap();
        rules.iter().map(ToString::to_string).collect()
    }

    /// Each as it was written before a rule could follow its group.
    #[test]
    fn a_rule_without_another_word_only_adds() {
        let list = "family=smith-family:member, *=wiki:guest,, a b = work : admin ,";
        let rules = workspace_rules(list).unwrap();
        assert!(rules.iter().all(|rule| rule.effect == GroupEffect::Add));
        assert_eq!(
            read(list),
            [
                "family=smith-family:member",
                "*=wiki:guest",
                "a b=work:admin"
            ]
        );
        // Two for one place: the higher role has always counted.
        for twice in [
            "a=w:guest, b=w:guest, a=w:admin",
            "a=w:admin, b=w:guest, a=w:member",
        ] {
            assert_eq!(read(twice), ["a=w:admin", "b=w:guest"]);
        }
    }

    #[test]
    fn a_rule_says_that_it_follows_its_group() {
        assert_eq!(
            read("family=home:member:follow, a:b = home : guest : follow, *=wiki:guest"),
            [
                "family=home:member:follow",
                "a:b=home:guest:follow",
                "*=wiki:guest"
            ]
        );
    }

    #[test]
    fn a_group_fills_a_group_whose_name_is_kept_as_it_is() {
        let list = "parents = home : Mum & Dad: all, *=home:Everyone,, a=w:G,a=w:G, a=w:g";
        let fills: Vec<_> = group_fills(list).unwrap();
        let fills: Vec<_> = fills.iter().map(ToString::to_string).collect();
        assert_eq!(
            fills,
            [
                "parents=home:Mum & Dad: all",
                "*=home:Everyone",
                "a=w:G",
                "a=w:g"
            ]
        );
    }

    #[test]
    fn a_rule_that_cannot_be_meant_is_refused() {
        for bad in [
            "family=home:member:",
            "family=home:member:add",
            "family=home:member:Follow",
            "family=home:member:follow:follow",
            "family=home:owner:follow",
            "family=home:follow",
            "family=home",
            "=home:member:follow",
            "a=b:member:follow c=d:member",
            "a=w:member, a=w:admin:follow",
            "a=w:member:follow, a=w:member",
            "a=w:member:follow, a=w:member:follow",
        ] {
            assert!(workspace_rules(bad).is_err(), "{bad}");
        }
        for bad in [
            "parents",
            "parents=home",
            "parents=home:",
            "=home:Parents",
            "parents=Home:Parents",
            "parents=home/Parents",
        ] {
            let error = group_fills(bad).unwrap_err().to_string();
            assert!(error.contains(GROUPS), "{error}");
        }
        let longest = "é".repeat(LONGEST_GROUP);
        assert_eq!(
            workspace_rules(&format!("{longest}=w:guest"))
                .unwrap()
                .len(),
            1
        );
        assert!(workspace_rules(&format!("{longest}é=w:guest")).is_err());
    }
}
