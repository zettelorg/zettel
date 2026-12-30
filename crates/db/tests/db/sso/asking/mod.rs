//! Asking the provider about people again. Here the provider is a function of the test, and time passes in the table.

mod answers;
mod app;
mod chance;
mod copies;
mod logouts;
mod overlaps;
mod people;
mod refusals;
mod turns;

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result, bail};
use zettel_api::InstanceRole;
use zettel_db::Db;
use zettel_db::sso::{Asking, ProviderLogout, Refused, SealedRefreshToken};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER};

use super::support::{Claims, Server, rules};

/// What the provider says about somebody.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Says {
    Known,
    Refused,
}

/// A claimed server whose admin has a password only, and people who signed in through the provider.
struct Watched {
    server: Server,
    people: Vec<(&'static str, Actor)>,
}

impl Watched {
    async fn new(names: &[&'static str]) -> Result<Self> {
        let server = Server::new().await?;
        let mut people = Vec::new();
        for name in names {
            let actor = Actor::create(server.test.pool(), name, InstanceRole::User).await?;
            actor.connect(server.test.pool(), ISSUER, None).await?;
            actor.began_at(server.test.pool(), ISSUER).await?;
            give_token(&server.test, &actor).await?;
            people.push((*name, actor));
        }
        Ok(Self { server, people })
    }

    fn db(&self) -> &Db {
        &self.server.db
    }

    fn actor(&self, name: &str) -> Result<&Actor> {
        let mut people = self.people.iter();
        let found = people.find(|(it, _)| *it == name);
        found.map(|(_, actor)| actor).context("nobody of this name")
    }

    fn name_of(&self, asking: &Asking) -> Result<&'static str> {
        let mut people = self.people.iter();
        let found = people.find(|(_, actor)| actor.id == asking.user_id());
        found.map(|(name, _)| *name).context("somebody else")
    }

    /// Whoever's turn it is.
    async fn next(&self) -> Result<Option<Asking>> {
        Ok(self.db().ask_about(ISSUER).await?)
    }

    async fn next_is(&self, name: &str) -> Result<Asking> {
        let asking = self.next().await?.context("it is nobody's turn")?;
        assert_eq!(self.name_of(&asking)?, name);
        Ok(asking)
    }

    /// The provider knows the person, and gives another token.
    async fn known(&self, asking: &Asking) -> Result<()> {
        let mut claims = Claims::of(self.name_of(asking)?)?;
        claims.refresh = Some(token(9));
        let admins = rules().admin_group;
        let groups = (None, admins.as_deref());
        let person = claims.person();
        self.db().still_there(asking, &person, groups).await?;
        Ok(())
    }

    /// Asks about everybody whose turn it is, as a server does. What came of it, in that order.
    async fn round(&self, says: impl Fn(&str) -> Says) -> Result<Vec<(&'static str, String)>> {
        let mut heard = Vec::new();
        while let Some(asking) = self.next().await? {
            let name = self.name_of(&asking)?;
            let came = match says(name) {
                Says::Known => {
                    self.known(&asking).await?;
                    "known".to_owned()
                }
                Says::Refused => format!("{:?}", self.db().was_refused(&asking).await?),
            };
            heard.push((name, came));
            if heard.len() > 50 {
                bail!("it does not end: {heard:?}");
            }
        }
        Ok(heard)
    }

    /// The same, and once more a minute later: that is how long a refusal waits for the one that counts.
    async fn two_rounds(&self, says: impl Fn(&str) -> Says) -> Result<Vec<(&'static str, String)>> {
        let mut heard = self.round(&says).await?;
        self.passes("1 minute").await?;
        heard.extend(self.round(says).await?);
        Ok(heard)
    }

    /// For all that is written down about asking, and for nothing else.
    async fn passes(&self, time: &str) -> Result<()> {
        passes(&self.server.test, time, "").await
    }

    /// The names of the enabled accounts, without the admin and Ana, who has nothing to do with the provider.
    async fn enabled(&self) -> Result<BTreeSet<String>> {
        let sql = "SELECT display_name FROM users WHERE disabled_at IS NULL
                      AND display_name NOT IN ('Root', 'Ana')";
        let names = self.server.test.texts(sql, &[]).await?;
        Ok(names.into_iter().flatten().collect())
    }

    async fn assert_enabled(&self, names: &[&str]) -> Result<()> {
        let names: BTreeSet<String> = names.iter().map(|&name| name.to_owned()).collect();
        assert_eq!(self.enabled().await?, names);
        Ok(())
    }

