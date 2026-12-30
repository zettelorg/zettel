//! Refresh tokens as authentik 2026.11 handles them. Each is good for one request, which gives another one. For 30
//! seconds the last one that was used may be used once more, for a client that did not get the answer. Whoever uses an
//! older one ends all that came from the same sign-in. Whoever is deactivated has none any more.
//!
//! Whatever is wrong with one, the provider says the same: `invalid_grant`.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::grants::{Form, Granted, Refusal};
use crate::signer::random_text;
use crate::{Misbehaviour, MockProvider, Persona, State};

const OFFLINE_ACCESS: &str = "offline_access";
const GRACE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
struct Token {
    /// All that come from one sign-in have the same.
    family: u64,
    who: Persona,
    scope: String,
    used_at: Option<Instant>,
}

#[derive(Debug)]
pub(crate) struct Refreshes {
    is_offered: bool,
    grace: Duration,
    families: u64,
    tokens: HashMap<String, Token>,
    /// By their subject.
    deactivated: HashSet<String>,
}

impl Default for Refreshes {
    fn default() -> Self {
        Self {
            is_offered: true,
            grace: GRACE,
            families: 0,
            tokens: HashMap::new(),
            deactivated: HashSet::new(),
        }
    }
}

impl Refreshes {
    pub(crate) fn is_deactivated(&self, subject: &str) -> bool {
        self.deactivated.contains(subject)
    }

    /// What was asked for without what the provider does not offer, which is no error.
    pub(crate) fn granted_scope(&self, asked: &str) -> String {
        let scopes = asked.split(' ');
        let scopes = scopes.filter(|scope| self.is_offered || *scope != OFFLINE_ACCESS);
        scopes.collect::<Vec<_>>().join(" ")
    }

    /// Takes a token. `None` if it is good for nothing.
    fn take(&mut self, token: &str) -> Option<Token> {
        let found = self.tokens.get(token)?.clone();
        let Some(used_at) = found.used_at else {
            self.tokens.get_mut(token)?.used_at = Some(Instant::now());
            return Some(found);
        };
        let same = self.tokens.values().filter(|it| it.family == found.family);
        let last = same.filter_map(|it| it.used_at).max();
        if last == Some(used_at) && used_at.elapsed() < self.grace {
            return Some(found);
        }
        self.tokens.retain(|_, it| it.family != found.family);
        None
    }

    /// The token for the next time, for somebody who was just let in with `form`.
    pub(crate) fn next(
        &mut self,
        form: &Form,
        who: &Persona,
        scope: &str,
    ) -> Result<Option<String>> {
        if !scope.split(' ').any(|scope| scope == OFFLINE_ACCESS) {
            return Ok(None);
        }
        let before = form.get("refresh_token");
        let before = before.and_then(|token| self.tokens.get(token));
        let family = before.map_or_else(
            || {
                self.families += 1;
                self.families
            },
            |token| token.family,
        );
        let token = random_text()?;
        let new = Token {
            family,
            who: who.clone(),
            scope: scope.to_owned(),
            used_at: None,
        };
        self.tokens.insert(token.clone(), new);
        Ok(Some(token))
    }
}

impl State {
    /// Whom the token endpoint answers about.
    pub(crate) fn granted(&mut self, form: &Form) -> Result<Granted, Refusal> {
        if form.get("grant_type").map(String::as_str) != Some("refresh_token") {
            return self.grants.redeem(form).map(Granted::Code);
        }
        if self.misbehaviour.contains(&Misbehaviour::RefusesToRefresh) {
            return Err(Refusal::InvalidGrant);
        }
        let token = form.get("refresh_token").ok_or(Refusal::InvalidRequest)?;
        let Token { who, scope, .. } = self.refreshes.take(token).ok_or(Refusal::InvalidGrant)?;
        // As they are now, if they were changed since.
        let known = self.people.iter().find(|it| it.subject == who.subject);
        Ok(Granted::Refreshed(known.cloned().unwrap_or(who), scope))
    }
}

impl MockProvider {
    /// What an admin of the provider does when somebody leaves: they cannot log in, and their refresh tokens are gone.
    /// Whoever is told of ended sessions has to be told of that by [`MockProvider::logout_token`].
    pub fn deactivate(&self, who: &Persona) {
        let refreshes = &mut self.shared.state().refreshes;
        refreshes.deactivated.insert(who.subject.clone());
        let is_theirs = |token: &Token| token.who.subject == who.subject;
        refreshes.tokens.retain(|_, token| !is_theirs(token));
    }

    /// They are back. Their refresh tokens are not.
    pub fn reactivate(&self, who: &Persona) {
        let refreshes = &mut self.shared.state().refreshes;
        refreshes.deactivated.remove(&who.subject);
    }

    /// From now on it leaves out the scope `offline_access`, as authentik does until somebody adds it to its provider.
    pub fn offer_no_refresh_tokens(&self) {
        self.shared.state().refreshes.is_offered = false;
    }

    /// From now on a used token is good for nothing at once.
    pub fn give_no_grace(&self) {
        self.shared.state().refreshes.grace = Duration::ZERO;
    }

    /// Ends all that came of the sign-in that is longest ago, however often its token was renewed. Some providers do so
    /// after a fixed time, such as Keycloak with a maximum for offline sessions.
    pub fn end_oldest_grant(&self) {
        let tokens = &mut self.shared.state().refreshes.tokens;
        let oldest = tokens.values().map(|it| it.family).min();
        tokens.retain(|_, it| Some(it.family) != oldest);
    }

    /// Forgets every refresh token, as when they are too old, or when the provider was set up anew.
    pub fn forget_refresh_tokens(&self) {
        self.shared.state().refreshes.tokens.clear();
    }
}
