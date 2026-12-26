//! Spaces, pages and access lists. Like the rest of the fixtures written with SQL alone, so the code
//! that keeps lists right is not tested with itself.

use anyhow::ensure;
use sqlx::PgPool;
use sqlx::types::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, Grantee, InviteId, InviteToken, PageId, ParentRef, SpaceId, UserId,
    WorkspaceId,
};

use super::people::{Actor, random_bytes, stored_hash};
use super::world::Fixture;
use crate::TestDb;

/// A space and its default list.
#[derive(Debug, Clone, Copy)]
pub struct TestSpace {
    pub id: SpaceId,
    pub list: AccessListId,
}

impl TestSpace {
    /// The top of the space, to put pages in.
    #[must_use]
    pub fn top(self) -> ParentRef {
        ParentRef::Space { space_id: self.id }
    }
}

/// Makes the spaces and pages of one workspace. Give a page its own list before you put others below
/// it: there is no code here that changes the lists of a subtree.
#[derive(Debug, Clone, Copy)]
pub struct Tree<'a> {
    pub(super) pool: &'a PgPool,
    pub(super) workspace: WorkspaceId,
    pub(super) author: UserId,
}

impl<'a> Tree<'a> {
    /// What it makes is made by the workspace's owner; see [`Tree::by`].
    #[must_use]
    pub fn new(db: &'a TestDb, workspace: &Fixture) -> Self {
        Self {
            pool: db.pool(),
            workspace: workspace.id,
            author: workspace.owner.id,
        }
    }

    /// The same in the name of somebody else: whoever makes a page, or puts it in the trash.
    #[must_use]
    pub fn by(self, author: &Actor) -> Self {
        Self {
            author: author.id,
            ..self
        }
    }

    /// A team space that nobody can open yet.
    ///
    /// # Errors
    ///
    /// Fails if a statement does, like everything here.
    pub async fn team_space(&self, name: &str) -> anyhow::Result<TestSpace> {
        self.space("team", name, None).await
    }

    /// The private space of a member, who has full access to it.
    ///
    /// # Errors
    ///
    /// Fails if the member has one already.
    pub async fn private_space(&self, owner: &Actor) -> anyhow::Result<TestSpace> {
        let space = self.space("private", "Private", Some(owner.id.0)).await?;
        let owner = Grantee::User { user_id: owner.id };
        self.grant(space.list, owner, AccessLevel::Full).await?;
        Ok(space)
    }

