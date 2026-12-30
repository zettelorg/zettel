//! Sessions that ended at the provider a moment ago.
//!
//! A logout ends what is in the database. A sign-in that was confirmed by the provider before it, and is
//! stored after it, would be missed, and the session would outlive the one at the provider. So whoever
//! stores something at the end of a sign-in looks here afterwards. Either the logout is here by then, or
//! it has not begun yet to look for sessions, and will find this one.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use zettel_db::sso::ProviderLogout;
use zettel_oidc::{Ended, Logout, Subject};

use super::person::Newcomer;

/// More than can arrive while one sign-in is under way. The oldest go first.
const ROOM: usize = 1000;

#[derive(Debug, Default)]
pub(super) struct RecentLogouts(Mutex<VecDeque<(Instant, Logout)>>);

impl RecentLogouts {
    fn all(&self) -> MutexGuard<'_, VecDeque<(Instant, Logout)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Call it before the database is asked to end the sessions.
    pub(super) fn add(&self, logout: Logout) {
        let mut all = self.all();
        if all.len() == ROOM {
            all.pop_front();
        }
        all.push_back((Instant::now(), logout));
    }

    /// Those that arrived after `began` and are about the session in which `person` just logged in. The
    /// database decides in the same way.
    pub(super) fn since(&self, began: Instant, person: &Newcomer) -> Vec<Logout> {
        let all = self.all();
        let newest = all.iter().rev().take_while(|(at, _)| *at >= began);
        newest
            .filter(|(_, logout)| is_about(&logout.ended, person))
            .map(|(_, logout)| logout.clone())
            .collect()
    }
}

fn is_about(ended: &Ended, person: &Newcomer) -> bool {
    let is_them = |subject: &Subject| subject.as_str() == person.subject;
    match ended {
        // Another session of the same person is another matter: whoever logs in anew gets a new one, and
        // authentik then says that the old one is over.
        Ended::SessionOf { subject, session } => match &person.sid {
            Some(theirs) => theirs == session.as_str(),
            None => is_them(subject),
        },
        Ended::Session(session) => Some(session.as_str()) == person.sid.as_deref(),
        Ended::AllOf(subject) => is_them(subject),
    }
}

/// The same for the database.
pub(super) fn ended(ended: &Ended) -> ProviderLogout<'_> {
    match ended {
        Ended::SessionOf { subject, session } => ProviderLogout::SessionOf {
            subject: subject.as_str(),
            sid: session.as_str(),
        },
        Ended::Session(session) => ProviderLogout::Session(session.as_str()),
        Ended::AllOf(subject) => ProviderLogout::AllOf(subject.as_str()),
    }
}
