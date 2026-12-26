//! What this server takes from the claims of the provider.

use zettel_api::{DisplayName, EmailAddress};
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