    async fn space(
        &self,
        kind: &str,
        name: &str,
        owner: Option<Uuid>,
    ) -> anyhow::Result<TestSpace> {
        let others: i64 = sqlx::query_scalar("SELECT count(*) FROM spaces WHERE workspace_id = $1")
            .bind(self.workspace.0)
            .fetch_one(self.pool)
            .await?;
        let space = TestSpace {
            id: SpaceId::generate(),
            list: AccessListId::generate(),
        };
        sqlx::query(
            "WITH space AS (
               INSERT INTO spaces (workspace_id, id, kind, name, owner_id, position)
               VALUES ($1, $2, $4, $5, $6, $7)
             ) INSERT INTO access_lists (workspace_id, id, space_id) VALUES ($1, $3, $2)",
        )
        .bind(self.workspace.0)
        .bind(space.id.0)
        .bind(space.list.0)
        .bind(kind)
        .bind(name)
        .bind(owner)
        .bind(position(others.try_into()?))
        .execute(self.pool)
        .await?;
        Ok(space)
    }

    /// A page at the end of `parent`, with the list of what it is in.
    ///
    /// # Errors
    ///
    /// Fails if there is no such parent in the workspace, or it is in the trash.
    pub async fn page(&self, parent: ParentRef, title: &str) -> anyhow::Result<PageId> {
        let (space, page) = match parent {
            ParentRef::Space { space_id } => (Some(space_id.0), None),
            ParentRef::Page { page_id } => (None, Some(page_id.0)),
        };
        let siblings: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pages
              WHERE workspace_id = $1 AND CASE WHEN $3::uuid IS NULL
                THEN parent_id IS NULL AND space_id = $2 ELSE parent_id = $3 END",
        )
        .bind(self.workspace.0)
        .bind(space)
        .bind(page)
        .fetch_one(self.pool)
        .await?;
        let id = PageId::generate();
        let made = sqlx::query(
            "INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title,
                                created_by)
             SELECT $1, $4, space_id, NULL, $5, id, $6, $7 FROM access_lists
              WHERE workspace_id = $1 AND space_id = $2 AND page_id IS NULL
             UNION ALL
             SELECT $1, $4, space_id, id, $5, access_list_id, $6, $7 FROM pages
              WHERE workspace_id = $1 AND id = $3 AND trashed_at IS NULL",
        )
        .bind(self.workspace.0)
        .bind(space)
        .bind(page)
        .bind(id.0)
        .bind(position(siblings.try_into()?))
        .bind(title)
        .bind(self.author.0)
        .execute(self.pool)
        .await?;
        ensure!(
            made.rows_affected() == 1,
            "no such parent, or it is in the trash: {parent:?}"
        );
        Ok(id)
    }

    /// Gives a page a list of its own that adds to the one it had.
    ///
    /// # Errors
    ///
    /// Fails if the page has subpages, or a list of its own.
    pub async fn extend(&self, page: PageId) -> anyhow::Result<AccessListId> {
        self.own_list(page, true).await
    }

    /// Gives a page a list of its own that stands alone, and is empty.
    ///
    /// # Errors
    ///
    /// Fails if the page has subpages, or a list of its own.
    pub async fn restrict(&self, page: PageId) -> anyhow::Result<AccessListId> {
        self.own_list(page, false).await
    }

    async fn own_list(&self, page: PageId, extends: bool) -> anyhow::Result<AccessListId> {
        let list = AccessListId::generate();
        let changed = sqlx::query(
            "WITH list AS (
               INSERT INTO access_lists (workspace_id, id, space_id, page_id, inherits_from)
               SELECT $1, $3, space_id, id, CASE WHEN $4 THEN access_list_id END
                 FROM pages WHERE workspace_id = $1 AND id = $2
             )
             UPDATE pages p SET access_list_id = $3
              WHERE p.workspace_id = $1 AND p.id = $2
                AND NOT EXISTS (SELECT 1 FROM pages c WHERE c.parent_id = $2)",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(list.0)
        .bind(extends)
        .execute(self.pool)
        .await?;
        ensure!(
            changed.rows_affected() == 1,
            "no such page, or it has subpages"
        );
        Ok(list)
    }

    /// Lets someone in. Works for any list, whatever it belongs to.
    ///
    /// # Errors
    ///
    /// Fails if they are on the list already.
    pub async fn grant(
        &self,
        list: AccessListId,
        to: Grantee,
        level: AccessLevel,
    ) -> anyhow::Result<()> {
        let (user, group) = match to {
            Grantee::Everyone => (None, None),
            Grantee::User { user_id } => (Some(user_id.0), None),
            Grantee::Group { group_id } => (None, Some(group_id.0)),
        };
        sqlx::query(
            "INSERT INTO access_grants (workspace_id, access_list_id, user_id, group_id, level)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(self.workspace.0)
        .bind(list.0)
        .bind(user)
        .bind(group)
        .bind(level.as_i16())
        .execute(self.pool)
        .await?;
        Ok(())
    }

    /// Puts a page and everything below it in the trash.
    ///
    /// # Errors
    ///
    /// Fails if it is there already.
    pub async fn trash(&self, page: PageId) -> anyhow::Result<()> {
        let moved = sqlx::query(
            "WITH RECURSIVE below AS (
               SELECT id FROM pages WHERE workspace_id = $1 AND id = $2 AND trashed_at IS NULL
               UNION ALL
               SELECT c.id FROM below b JOIN pages c ON c.parent_id = b.id AND c.trashed_at IS NULL
             )
             UPDATE pages p SET trashed_at = now(), trash_root_id = $2, trashed_by = $3
               FROM below
              WHERE p.workspace_id = $1 AND p.id = below.id",
        )
        .bind(self.workspace.0)
        .bind(page.0)
        .bind(self.author.0)
        .execute(self.pool)
        .await?;
        ensure!(moved.rows_affected() > 0, "no such page outside the trash");
        Ok(())
    }

    /// Makes a page a member's only favourite, and the one they opened just now.
    ///
    /// # Errors
    ///
    /// Fails if it is both already.
    pub async fn keep(&self, member: &Actor, page: PageId) -> anyhow::Result<()> {
        sqlx::query(
            "WITH favorite AS (
               INSERT INTO page_favorites (workspace_id, user_id, page_id, position)
               VALUES ($1, $2, $3, 'a0')
             ) INSERT INTO page_visits (workspace_id, user_id, page_id) VALUES ($1, $2, $3)",
        )
        .bind(self.workspace.0)
        .bind(member.id.0)
        .bind(page.0)
        .execute(self.pool)
        .await?;
        Ok(())
    }

    /// A pending invite for a guest, and the secret of its link.
    ///
    /// # Errors
    ///
    /// Fails if a guest cannot have `level`.
    pub async fn invite(
        &self,
        page: PageId,
        level: AccessLevel,
        creator: &Actor,
    ) -> anyhow::Result<(InviteId, String)> {
        let id = InviteId::generate();
        let secret = InviteToken::from_bytes(&random_bytes(id.0));
        sqlx::query(
            "INSERT INTO invites (workspace_id, id, token_sha256, role, label, created_by,
                                  expires_at, page_id, level)
             VALUES ($1, $2, $3, 'guest', 'Gus', $4, now() + interval '7 days', $5, $6)",
        )
        .bind(self.workspace.0)
        .bind(id.0)
        .bind(stored_hash(secret.expose()))
        .bind(creator.id.0)
        .bind(page.0)
        .bind(level.as_i16())
        .execute(self.pool)
        .await?;
        Ok((id, secret.into()))
    }
}

