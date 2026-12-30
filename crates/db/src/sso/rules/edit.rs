//! Setting the rules in the browser.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, GroupEffect, InstanceRole, Made, NewSsoRule, SsoRule, SsoRuleEdit, SsoRuleEffect,
    SsoRuleId, SsoRulePlace, SsoRulePreview, SsoRuleStanding, StoredSsoRule, UserId, WorkspaceId,
    WorkspaceName, WorkspaceRole, WorkspaceSlug,
};

use super::GroupRules;
use super::happened::carry_out;
use super::preview::{Change, place_of, preview, seen};
use super::stored::{AllRules, Stored, edited, slug_of, stored};
use crate::identity::disabling::lock_admins;
use crate::principal::still_admin;
use crate::sso::asking::ask_about_everybody;
use crate::write::{WriteTx, retry};
use crate::{Actor, Constraint, Db, DbError, InstanceAdmin, InstanceAudit, Refusal};

/// They are all looked at for each person who signs in.
const MOST_RULES: usize = 200;

const NO_RULE: Refusal = Refusal::new(
    ApiErrorCode::NotFound,
    "there is no such rule, or it has nothing of that kind to change",
);
const SAME_RULE: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "there is a rule for this group and this place already: change that one",
);
const IN_THE_SETTINGS: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "the settings of this server have a rule for this group and this place, which counts in its place",
);
const TOO_MANY: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "a server has at most 200 such rules",
);
const SOMETHING_ELSE: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this would do something else by now than what was shown: look at it again",
);

/// A change that is possible, with what the rules are then.
struct Ready {
    about: SsoRule,
    after: AllRules,
    /// The workspace that is made along with it.
    make: Option<(WorkspaceName, WorkspaceSlug)>,
}

/// Refuses what cannot be meant.
fn ready(
    settings: GroupRules<'_>,
    stored: &[Stored],
    edit: &SsoRuleEdit,
) -> Result<Ready, Refusal> {
    let before = AllRules::new(settings, stored.iter().map(|it| &it.rule));
    let mut make = None;
    if let SsoRuleEdit::Add { rule } = edit {
        let new = rule.rule();
        if AllRules::new(settings, []).has(&new) {
            return Err(IN_THE_SETTINGS);
        }
        if before.has(&new) {
            return Err(SAME_RULE);
        }
        if stored.len() >= MOST_RULES {
            return Err(TOO_MANY);
        }
        if let NewSsoRule::Workspace {
            make: Some(name),
            workspace,
            ..
        } = rule
        {
            make = Some((name.clone(), workspace.clone()));
        }
    }
    let (rules, about) = edited(stored, edit).ok_or(NO_RULE)?;
    Ok(Ready {
        about,
        after: AllRules::new(settings, &rules),
        make,
    })
}

impl Ready {
    async fn preview(
        &self,
        conn: &mut PgConnection,
        edit: &SsoRuleEdit,
        by: UserId,
    ) -> Result<SsoRulePreview, DbError> {
        if let Some((_, slug)) = &self.make
            && is_taken(&mut *conn, slug).await?
        {
            return Err(Constraint::SlugTaken.refusal().into());
        }
        let change = Change {
            edit,
            about: &self.about,
            after: &self.after,
            maker: self.make.as_ref().map(|_| by),
        };
        preview(conn, &change).await
    }
}

async fn is_taken(conn: &mut PgConnection, slug: &WorkspaceSlug) -> Result<bool, DbError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM workspaces WHERE slug = $1 AND deleted_at IS NULL)",
    )
    .bind(slug.as_str())
    .fetch_one(conn)
    .await?)
}

