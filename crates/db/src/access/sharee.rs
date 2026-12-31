//! Who somebody means by a name or an address: whom a page or a space is to be shared with, and whose pages a search is
//! for.

use std::collections::BTreeMap;

use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, Grantee, Person, PersonByWord, SaidPerson, Sharee, UserId, WorkspaceId,
    WorkspaceRole,
};

use crate::codec::decode;
use crate::one_of_several::MOST_LISTED;
use crate::tenancy::read_all;
use crate::write::WorkspaceTx;
use crate::{Candidate, Db, DbError, Named, PersonSaid, Refusal, Scope};

impl Refusal {
    /// For an address. It is said of an account of somebody else as well.
    pub(crate) const NOBODY_AT_ADDRESS: Self = Self::new(
        ApiErrorCode::NotFound,
        "nobody in this workspace has this email address",
    );

    /// For a name that nobody has as the whole of theirs.
    pub(crate) const NOBODY_CALLED_THIS: Self = Self::new(
        ApiErrorCode::NotFound,
        "nobody in this workspace is called just this",
    );

    pub(crate) const SEVERAL_CALLED_THIS: Self = Self::new(
        ApiErrorCode::BadRequest,
        "several people in this workspace are called this",
    );

    /// For whoever may not read the list of the members, whatever name or address they say.
    pub(crate) const NO_PEOPLE_BY_NAME: Self = Self::new(
        ApiErrorCode::Forbidden,
        "you cannot look up the people of this workspace, so say only `me`",
    )
    .in_field("created_by");
}

/// Finds the one line of an access list that is meant. Ask only once the caller may share what it is about.
///
/// # Errors
///
/// [`Refusal::NOBODY_AT_ADDRESS`], [`Refusal::NOBODY_CALLED_THIS`] and [`Refusal::SEVERAL_CALLED_THIS`] for a name or an
/// address that is not one member of the workspace. It lists names and addresses, so it is for whoever may read the list of the members, and `forbidden` for a guest.
/// Whether somebody it does not know has an account here is not said. Otherwise fails if a query fails.
pub(super) async fn found(tx: &mut WorkspaceTx, who: &Sharee) -> Result<Grantee, DbError> {
    let word = match who {
        Sharee::Known(grantee) => return Ok(*grantee),
        Sharee::Email(email) => PersonByWord::Email(email.clone()),
        Sharee::Person(name) => PersonByWord::Name(name.clone()),
    };
    tx.require(WorkspaceRole::Member)?;
    let workspace = tx.scope().workspace_id();
    let found = members_called(tx.conn(), workspace, (&[&word], PersonSaid::ShareWith)).await?;
    let user_id = found.into_iter().next();
    let user_id = user_id.ok_or_else(|| DbError::Internal(anyhow::anyhow!("a word and nobody")))?;
    Ok(Grantee::User { user_id })
}

impl Db {
    /// The people who are meant by these words, for a search. Everybody can say who they are themselves.
    ///
    /// # Errors
    ///
    /// `forbidden` for any other word of somebody who may not read the list of the members, whether somebody is called that or
    /// not. For everybody else the same as for sharing a page, about the first word that is not one member: `not_found` for
    /// nobody, and `bad_request` for several. Otherwise fails if a query fails.
    pub async fn people_called(
        &self,
        scope: &Scope,
        words: &[SaidPerson],
    ) -> Result<Vec<UserId>, DbError> {
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let mut conn = self.pool.acquire().await?;
        people_by_words(&mut conn, scope, (words, PersonSaid::CreatedBy)).await
    }
}

/// The one member who is meant by each of these words, in their order, for whoever may know of them. See
/// [`Db::people_called`].
pub(crate) async fn people_by_words(
    conn: &mut PgConnection,
    scope: &Scope,
    (words, said): (&[SaidPerson], PersonSaid),
) -> Result<Vec<UserId>, DbError> {
    let is_other = |word: &&SaidPerson| *word.who() != PersonByWord::Me;
    let others: Vec<&PersonByWord> = words.iter().filter(is_other).map(SaidPerson::who).collect();
    if !others.is_empty() && !scope.knows_members() {
        return Err(Refusal::NO_PEOPLE_BY_NAME
            .in_field(said.name_field())
            .into());
    }
    let found = members_called(conn, scope.workspace_id(), (&others, said)).await?;
    let mut found = found.into_iter();
    let people = words.iter().filter_map(|word| match word.who() {
        PersonByWord::Me => Some(scope.user_id()),
        PersonByWord::Email(_) | PersonByWord::Name(_) => found.next(),
    });
    Ok(people.collect())
}

