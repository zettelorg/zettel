//! What this server takes from the claims of the provider.

use zettel_api::{DisplayName, EmailAddress, GroupRule, InviteRole, WorkspaceRole, WorkspaceSlug};
use zettel_db::sso::ProviderPerson;
use zettel_oidc::{Groups, Person, Profile};

/// Somebody whose token was verified, with the claims in this server's own types.
pub(super) struct Newcomer {
    pub(super) person: Person,
    email: Option<EmailAddress>,
    display_name: Option<DisplayName>,
}

impl Newcomer {
    pub(super) fn new(person: Person) -> Self {
        let address = person
            .profile
            .email
            .as_ref()
            .map(|email| email.address.clone());
        let email = address.and_then(|address| EmailAddress::try_from(address).ok());
        if person.profile.groups == Groups::Malformed {
            tracing::warn!("the provider's `groups` is not a list of names, so it counts as none");
        }
        Self {
            display_name: display_name(&person.profile, email.as_ref()),
            email,
            person,
        }
    }

    pub(super) fn at<'a>(&'a self, issuer: &'a str) -> ProviderPerson<'a> {
        ProviderPerson {
            issuer,
            subject: self.person.subject.as_str(),
            sid: self.person.session.as_ref().map(|session| session.as_str()),
            email: self.email.as_ref(),
            display_name: self.display_name.as_ref(),
            groups: match &self.person.profile.groups {
                Groups::Of(names) => names,
                Groups::Missing | Groups::Malformed => &[],
            },
        }
    }
}

/// The first of these that makes a name: what the provider calls the person, their user name, and the
/// beginning of their address.
fn display_name(profile: &Profile, email: Option<&EmailAddress>) -> Option<DisplayName> {
    let local_part = email.and_then(|email| email.as_str().split('@').next());
    [
        profile.name.as_deref(),
        profile.username.as_deref(),
        local_part,
    ]
    .into_iter()
    .flatten()
    .find_map(|name| {
        let short: String = name.trim().chars().take(DisplayName::MAX_CHARS).collect();
        DisplayName::try_from(short).ok()
    })
}

/// The workspaces that somebody in `groups` belongs in, each once and with the highest role that one of
/// the rules gives. `*` is everybody.
pub(super) fn wanted(rules: &[GroupRule], groups: &[String]) -> Vec<(WorkspaceSlug, InviteRole)> {
    let mut wanted: Vec<(WorkspaceSlug, InviteRole)> = Vec::new();
    let fitting = rules
        .iter()
        .filter(|rule| rule.group == "*" || groups.contains(&rule.group));
    for rule in fitting {
        let role = WorkspaceRole::from(rule.role);
        match wanted.iter_mut().find(|(slug, _)| *slug == rule.workspace) {
            None => wanted.push((rule.workspace.clone(), rule.role)),
            Some((_, highest)) if WorkspaceRole::from(*highest) < role => *highest = rule.role,
            Some(_) => {}
        }
    }
    wanted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_workspace_is_wanted_once_with_the_highest_role() {
        let rule = |group: &str, slug: &str, role| GroupRule {
            group: group.to_owned(),
            workspace: slug.to_owned().try_into().unwrap(),
            role,
        };
        let rules = [
            rule("*", "wiki", InviteRole::Guest),
            rule("family", "home", InviteRole::Member),
            rule("parents", "home", InviteRole::Admin),
            rule("family", "wiki", InviteRole::Member),
        ];
        let wanted = |groups: &[&str]| {
            let groups: Vec<String> = groups.iter().map(|&group| group.to_owned()).collect();
            super::wanted(&rules, &groups)
                .into_iter()
                .map(|(slug, role)| format!("{} {}", slug.as_str(), role.as_str()))
                .collect::<Vec<_>>()
        };
        assert_eq!(wanted(&[]), ["wiki guest"]);
        assert_eq!(wanted(&["Family", "family "]), ["wiki guest"]);
        assert_eq!(wanted(&["family"]), ["wiki member", "home member"]);
        for both in [["family", "parents"], ["parents", "family"]] {
            assert_eq!(wanted(&both), ["wiki member", "home admin"]);
        }
    }
}