/// The position of item `index` in a list that only ever grew at its end: `a0` to `az`, then `b00` to
/// `bzz`, and so on, one digit more each time.
pub(super) fn position(index: usize) -> String {
    const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let (mut head, mut count, mut rest) = (b'a', DIGITS.len(), index);
    while rest >= count {
        rest -= count;
        count *= DIGITS.len();
        head += 1;
    }
    let mut position = String::from(char::from(head));
    while count > 1 {
        count /= DIGITS.len();
        let digit = DIGITS.get(rest / count).copied().unwrap_or(b'0');
        position.push(char::from(digit));
        rest %= count;
    }
    position
}

/// A workspace with something in it.
///
/// ```text
/// team                 everyone may edit, the owner has full access
///   root               nothing of its own
///     child            nothing of its own
///       restricted     the member alone, full
///     extended         adds the guest, who may comment
///   trashed            in the trash, with
///     trashed_child
///   orphaned           restricted, and nobody is left on its list
/// closed               the admin alone, full
///   shared             adds the member, who may edit and cannot open the space
/// empty                the owner alone, full
/// private              the member's
///   diary
/// ```
///
/// The owner made all pages but the diary, and the member put `trashed` where it is.
/// The guest has `extended` as a favourite, and opened it last.
#[derive(Debug, Clone)]
pub struct PageWorld {
    pub team: TestSpace,
    pub closed: TestSpace,
    pub empty: TestSpace,
    pub private: TestSpace,
    pub root: PageId,
    pub child: PageId,
    pub restricted: PageId,
    pub restricted_list: AccessListId,
    pub extended: PageId,
    pub extended_list: AccessListId,
    pub trashed: PageId,
    pub trashed_child: PageId,
    pub orphaned: PageId,
    pub orphaned_list: AccessListId,
    pub shared: PageId,
    pub shared_list: AccessListId,
    pub diary: PageId,
    /// To `restricted`, made by the member.
    pub page_invite: InviteId,
    /// The secret of `page_invite`, as it goes in the link.
    pub page_invite_token: String,
}