impl Db {
    /// The rules that were set in the browser. `settings` has the others.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn stored_sso_rules(
        &self,
        _admin: &InstanceAdmin,
        settings: GroupRules<'_>,
    ) -> Result<Vec<StoredSsoRule>, DbError> {
        let mut conn = self.pool.acquire().await?;
        let of_settings = AllRules::new(settings, []);
        let mut shown = Vec::new();
        for Stored {
            id,
            rule,
            made_by,
            made_at,
        } in stored(&mut conn).await?
        {
            let standing = if of_settings.has(&rule) {
                SsoRuleStanding::Overruled
            } else {
                standing(&mut conn, &rule).await?
            };
            shown.push(StoredSsoRule {
                id,
                rule,
                standing,
                made_by,
                made_at: made_at.into(),
            });
        }
        Ok(shown)
    }

    /// What a change of the rules would do. It changes nothing.
    ///
    /// # Errors
    ///
    /// `not_found` for a rule that there is not. `conflict` if there is one for the same group and place, or there are
    /// too many. `slug_taken` if a workspace that is to be made is there. Otherwise fails if a query fails.
    pub async fn preview_sso_rules(
        &self,
        admin: &InstanceAdmin,
        settings: GroupRules<'_>,
        edit: &SsoRuleEdit,
    ) -> Result<SsoRulePreview, DbError> {
        let mut conn = self.pool.acquire().await?;
        let stored = stored(&mut conn).await?;
        let ready = ready(settings, &stored, edit)?;
        ready.preview(&mut conn, edit, admin.user_id()).await
    }

    /// Changes the rules, and does what they say from then on in the workspace that the change is about: for everybody who
    /// is connected, by the groups that the provider named last. With it the workspace is made that a new rule asks for,
    /// and `admin` owns it. Everybody who can be asked about at the provider is asked about soon, for what is newer there.
    ///
    /// `seen` is of the preview that `admin` was shown. All of it is one transaction, which tells what it has changed: if
    /// that is anything else than what was shown, nothing is.
    ///
    /// # Errors
    ///
    /// As for [`Db::preview_sso_rules`], and `conflict` if the change does something else than what was shown.
    /// `forbidden` if `admin` is none any more.
    pub async fn change_sso_rules(
        &self,
        admin: &InstanceAdmin,
        settings: GroupRules<'_>,
        edit: &SsoRuleEdit,
        seen: &str,
    ) -> Result<(), DbError> {
        let change = Asked {
            admin,
            settings,
            edit,
            seen,
        };
        retry(|| self.change_sso_rules_once(&change)).await
    }

    async fn change_sso_rules_once(&self, change: &Asked<'_>) -> Result<(), DbError> {
        // Which workspace it is never changes for a rule.
        let Some((slug, workspace)) = self.workspace_of(change.edit).await? else {
            let mut tx = self.write(change.admin).await?;
            let ready = change.take_up(tx.conn()).await?;
            return match &ready.make {
                Some(new) => change.make(tx, new, &ready).await,
                None => {
                    let place = place_of(tx.conn(), &ready.about).await?;
                    if place != SsoRulePlace::NoWorkspace {
                        // Somebody has made it at this moment.
                        return Err(SOMETHING_ELSE.into());
                    }
                    change.agree(tx.conn(), &ready.about, (place, &[])).await?;
                    tx.commit().await
                }
            };
        };
        let tx = self.write_for_the_server(workspace, change.admin).await;
        let mut tx = match tx {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Err(SOMETHING_ELSE.into()),
            tx => tx?,
        };
        let ready = change.take_up(tx.conn()).await?;
        if ready.make.is_some() {
            return Err(Constraint::SlugTaken.refusal().into());
        }
        let place = place_of(tx.conn(), &ready.about).await?;
        let rules = ready.after.rules();
        let (mut tx, effects) = carry_out(tx, (workspace, &slug), rules).await?;
        let done = (place, effects.as_slice());
        change.agree(tx.conn(), &ready.about, done).await?;
        tx.commit().await
    }

    /// The workspace that a change is about, if it is there.
    async fn workspace_of(
        &self,
        edit: &SsoRuleEdit,
    ) -> Result<Option<(WorkspaceSlug, WorkspaceId)>, DbError> {
        let mut conn = self.pool.acquire().await?;
        let stored = stored(&mut conn).await?;
        let (_, about) = edited(&stored, edit).ok_or(NO_RULE)?;
        let slug = slug_of(&about);
        let found: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM workspaces WHERE slug = $1 AND deleted_at IS NULL")
                .bind(slug.as_str())
                .fetch_optional(&mut *conn)
                .await?;
        Ok(found.map(|id| (slug.clone(), WorkspaceId(id))))
    }
}

/// A change that somebody has said yes to.
struct Asked<'a> {
    admin: &'a InstanceAdmin,
    settings: GroupRules<'a>,
    edit: &'a SsoRuleEdit,
    seen: &'a str,
}

