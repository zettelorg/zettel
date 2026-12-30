//! What this server takes from the claims of the provider.

use zettel_api::{DisplayName, EmailAddress};
use zettel_db::sso::{AppPerson, KnownGroups, ProviderPerson};
use zettel_oidc::{Groups, Person, Profile};

/// Somebody whose token was verified, with the claims in this server's own types.
pub(super) struct Newcomer {
    pub(super) subject: String,
    /// The provider's name for its session.
    pub(super) sid: Option<String>,
    groups: Groups,
    email: Option<EmailAddress>,
    display_name: Option<DisplayName>,
    name: Option<DisplayName>,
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
            tracing::warn!(
                "the provider's `groups` is not a list of names, so nobody is an admin by it"
            );
        }
        Self {
            display_name: display_name(&person.profile, email.as_ref()),
            name: person.profile.name.as_deref().and_then(as_name),
            email,
            subject: person.subject.as_str().to_owned(),
            sid: (person.session.as_ref()).map(|session| session.as_str().to_owned()),
            groups: person.profile.groups,
        }
    }

    /// The same somebody a moment later, when the desktop app comes for its session.
    pub(super) fn known(person: AppPerson) -> Self {
        Self {
            subject: person.subject,
            sid: person.sid,
            groups: if person.groups.is_empty() {
                Groups::Missing
            } else {
                Groups::Of(person.groups)
            },
            email: person.email,
            display_name: person.display_name,
            name: person.name,
        }
    }

    /// The groups they are in, or why nobody knows.
    pub(super) fn groups(&self) -> Result<KnownGroups<'_>, &'static str> {
        match &self.groups {
            Groups::Of(names) => KnownGroups::new(names).ok_or("an empty list"),
            Groups::Missing => Err("nothing"),
            Groups::Malformed => Err("something that is not a list of names"),
        }
    }

    pub(super) fn at<'a>(&'a self, issuer: &'a str) -> ProviderPerson<'a> {
        ProviderPerson {
            issuer,
            subject: &self.subject,
            sid: self.sid.as_deref(),
            email: self.email.as_ref(),
            display_name: self.display_name.as_ref(),
            name: self.name.as_ref(),
            groups: match &self.groups {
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
    .find_map(as_name)
}

fn as_name(text: &str) -> Option<DisplayName> {
    let short: String = text.trim().chars().take(DisplayName::MAX_CHARS).collect();
    DisplayName::try_from(short).ok()
}
