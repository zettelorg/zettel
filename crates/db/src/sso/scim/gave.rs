//! What the list says about somebody's groups, written down for the rules (`identities.provider_groups`). Always for all the
//! people of one group at once: there can be thousands, and only those are touched for whom something is different.
//!
//! Whoever calls these holds the list. The accounts are locked here, before anything of a connection is written: whoever
//! signs somebody in, or stores what the provider has answered about them, does so too.

use sqlx::PgConnection;
use uuid::Uuid;

use super::hold::{has_by, may_leave};
use crate::DbError;

async fn lock_accounts(
    conn: &mut PgConnection,
    issuer: &str,
    people: &[Uuid],
) -> Result<(), DbError> {
    sqlx::query(
        "SELECT 1 FROM users u
          WHERE u.id IN (SELECT i.user_id FROM identities i JOIN scim_people p ON p.issuer = i.issuer AND p.subject = i.subject
                          WHERE p.issuer = $1 AND p.id = ANY($2))
          ORDER BY u.id FOR NO KEY UPDATE",
    )
    .bind(issuer)
    .bind(people)
    .execute(conn)
    .await?;
    Ok(())
}

/// For whoever is connected and of whom nobody has ever named the groups: they are taken for being in every group because of
/// which they have something, as known from before. So nothing is taken from them that nobody has said, and what is said
/// from now on counts. What everybody has is no group, and stays without one.
async fn begin_to_know(
    conn: &mut PgConnection,
    issuer: &str,
    people: &[Uuid],
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE identities i SET provider_groups = b.groups, old_groups = b.groups
           FROM scim_people p
           CROSS JOIN LATERAL (SELECT i.user_id FROM identities i WHERE i.issuer = p.issuer AND i.subject = p.subject) c
           CROSS JOIN LATERAL (SELECT ARRAY(SELECT provider_group FROM membership_rules WHERE user_id = c.user_id AND provider_group <> '*'
                                            UNION SELECT provider_group FROM group_members
                                                   WHERE user_id = c.user_id AND provider_group <> '*'
                                             ORDER BY 1) AS groups) b
          WHERE p.issuer = $1 AND p.id = ANY($2) AND i.issuer = p.issuer AND i.subject = p.subject
            AND i.provider_groups IS NULL",
    )
    .bind(issuer)
    .bind(people)
    .execute(conn)
    .await?;
    Ok(())
}

/// The provider is asked about whoever can be asked about: it may know more than the list says.
async fn ask_soon(conn: &mut PgConnection, issuer: &str, people: &[Uuid]) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE sso_refresh_tokens t SET called_at = now(), next_at = least(t.next_at, now())
           FROM scim_people p
          WHERE p.id = ANY($2) AND t.issuer = $1 AND t.subject = p.subject AND t.refused_at IS NULL",
    )
    .bind(issuer)
    .bind(people)
    .execute(conn)
    .await?;
    Ok(())
}

/// These people are in the group `name`. Whoever is held for having left it is not any more.
pub(super) async fn join_group(
    conn: &mut PgConnection,
    issuer: &str,
    name: &str,
    people: &[Uuid],
) -> Result<(), DbError> {
    if people.is_empty() {
        return Ok(());
    }
    lock_accounts(&mut *conn, issuer, people).await?;
    begin_to_know(&mut *conn, issuer, people).await?;
    sqlx::query(
        "UPDATE scim_people SET held_groups = array_remove(held_groups, $2), vouched_groups = array_remove(vouched_groups, $2)
          WHERE id = ANY($1) AND ($2 = ANY(held_groups) OR $2 = ANY(vouched_groups))",
    )
    .bind(people)
    .bind(name)
    .execute(&mut *conn)
    .await?;
    let new: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE identities i
            SET provider_groups = array_append(array_remove(i.provider_groups, $3), $3),
                old_groups = array_remove(i.old_groups, $3),
                follow_due_at = clock_timestamp(), groups_said_at = clock_timestamp()
           FROM scim_people p
          WHERE p.id = ANY($2) AND i.issuer = $1 AND i.subject = p.subject
            AND NOT ($3 = ANY(i.provider_groups) AND $3 <> ALL(i.old_groups))
         RETURNING p.id",
    )
    .bind(issuer)
    .bind(people)
    .bind(name)
    .fetch_all(&mut *conn)
    .await?;
    ask_soon(conn, issuer, &new).await
}

/// These people have left the group `name`. If that takes something from too many at once, the others are held: they keep
/// what it gave, and it gives them nothing new.
pub(super) async fn leave_group(
    conn: &mut PgConnection,
    issuer: &str,
    name: &str,
    people: &[Uuid],
) -> Result<(), DbError> {
    if people.is_empty() {
        return Ok(());
    }
    lock_accounts(&mut *conn, issuer, people).await?;
    begin_to_know(&mut *conn, issuer, people).await?;
    sqlx::query(
        "UPDATE scim_people SET vouched_groups = array_remove(vouched_groups, $2)
          WHERE id = ANY($1) AND $2 = ANY(vouched_groups)",
    )
    .bind(people)
    .bind(name)
    .execute(&mut *conn)
    .await?;
    let losing: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT p.id FROM scim_people p JOIN identities i ON i.issuer = p.issuer AND i.subject = p.subject
          WHERE p.issuer = $1 AND p.id = ANY($2) AND $3 = ANY(i.provider_groups) AND ",
        has_by!("$3"),
        " ORDER BY p.id"
    ))
    .bind(issuer)
    .bind(people)
    .bind(name)
    .fetch_all(&mut *conn)
    .await?;
    let may = if losing.is_empty() {
        std::collections::BTreeSet::new()
    } else {
        may_leave(&mut *conn, issuer, &losing).await?
    };
    let held: Vec<Uuid> = losing.into_iter().filter(|id| !may.contains(id)).collect();
    let gone: Vec<Uuid> = people
        .iter()
        .filter(|id| !held.contains(id))
        .copied()
        .collect();
    drop_group(&mut *conn, issuer, name, &gone).await?;
    if held.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE scim_people p
            SET held_groups = array_append(CASE WHEN p.held_groups_at > coalesce(i.groups_named_at, '-infinity')
                                                THEN array_remove(p.held_groups, $3) ELSE '{}' END, $3),
                held_groups_at = clock_timestamp()
           FROM identities i
          WHERE p.id = ANY($2) AND i.issuer = $1 AND i.subject = p.subject",
    )
    .bind(issuer)
    .bind(&held)
    .bind(name)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE identities i
            SET old_groups = array_append(array_remove(i.old_groups, $3), $3), groups_said_at = clock_timestamp()
           FROM scim_people p WHERE p.id = ANY($2) AND i.issuer = $1 AND i.subject = p.subject",
    )
    .bind(issuer)
    .bind(&held)
    .bind(name)
    .execute(&mut *conn)
    .await?;
    ask_soon(conn, issuer, &held).await
}