impl Asked<'_> {
    /// Stores the change. If it leads into a workspace, that is locked already, and this lock was taken before it.
    async fn take_up(&self, conn: &mut PgConnection) -> Result<Ready, DbError> {
        // Whoever changes rules takes turns here, too.
        lock_admins(&mut *conn).await?;
        still_admin(&mut *conn, self.admin).await?;
        let stored = stored(&mut *conn).await?;
        let ready = ready(self.settings, &stored, self.edit)?;
        let (by, issuer) = (self.admin.user_id(), self.settings.issuer);
        store(&mut *conn, self.edit, &ready.about, (by, issuer)).await?;
        Ok(ready)
    }

    async fn make(
        &self,
        tx: WriteTx,
        (name, slug): &(WorkspaceName, WorkspaceSlug),
        ready: &Ready,
    ) -> Result<(), DbError> {
        let by = self.admin.user_id();
        let tx = tx
            .new_workspace(name, slug, (by, InstanceRole::Admin))
            .await?;
        let tx = tx.join(by, WorkspaceRole::Owner).await?;
        let workspace_id = tx.scope().workspace_id();
        let into = (workspace_id, slug);
        let (tx, effects) = carry_out(tx.hand_over(), into, ready.after.rules()).await?;
        let mut tx = tx.go_on_as(by).await?;
        tx.tell_made(Made::Workspace { workspace_id });
        let done = (SsoRulePlace::WillBeMade, effects.as_slice());
        self.agree(tx.conn(), &ready.about, done).await?;
        tx.commit().await
    }

    /// Refuses what was done, unless it is what was shown. Then everybody is asked about soon.
    ///
    /// The caller commits after it, and takes no other lock: this one has the tokens of everybody, without their accounts,
    /// which come first for whoever signs somebody in or stores an answer.
    async fn agree(
        &self,
        conn: &mut PgConnection,
        about: &SsoRule,
        (place, effects): (SsoRulePlace, &[SsoRuleEffect]),
    ) -> Result<(), DbError> {
        if seen((self.edit, about), place, effects) != self.seen {
            return Err(SOMETHING_ELSE.into());
        }
        ask_about_everybody(conn, self.settings.issuer).await
    }
}

async fn standing(conn: &mut PgConnection, rule: &SsoRule) -> Result<SsoRuleStanding, DbError> {
    Ok(match place_of(conn, rule).await? {
        SsoRulePlace::NoWorkspace => SsoRuleStanding::NoWorkspace,
        SsoRulePlace::NoGroup => SsoRuleStanding::NoGroup,
        SsoRulePlace::There | SsoRulePlace::WillBeMade => SsoRuleStanding::Counts,
    })
}

async fn store(
    conn: &mut PgConnection,
    edit: &SsoRuleEdit,
    about: &SsoRule,
    (by, issuer): (UserId, &str),
) -> Result<(), DbError> {
    let entry = match edit {
        SsoRuleEdit::Add { .. } => {
            let id = insert(&mut *conn, about, by).await?;
            if let (SsoRule::Group { .. }, false) = (about, issuer.is_empty()) {
                note_fills(&mut *conn).await?;
            }
            InstanceAudit::SsoRuleAdded { id, rule: about }
        }
        SsoRuleEdit::Change {
            rule_id,
            role,
            effect,
        } => {
            sqlx::query("UPDATE sso_rules SET role = $2, follows = $3 WHERE id = $1")
                .bind(rule_id.0)
                .bind(role.as_str())
                .bind(*effect == GroupEffect::Follow)
                .execute(&mut *conn)
                .await?;
            InstanceAudit::SsoRuleChanged {
                id: *rule_id,
                rule: about,
            }
        }
        SsoRuleEdit::Remove { rule_id } => {
            // The note that a group is filled goes with it.
            sqlx::query("DELETE FROM sso_rules WHERE id = $1")
                .bind(rule_id.0)
                .execute(&mut *conn)
                .await?;
            InstanceAudit::SsoRuleRemoved {
                id: *rule_id,
                rule: about,
            }
        }
    };
    entry.record(conn, Actor::Account(by)).await
}

async fn insert(conn: &mut PgConnection, rule: &SsoRule, by: UserId) -> Result<SsoRuleId, DbError> {
    let id = SsoRuleId::generate();
    let (gives, group, workspace) = match rule {
        SsoRule::Workspace { rule } => ("workspace", &rule.group, &rule.workspace),
        SsoRule::Group { rule } => ("group", &rule.group, &rule.workspace),
    };
    let (role, follows, fills) = match rule {
        SsoRule::Workspace { rule } => {
            let follows = rule.effect == GroupEffect::Follow;
            (Some(rule.role.as_str()), Some(follows), None)
        }
        SsoRule::Group { rule } => (None, None, Some(rule.fills.as_str())),
    };
    sqlx::query(
        "INSERT INTO sso_rules (id, gives, provider_group, workspace_slug, role, follows, fills, made_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id.0)
    .bind(gives)
    .bind(group)
    .bind(workspace.as_str())
    .bind(role)
    .bind(follows)
    .bind(fills)
    .bind(by.0)
    .execute(conn)
    .await?;
    Ok(id)
}

/// Writes down which groups the rules here fill, beside those that the settings fill, for everybody who would change one
/// by hand.
pub(in crate::sso) async fn note_fills(conn: &mut PgConnection) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO sso_group_rules (workspace_slug, group_name, provider_group, rule_id)
         SELECT workspace_slug, fills, provider_group, id FROM sso_rules WHERE gives = 'group'
         ON CONFLICT DO NOTHING",
    )
    .execute(conn)
    .await?;
    Ok(())
}