/// The members with these addresses and names, in one statement. The caller has asked whether whoever asks may know them.
///
/// A part of a name is never enough to share something with somebody, but whoever has it is listed.
async fn members_called(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    (words, said): (&[&PersonByWord], PersonSaid),
) -> Result<Vec<UserId>, DbError> {
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let (texts, are_addresses): (Vec<&str>, Vec<bool>) = words
        .iter()
        .map(|word| match word {
            PersonByWord::Email(email) => (email.as_str(), true),
            PersonByWord::Name(name) => (name.as_str(), false),
            // It is nobody's name here: whoever asks has taken it out.
            PersonByWord::Me => ("", true),
        })
        .unzip();
    let rows: Vec<CandidateRow> = sqlx::query_as(
        "SELECT asked.nth, one.* FROM unnest($2::text[], $3::bool[]) WITH ORDINALITY AS asked (words, is_address, nth)
          CROSS JOIN LATERAL (
            SELECT u.id, u.display_name, u.email, asked.is_address OR lower(u.display_name) = lower(asked.words) AS is_whole
              FROM memberships m JOIN users u ON u.id = m.user_id
             WHERE m.workspace_id = $1
               AND CASE WHEN asked.is_address THEN u.email = asked.words
                        ELSE position(lower(asked.words) IN lower(u.display_name)) > 0 END
             ORDER BY is_whole DESC, lower(u.display_name), u.id LIMIT $4) one
          ORDER BY asked.nth, one.is_whole DESC, lower(one.display_name), one.id",
    )
    .bind(workspace.0)
    .bind(texts)
    .bind(are_addresses)
    // One more than a refusal lists, which then says that there are more.
    .bind(i64::from(MOST_LISTED) + 1)
    .fetch_all(conn)
    .await?;
    let mut candidates: BTreeMap<i64, Vec<CandidateRow>> = BTreeMap::new();
    for row in rows {
        candidates.entry(row.nth).or_default().push(row);
    }
    let words = words.iter().zip(1_i64..);
    let people =
        words.map(|(word, nth)| the_one(word, candidates.remove(&nth).unwrap_or_default(), said));
    people.collect()
}

/// The one of these who is called just so.
fn the_one(
    word: &PersonByWord,
    mut found: Vec<CandidateRow>,
    said: PersonSaid,
) -> Result<UserId, DbError> {
    let whole = found.iter().filter(|one| one.is_whole).count();
    if whole == 1
        && let Some(one) = found.first()
    {
        return Ok(UserId(one.id));
    }
    let name = match word {
        PersonByWord::Email(email) => {
            let email = email.clone();
            return Err(Refusal::NOBODY_AT_ADDRESS.about(Named::Address { email, said }));
        }
        PersonByWord::Name(name) => name.clone(),
        PersonByWord::Me => return Err(Refusal::NOBODY_CALLED_THIS.into()),
    };
    let refusal = if whole > 0 {
        found.truncate(whole);
        Refusal::SEVERAL_CALLED_THIS
    } else {
        Refusal::NOBODY_CALLED_THIS
    };
    let candidates = read_all(found)?;
    Err(refusal.about(Named::Person {
        name,
        candidates,
        said,
    }))
}

/// Somebody whose name has the one in it that was asked for.
#[derive(FromRow)]
struct CandidateRow {
    /// Which of the words, counted from 1.
    nth: i64,
    id: Uuid,
    display_name: String,
    email: String,
    /// Whether that is the whole name.
    is_whole: bool,
}

impl TryFrom<CandidateRow> for Candidate {
    type Error = DbError;

    fn try_from(row: CandidateRow) -> Result<Self, DbError> {
        Ok(Self {
            person: Person {
                user_id: UserId(row.id),
                display_name: decode(row.display_name)?,
            },
            email: decode(row.email)?,
        })
    }
}