impl PageWorld {
    /// Fills a workspace that has no spaces yet.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn create(db: &TestDb, workspace: &Fixture) -> anyhow::Result<Self> {
        let tree = Tree::new(db, workspace);
        let person = |actor: &Actor| Grantee::User { user_id: actor.id };
        let below = |page_id| ParentRef::Page { page_id };
        let (admin, member) = (&workspace.admin, &workspace.member);

        let team = tree.team_space("General").await?;
        tree.grant(team.list, Grantee::Everyone, AccessLevel::Edit)
            .await?;
        tree.grant(team.list, person(&workspace.owner), AccessLevel::Full)
            .await?;
        let closed = tree.team_space("Board").await?;
        tree.grant(closed.list, person(admin), AccessLevel::Full)
            .await?;
        let empty = tree.team_space("Garden").await?;
        tree.grant(empty.list, person(&workspace.owner), AccessLevel::Full)
            .await?;
        let private = tree.private_space(member).await?;

        let root = tree.page(team.top(), "Plan").await?;
        let child = tree.page(below(root), "Budget").await?;
        let restricted = tree.page(below(child), "Salaries").await?;
        let restricted_list = tree.restrict(restricted).await?;
        tree.grant(restricted_list, person(member), AccessLevel::Full)
            .await?;
        let extended = tree.page(below(root), "Notes for Gus").await?;
        let extended_list = tree.extend(extended).await?;
        let guest = person(&workspace.guest);
        tree.grant(extended_list, guest, AccessLevel::Comment)
            .await?;

        let trashed = tree.page(team.top(), "Old plan").await?;
        let trashed_child = tree.page(below(trashed), "Old budget").await?;
        tree.by(member).trash(trashed).await?;
        let orphaned = tree.page(team.top(), "Left behind").await?;
        let orphaned_list = tree.restrict(orphaned).await?;

        let shared = tree.page(closed.top(), "Minutes").await?;
        let shared_list = tree.extend(shared).await?;
        tree.grant(shared_list, person(member), AccessLevel::Edit)
            .await?;
        let diary = tree.by(member).page(private.top(), "Diary").await?;
        tree.keep(&workspace.guest, extended).await?;
        let (page_invite, page_invite_token) =
            tree.invite(restricted, AccessLevel::View, member).await?;
        use_token(db, workspace).await?;
        Ok(Self {
            team,
            closed,
            empty,
            private,
            root,
            child,
            restricted,
            restricted_list,
            extended,
            extended_list,
            trashed,
            trashed_child,
            orphaned,
            orphaned_list,
            shared,
            shared_list,
            diary,
            page_invite,
            page_invite_token,
        })
    }
}

/// What the server remembers of the member's program: that it has read and changed something.
async fn use_token(db: &TestDb, workspace: &Fixture) -> anyhow::Result<()> {
    sqlx::query(
        "WITH read AS (
           INSERT INTO token_reads (workspace_id, token_id, day, user_id, token_name, pages)
           VALUES ($1, $3, '2026-12-25', $2, 'Script', 1)
         ) INSERT INTO token_activity
                  (workspace_id, id, user_id, token_id, token_name, via, operation, outcome)
           VALUES ($1, uuidv7(), $2, $3, 'Script', 'rest', 'create_page', 'done')",
    )
    .bind(workspace.id.0)
    .bind(workspace.member.id.0)
    .bind(workspace.token.0)
    .execute(db.pool())
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_keep_their_order_however_many_there_are() {
        for (index, expected) in [
            (0, "a0"),
            (61, "az"),
            (62, "b00"),
            (62 + 3843, "bzz"),
            (62 + 3844, "c000"),
        ] {
            assert_eq!(position(index), expected);
        }
        let positions: Vec<String> = (0..250_000).map(position).collect();
        assert!(positions.is_sorted_by(|a, b| a < b));
    }
}