/// This is no group of theirs any more, for the rules.
pub(super) async fn drop_group(
    conn: &mut PgConnection,
    issuer: &str,
    name: &str,
    people: &[Uuid],
) -> Result<(), DbError> {
    let gone: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE identities i
            SET provider_groups = array_remove(i.provider_groups, $3), old_groups = array_remove(i.old_groups, $3),
                follow_due_at = clock_timestamp(), groups_said_at = clock_timestamp()
           FROM scim_people p
          WHERE p.id = ANY($2) AND i.issuer = $1 AND i.subject = p.subject AND $3 = ANY(i.provider_groups)
         RETURNING p.id",
    )
    .bind(issuer)
    .bind(people)
    .bind(name)
    .fetch_all(&mut *conn)
    .await?;
    ask_soon(conn, issuer, &gone).await
}

/// Somebody has an account now, and may be in groups on the list already.
pub(in crate::sso) async fn join_all(
    conn: &mut PgConnection,
    issuer: &str,
    subject: &str,
) -> Result<(), DbError> {
    let groups: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT DISTINCT p.id, g.name
           FROM scim_people p JOIN scim_members m ON m.person_id = p.id JOIN scim_groups g ON g.id = m.group_id
          WHERE p.issuer = $1 AND p.subject = $2 ORDER BY g.name",
    )
    .bind(issuer)
    .bind(subject)
    .fetch_all(&mut *conn)
    .await?;
    for (person, name) in groups {
        join_group(&mut *conn, issuer, &name, &[person]).await?;
    }
    Ok(())
}

/// Whoever is known to be in the group `name` only from before. If there is no such group any more, that is over for them
/// as well, and nobody else would ever say so.
pub(super) async fn also_known_as(
    conn: &mut PgConnection,
    issuer: &str,
    name: &str,
) -> Result<Vec<Uuid>, DbError> {
    Ok(sqlx::query_scalar(
        "SELECT p.id FROM scim_people p JOIN identities i ON i.issuer = p.issuer AND i.subject = p.subject
          WHERE p.issuer = $1 AND $2 = ANY(i.old_groups)",
    )
    .bind(issuer)
    .bind(name)
    .fetch_all(conn)
    .await?)
}

/// The provider has taken these people off its list. Their groups of until now are only known from before from here on.
pub(super) async fn go_out_of_sight(
    conn: &mut PgConnection,
    issuer: &str,
    people: &[Uuid],
) -> Result<(), DbError> {
    lock_accounts(&mut *conn, issuer, people).await?;
    begin_to_know(&mut *conn, issuer, people).await?;
    sqlx::query(
        "UPDATE identities i SET old_groups = i.provider_groups, groups_said_at = clock_timestamp()
           FROM scim_people p WHERE p.id = ANY($2) AND i.issuer = $1 AND i.subject = p.subject",
    )
    .bind(issuer)
    .bind(people)
    .execute(conn)
    .await?;
    Ok(())
}

/// A complete synchronisation is through. Whoever is on the list and of whom nobody has ever named the groups is known from
/// now on, so that it shows in which groups the list does not have them. They have what the groups on it give, because the
/// provider finds nothing there that it would have to say once more.
pub(super) async fn know_all(conn: &mut PgConnection, issuer: &str) -> Result<(), DbError> {
    let people: Vec<Uuid> = sqlx::query_scalar(
        "SELECT p.id FROM scim_people p JOIN identities i ON i.issuer = p.issuer AND i.subject = p.subject
          WHERE p.issuer = $1 AND p.is_active AND i.provider_groups IS NULL",
    )
    .bind(issuer)
    .fetch_all(&mut *conn)
    .await?;
    if people.is_empty() {
        return Ok(());
    }
    lock_accounts(&mut *conn, issuer, &people).await?;
    begin_to_know(&mut *conn, issuer, &people).await?;
    let groups: Vec<(String, Vec<Uuid>)> = sqlx::query_as(
        "SELECT g.name, array_agg(DISTINCT m.person_id) FROM scim_members m JOIN scim_groups g ON g.id = m.group_id
          WHERE g.issuer = $1 AND m.person_id = ANY($2) GROUP BY g.name ORDER BY g.name",
    )
    .bind(issuer)
    .bind(&people)
    .fetch_all(&mut *conn)
    .await?;
    for (name, members) in groups {
        join_group(&mut *conn, issuer, &name, &members).await?;
    }
    Ok(())
}
