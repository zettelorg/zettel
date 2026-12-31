//! Who somebody means by a name or an address: whom a page or a space is to be shared with, and whose pages a search is
//! for.

use sqlx::{FromRow, PgConnection};
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, DisplayName, EmailAddress, Grantee, Person, PersonByWord, SaidPerson, Sharee,
    UserId, WorkspaceId, WorkspaceRole,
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
    let user_id = match who {
        Sharee::Known(grantee) => return Ok(*grantee),
        Sharee::Email(email) => {
            tx.require(WorkspaceRole::Member)?;
            let mut members = Members::of(tx, PersonSaid::ShareWith);
            members.with_address(email).await?
        }
        Sharee::Person(name) => {
            tx.require(WorkspaceRole::Member)?;
            Members::of(tx, PersonSaid::ShareWith).called(name).await?
        }
    };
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
        let mut people = Vec::new();
        for word in words {
            people.push(person_by_word(&mut conn, scope, (word, PersonSaid::CreatedBy)).await?);
        }
        Ok(people)
    }
}

/// The one member who is meant by a word, for whoever may know of them. See [`Db::people_called`].
pub(crate) async fn person_by_word(
    conn: &mut PgConnection,
    scope: &Scope,
    (word, said): (&SaidPerson, PersonSaid),
) -> Result<UserId, DbError> {
    let mut members = Members {
        conn,
        workspace: scope.workspace_id(),
        said,
    };
    match word.who() {
        PersonByWord::Me => Ok(scope.user_id()),
        PersonByWord::Email(_) | PersonByWord::Name(_) if !scope.knows_members() => {
            Err(Refusal::NO_PEOPLE_BY_NAME
                .in_field(said.name_field())
                .into())
        }
        PersonByWord::Email(email) => members.with_address(email).await,
        PersonByWord::Name(name) => members.called(name).await,
    }
}

/// The people of a workspace, to look for one of them. Whoever makes it has asked whether the caller may know them.
struct Members<'a> {
    conn: &'a mut PgConnection,
    workspace: WorkspaceId,
    said: PersonSaid,
}

impl<'a> Members<'a> {
    fn of(tx: &'a mut WorkspaceTx, said: PersonSaid) -> Self {
        Self {
            workspace: tx.scope().workspace_id(),
            conn: tx.conn(),
            said,
        }
    }

    async fn with_address(&mut self, email: &EmailAddress) -> Result<UserId, DbError> {
        let found: Option<Uuid> = sqlx::query_scalar(
            "SELECT u.id FROM memberships m JOIN users u ON u.id = m.user_id
              WHERE m.workspace_id = $1 AND u.email = $2",
        )
        .bind(self.workspace.0)
        .bind(email.as_str())
        .fetch_optional(&mut *self.conn)
        .await?;
        let (email, said) = (email.clone(), self.said);
        let nobody = || Refusal::NOBODY_AT_ADDRESS.about(Named::Address { email, said });
        found.map(UserId).ok_or_else(nobody)
    }

    /// The one member with this whole name. A part of a name is never enough to share something with somebody, but whoever
    /// has it is listed.
    async fn called(&mut self, name: &DisplayName) -> Result<UserId, DbError> {
        let mut found: Vec<CandidateRow> = sqlx::query_as(
            "SELECT u.id, u.display_name, u.email, lower(u.display_name) = lower($2) AS is_whole
               FROM memberships m JOIN users u ON u.id = m.user_id
              WHERE m.workspace_id = $1 AND position(lower($2) IN lower(u.display_name)) > 0
              ORDER BY is_whole DESC, lower(u.display_name), u.id
              LIMIT $3",
        )
        .bind(self.workspace.0)
        .bind(name.as_str())
        // One more than a refusal lists, which then says that there are more.
        .bind(i64::from(MOST_LISTED) + 1)
        .fetch_all(&mut *self.conn)
        .await?;
        let whole = found.iter().filter(|one| one.is_whole).count();
        if whole == 1
            && let Some(one) = found.first()
        {
            return Ok(UserId(one.id));
        }
        let refusal = if whole > 0 {
            found.truncate(whole);
            Refusal::SEVERAL_CALLED_THIS
        } else {
            Refusal::NOBODY_CALLED_THIS
        };
        let named = Named::Person {
            name: name.clone(),
            candidates: read_all(found)?,
            said: self.said,
        };
        Err(refusal.about(named))
    }
}

/// Somebody whose name has the one in it that was asked for.
#[derive(FromRow)]
struct CandidateRow {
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
