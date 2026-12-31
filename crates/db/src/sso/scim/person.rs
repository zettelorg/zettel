//! The people on the list.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, DisplayName, EmailAddress, UserId};

use super::gave::{go_out_of_sight, join_all};
use super::hold::may_suspend;
use super::{ScimCaller, ScimPage, ScimPerson, ScimPersonChange, ScimWanted};
use crate::codec::decode;
use crate::identity::locks::lock_enabled;
use crate::sso::asking::{distrust_token, is_still_out, let_in_again, suspend};
use crate::sso::person::ProviderPerson;
use crate::sso::sign_in::account_for;
use crate::write::retry;
use crate::{Db, DbError, Refusal};

pub(super) const NOBODY: Refusal = Refusal::new(
    ApiErrorCode::NotFound,
    "there is nobody and nothing with this id on the list",
);
const NO_SUBJECT: Refusal = Refusal::new(
    ApiErrorCode::BadRequest,
    "externalId has to be there, and it has to be what the provider calls the person in its ID tokens (`sub`)",
)
.in_field("externalId");
const ANOTHER_SUBJECT: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "externalId is who somebody is, and does not change: make another person, and delete this one",
);

#[derive(sqlx::FromRow)]
struct PersonRow {
    id: Uuid,
    subject: String,
    user_name: String,
    name: Option<String>,
    email: Option<String>,
    is_active: bool,
}

impl TryFrom<PersonRow> for ScimPerson {
    type Error = DbError;

    fn try_from(row: PersonRow) -> Result<Self, DbError> {
        Ok(Self {
            id: row.id,
            subject: row.subject,
            user_name: row.user_name,
            name: row.name.map(decode).transpose()?,
            email: row.email.map(decode).transpose()?,
            is_active: row.is_active,
        })
    }
}

/// How a statement about people on the list of `$1` begins. `$which` says who is meant.
macro_rules! listed {
    ($which:literal) => {
        concat!(
            "SELECT id, subject, user_name, name, email, is_active
               FROM scim_people WHERE issuer = $1 AND is_listed AND ",
            $which
        )
    };
}

/// Two statements about these people, with [`ScimWanted::value`] as `$2`: how many there are, and `$4` of them after the
/// first `$3`. Each kind of question has its own, or Postgres reads the whole list for one person.
macro_rules! pieces {
    ($which:literal) => {
        (
            concat!("SELECT count(*) FROM (", listed!($which), ") found"),
            concat!(listed!($which), " ORDER BY id OFFSET $3 LIMIT $4"),
        )
    };
}

impl Db {
    /// Puts somebody on the list. If they are there already, also if the provider had deleted them, that is them, and they
    /// change: a provider that makes its list anew finds everybody again.
    ///
    /// # Errors
    ///
    /// `bad_request` without a subject. `unauthenticated` if the secret of `caller` is good no more. Otherwise fails if a
    /// query fails.
    pub async fn add_scim_person(
        &self,
        caller: &ScimCaller,
        change: &ScimPersonChange,
    ) -> Result<ScimPerson, DbError> {
        retry(|| self.add_scim_person_once(caller, change)).await
    }