    /// The provider says that a session of theirs is over, as it wrote `ago`.
    async fn is_logged_out(&self, name: &str, ago: Duration) -> Result<()> {
        let subject = self.actor(name)?.subject();
        let issued_at = SystemTime::now() - ago;
        let named = ProviderLogout::AllOf(&subject);
        self.db()
            .end_provider_sessions(ISSUER, named, issued_at)
            .await?;
        Ok(())
    }

    /// Whose account is disabled because the provider let them go.
    async fn suspended(&self) -> Result<BTreeSet<String>> {
        let sql = "SELECT display_name FROM users WHERE disabled_by_provider";
        let names = self.server.test.texts(sql, &[]).await?;
        Ok(names.into_iter().flatten().collect())
    }

    async fn delete(&self, name: &str) -> Result<()> {
        let sql = "DELETE FROM users WHERE display_name = $1";
        self.server.test.run(sql, &[name]).await?;
        Ok(())
    }

    async fn is_gone(&self, name: &str) -> Result<bool> {
        let sql = "SELECT id::text FROM users WHERE display_name = $1";
        Ok(self.server.test.texts(sql, &[name]).await?.is_empty())
    }

    /// Whoever the provider refuses, while it takes the token of somebody who had signed in before them.
    async fn can_be_known_to_be_gone(&self) -> Result<BTreeSet<String>> {
        let sql = "SELECT u.display_name FROM sso_refresh_tokens t
                     JOIN identities i USING (issuer, subject) JOIN users u ON u.id = i.user_id
                    WHERE t.refused_at IS NOT NULL AND t.doubted_at IS NULL
                      AND EXISTS (SELECT 1 FROM sso_refresh_tokens w
                                   WHERE w.refused_at IS NULL AND w.signed_in_at < t.began_at
                                     AND (t.last_refused_at - t.given_at <= interval '1 hour'
                                          OR w.accepted_age >= t.last_refused_at - t.given_at))";
        let names = self.server.test.texts(sql, &[]).await?;
        Ok(names.into_iter().flatten().collect())
    }

    /// Whoever can be asked about.
    async fn with_token(&self) -> Result<Vec<String>> {
        let sql = "SELECT u.display_name FROM sso_refresh_tokens t
                     JOIN identities i USING (issuer, subject) JOIN users u ON u.id = i.user_id ORDER BY 1";
        let names = self.server.test.texts(sql, &[]).await?;
        Ok(names.into_iter().flatten().collect())
    }

    async fn close(self) -> Result<()> {
        self.server.test.close().await
    }
}

fn token(n: u8) -> SealedRefreshToken {
    SealedRefreshToken::new(vec![n; 40])
}

/// What signing in through the provider an hour ago leaves behind, with a token that was given just now.
async fn give_token(test: &TestDb, actor: &Actor) -> Result<()> {
    let sql = "INSERT INTO sso_refresh_tokens (issuer, subject, id, sealed, signed_in_at, began_at)
               VALUES ($1, $2, gen_random_uuid(), 'token', now() - interval '1 hour', now() - interval '1 hour')
               ON CONFLICT (issuer, subject) DO UPDATE
                  SET id = excluded.id, signed_in_at = excluded.signed_in_at, began_at = excluded.began_at, given_at = now()";
    test.run(sql, &[ISSUER, &actor.subject()]).await?;
    Ok(())
}

/// Puts all that is written down about asking into the past, or only what is about `subject`, who has then waited that much
/// longer than the others, and signed in when they did.
async fn passes(test: &TestDb, time: &str, subject: &str) -> Result<()> {
    let sql = "UPDATE sso_refresh_tokens
                  SET signed_in_at = signed_in_at - CASE WHEN $2 = '' THEN $1::text::interval ELSE interval '0' END,
                      began_at = began_at - CASE WHEN $2 = '' THEN $1::text::interval ELSE interval '0' END,
                      given_at = given_at - $1::text::interval, accepted_at = accepted_at - $1::text::interval,
                      asked_at = asked_at - $1::text::interval, refused_at = refused_at - $1::text::interval,
                      last_refused_at = last_refused_at - $1::text::interval,
                      logged_out_at = logged_out_at - $1::text::interval,
                      doubted_at = doubted_at - $1::text::interval, called_at = called_at - $1::text::interval,
                      next_at = next_at - $1::text::interval
                WHERE $2 = '' OR subject = $2";
    test.run(sql, &[time, subject]).await?;
    Ok(())
}

fn came(name: &'static str, what: Refused) -> (&'static str, String) {
    (name, format!("{what:?}"))
}

fn known(name: &'static str) -> (&'static str, String) {
    (name, "known".to_owned())
}