    async fn add_scim_person_once(
        &self,
        caller: &ScimCaller,
        change: &ScimPersonChange,
    ) -> Result<ScimPerson, DbError> {
        let subject = change.subject.as_deref().ok_or(NO_SUBJECT)?;
        let mut tx = self.write_list(caller).await?;
        let is_active = change.is_active.unwrap_or(true);
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO scim_people (id, issuer, subject, user_name, name, email, is_active)
             VALUES ($1, $2, $3, coalesce($4, $3), coalesce($5, $8), $6, $7)
             ON CONFLICT (issuer, subject) DO UPDATE
                SET user_name = coalesce($4, scim_people.user_name), name = coalesce($5, scim_people.name, $8),
                    email = coalesce($6, scim_people.email), is_active = $7, is_listed = TRUE, sent_at = now(),
                    is_overruled = scim_people.is_overruled AND NOT $7, is_held = scim_people.is_held AND NOT $7
             RETURNING id",
        )
        .bind(Uuid::now_v7())
        .bind(&caller.issuer)
        .bind(subject)
        .bind(change.user_name.as_deref())
        .bind(change.name.as_ref().map(DisplayName::as_str))
        .bind(change.email.as_ref().map(EmailAddress::as_str))
        .bind(is_active)
        // Something to call them, until the provider says what they are called.
        .bind(change.user_name.clone().and_then(|name| DisplayName::try_from(name).ok()).as_ref().map(DisplayName::as_str))
        .fetch_one(tx.conn())
        .await?;
        let person = person(tx.conn(), caller, id).await?;
        self.follow_person(&mut tx, caller, &person).await?;
        tx.commit().await?;
        Ok(person)
    }

    /// Changes somebody on the list, and what follows from that for their account.
    ///
    /// # Errors
    ///
    /// `not_found` if nobody there has this id. `conflict` for another subject. Otherwise as [`Db::add_scim_person`].
    pub async fn change_scim_person(
        &self,
        caller: &ScimCaller,
        id: Uuid,
        change: &ScimPersonChange,
    ) -> Result<ScimPerson, DbError> {
        retry(|| self.change_scim_person_once(caller, id, change)).await
    }

    async fn change_scim_person_once(
        &self,
        caller: &ScimCaller,
        id: Uuid,
        change: &ScimPersonChange,
    ) -> Result<ScimPerson, DbError> {
        let mut tx = self.write_list(caller).await?;
        let before = person(tx.conn(), caller, id).await?;
        if change
            .subject
            .as_ref()
            .is_some_and(|subject| *subject != before.subject)
        {
            return Err(ANOTHER_SUBJECT.into());
        }
        sqlx::query(
            "UPDATE scim_people
                SET user_name = coalesce($2, user_name), name = coalesce($3, name), email = coalesce($4, email),
                    is_active = coalesce($5, is_active), sent_at = now(),
                    is_overruled = is_overruled AND NOT coalesce($5, is_active),
                    is_held = is_held AND NOT coalesce($5, is_active)
              WHERE id = $1",
        )
        .bind(id)
        .bind(change.user_name.as_deref())
        .bind(change.name.as_ref().map(DisplayName::as_str))
        .bind(change.email.as_ref().map(EmailAddress::as_str))
        .bind(change.is_active)
        .execute(tx.conn())
        .await?;
        let person = person(tx.conn(), caller, id).await?;
        self.follow_person(&mut tx, caller, &person).await?;
        tx.commit().await?;
        Ok(person)
    }

    /// The provider has deleted somebody, or does not send them here any more. They leave the list, and it is remembered
    /// that they are not active. **Nothing is taken from them because of their groups:** they may be back in an hour, and
    /// the provider sends people first and groups afterwards. What those gave stays until it has said something about them.
    ///
    /// # Errors
    ///
    /// As for [`Db::change_scim_person`].
    pub async fn delete_scim_person(&self, caller: &ScimCaller, id: Uuid) -> Result<(), DbError> {
        retry(|| self.delete_scim_person_once(caller, id)).await
    }

    async fn delete_scim_person_once(&self, caller: &ScimCaller, id: Uuid) -> Result<(), DbError> {
        let mut tx = self.write_list(caller).await?;
        let mut person = person(tx.conn(), caller, id).await?;
        // If they come back, the provider finds them in no group here, and says once more which ones they are in.
        sqlx::query("DELETE FROM scim_members WHERE person_id = $1")
            .bind(id)
            .execute(tx.conn())
            .await?;
        sqlx::query("UPDATE scim_people SET is_active = FALSE, is_listed = FALSE WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await?;
        person.is_active = false;
        self.follow_person(&mut tx, caller, &person).await?;
        go_out_of_sight(tx.conn(), &caller.issuer, &[id]).await?;
        tx.commit().await
    }

    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn scim_people(
        &self,
        caller: &ScimCaller,
        wanted: &ScimWanted,
        (after, most): (u32, u32),
    ) -> Result<ScimPage<ScimPerson>, DbError> {
        let (count, piece) = match wanted {
            ScimWanted::All => pieces!("$2::text IS NULL"),
            ScimWanted::Id(_) => pieces!("id = $2::text::uuid"),
            ScimWanted::External(_) => pieces!("subject = $2"),
            ScimWanted::Named(_) => pieces!("lower(user_name) = lower($2)"),
        };
        let mut conn = self.pool.acquire().await?;
        let total: i64 = sqlx::query_scalar(count)
            .bind(&caller.issuer)
            .bind(wanted.value())
            .fetch_one(&mut *conn)
            .await?;
        let rows: Vec<PersonRow> = sqlx::query_as(piece)
            .bind(&caller.issuer)
            .bind(wanted.value())
            .bind(i64::from(after))
            .bind(i64::from(most))
            .fetch_all(&mut *conn)
            .await?;
        let items = rows.into_iter().map(ScimPerson::try_from);
        Ok(ScimPage {
            total: total.unsigned_abs(),
            items: items.collect::<Result<_, _>>()?,
        })
    }

    /// What it means for the account of `person`, and whether they get one. The caller holds the list.
    async fn follow_person(
        &self,
        tx: &mut crate::write::WriteTx,
        caller: &ScimCaller,
        person: &ScimPerson,
    ) -> Result<(), DbError> {
        let said = ProviderPerson {
            issuer: &caller.issuer,
            subject: &person.subject,
            sid: None,
            email: person.email.as_ref(),
            display_name: person.name.as_ref(),
            name: person.name.as_ref(),
            groups: &[],
            logged_in_at: None,
            said_at: None,
            refresh: None,
        };
        let Some(user) = said.connected(tx.conn()).await? else {
            // Whoever has disconnected their account on purpose has one, and connects it again if they want to.
            if person.is_active
                && !said.has_disconnected(tx.conn()).await?
                && account_for(tx.conn(), &said).await?.is_some()
            {
                // They are new, so all that the provider says about their groups from now on is all there is. A rule can
                // be for whoever is in none.
                sqlx::query(
                    "UPDATE identities SET provider_groups = '{}', made_by_list = TRUE, follow_due_at = clock_timestamp()
                      WHERE issuer = $1 AND subject = $2",
                )
                .bind(&caller.issuer)
                .bind(&person.subject)
                .execute(tx.conn())
                .await?;
                join_all(tx.conn(), &caller.issuer, &person.subject).await?;
            }
            return Ok(());
        };
        let is_enabled = lock_enabled(tx.conn(), user).await?;
        if said.connected(tx.conn()).await? != Some(user) {
            // They have disconnected it meanwhile.
            return Ok(());
        }
        said.describe(tx.conn(), user).await?;
        if said.has_no_known_groups(tx.conn()).await? {
            // They came past the list, or by hand before there was one. It says which groups they are in all the same.
            join_all(tx.conn(), &caller.issuer, &person.subject).await?;
        }
        if person.is_active {
            if !is_enabled && let_in_again(tx.conn(), user, &caller.issuer).await? {
                // The provider has said this last. A refusal of an older token does not outweigh it.
                distrust_token(tx.conn(), user).await?;
                is_due(tx.conn(), user).await?;
            }
        } else if is_enabled
            && is_still_out(tx.conn(), user, &caller.issuer).await?
            && may_suspend(tx.conn(), &caller.issuer, person.id).await?
        {
            suspend(tx, user, &caller.issuer).await?;
        }
        Ok(())
    }
}

/// Somebody on the list. Somebody whom the provider has deleted is not.
async fn person(
    conn: &mut PgConnection,
    caller: &ScimCaller,
    id: Uuid,
) -> Result<ScimPerson, DbError> {
    let row: Option<PersonRow> = sqlx::query_as(listed!("id = $2"))
        .bind(&caller.issuer)
        .bind(id)
        .fetch_optional(conn)
        .await?;
    row.ok_or(NOBODY)?.try_into()
}

/// An admin has enabled the account. If the provider has the person as not active, that counts no more until it has them as
/// active once.
pub(crate) async fn overrule_list(conn: &mut PgConnection, user: UserId) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE scim_people p SET is_overruled = TRUE FROM identities i
          WHERE i.user_id = $1 AND p.issuer = i.issuer AND p.subject = i.subject AND NOT p.is_active",
    )
    .bind(user.0)
    .execute(conn)
    .await?;
    Ok(())
}

/// What their groups give them may have changed while they were away.
async fn is_due(conn: &mut PgConnection, user: UserId) -> Result<(), DbError> {
    sqlx::query("UPDATE identities SET follow_due_at = clock_timestamp() WHERE user_id = $1")
        .bind(user.0)
        .execute(conn)
        .await?;
    Ok(())
}
