//! `x-effect`, by what happens. After `read` everything is as it was, but for what is written down about a
//! reading ([`is_note_of_a_reading`]), and after `add` everything that was there is as it was. A route after which people can see or do more or less than before has the effect
//! `share`, or `destroy`. Whoever asks a person before such a route is called goes by that word, and a
//! name or a body does not always tell.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use zettel_ops::Effect;
use zettel_test_support::TestDb;

use super::world::all_rows;

/// What is stored, at one moment.
pub(super) struct Rows {
    access: Access,
    /// Every row of every table.
    all: BTreeSet<String>,
}

impl Rows {
    pub(super) async fn read(db: &TestDb) -> Result<Self> {
        Ok(Self {
            access: Access::read(db).await?,
            all: all_rows(db).await?,
        })
    }
}

/// Who can do what, at one moment.
struct Access {
    /// Each with the ids of what it is about after the `|`.
    rows: BTreeSet<String>,
    /// Every workspace, person, space, page and group.
    ids: BTreeSet<String>,
    /// The pages in the trash. A public link ends when its page goes there, and that a page cannot be found any
    /// more where it was is what the trash is for.
    trashed: BTreeSet<String>,
}

impl Access {
    async fn read(db: &TestDb) -> Result<Self> {
        let rows = db
            .texts(
                "SELECT concat_ws(' ', 'grant', g.access_list_id, g.user_id, g.group_id, g.level) || '|' ||
                        concat_ws(',', g.workspace_id, l.space_id, l.page_id, g.user_id, g.group_id)
                   FROM access_grants g JOIN access_lists l ON l.id = g.access_list_id
                 UNION ALL
                 SELECT concat_ws(' ', 'list', id, 'below', inherits_from) || '|' ||
                        concat_ws(',', workspace_id, space_id, page_id) FROM access_lists
                 UNION ALL
                 SELECT concat_ws(' ', 'member', user_id, role) || '|' ||
                        concat_ws(',', workspace_id, user_id) FROM memberships
                 UNION ALL
                 SELECT concat_ws(' ', 'in group', group_id, user_id) || '|' ||
                        concat_ws(',', workspace_id, group_id, user_id) FROM group_members
                 UNION ALL
                 SELECT concat_ws(' ', 'page', id, 'uses', access_list_id) || '|' ||
                        concat_ws(',', workspace_id, id) FROM pages
                 UNION ALL
                 SELECT concat_ws(' ', 'token', id, scope) || '|' ||
                        concat_ws(',', workspace_id, user_id) FROM api_tokens
                 UNION ALL
                 SELECT concat_ws(' ', 'invite', id, md5(token_sha256), accepted_at) || '|' ||
                        workspace_id FROM invites
                 UNION ALL
                 SELECT concat_ws(' ', 'public link', page_id, shows, ends_at, md5(secret_sha256)) || '|' ||
                        concat_ws(',', workspace_id, page_id) FROM public_links
                 UNION ALL
                 SELECT concat_ws(' ', 'account', id, instance_role, disabled_at) || '|' || id FROM users
                 UNION ALL
                 SELECT concat_ws(' ', 'connected', user_id, admin_group) || '|' || user_id
                   FROM identities
                 UNION ALL
                 SELECT concat_ws(' ', 'reset link', user_id, md5(token_sha256)) || '|' || user_id
                   FROM password_resets",
                &[],
            )
            .await?;
        let ids = db
            .texts(
                "SELECT id::text FROM workspaces UNION ALL SELECT id::text FROM users
                 UNION ALL SELECT id::text FROM spaces UNION ALL SELECT id::text FROM pages
                 UNION ALL SELECT id::text FROM groups",
                &[],
            )
            .await?;
        let trashed = "SELECT id::text FROM pages WHERE trashed_at IS NOT NULL";
        let trashed = db.texts(trashed, &[]).await?;
        Ok(Self {
            rows: rows.into_iter().flatten().collect(),
            ids: ids.into_iter().flatten().collect(),
            trashed: trashed.into_iter().flatten().collect(),
        })
    }

    /// What is different in `after`, as far as it is about things that were there before. What a new
    /// page, person or workspace comes with takes nothing from anybody and shows nobody anything old.
    fn changed(&self, after: &Self) -> Result<Vec<String>> {
        let mut changed = Vec::new();
        for row in self.rows.symmetric_difference(&after.rows) {
            let (what, about) = row.split_once('|').context("no ids")?;
            let went_to_the_trash = what.starts_with("public link ")
                && !after.rows.contains(row)
                && about.split(',').any(|id| after.trashed.contains(id));
            if about.split(',').all(|id| self.ids.contains(id)) && !went_to_the_trash {
                changed.push(what.to_owned());
            }
        }
        Ok(changed)
    }
}

/// Whether a new row is what a route that only reads may leave behind: the line in the log of a workspace which
/// says that the address of a public link was shown again. That hands out a secret, so it is written down each
/// time, and changes nothing that was there.
fn is_note_of_a_reading(row: &str) -> bool {
    row.starts_with("audit_log ") && row.contains("\"action\": \"public_link_address_shown\"")
}

/// Whether two rows are of one page, and differ in nothing but the version that search compares.
fn is_page_to_read_again(before: &str, after: &str) -> bool {
    let page = |row: &str| -> Option<serde_json::Value> {
        let mut page: serde_json::Value = serde_json::from_str(row.strip_prefix("pages ")?).ok()?;
        page.as_object_mut()?.remove("search_version")?;
        Some(page)
    };
    page(before).is_some_and(|before| Some(before) == page(after))
}

/// Fails if something changed between `before` and `after` that `effect` does not say.
pub(super) fn check(effect: Option<Effect>, before: &Rows, after: &Rows) -> Result<()> {
    let gone: Vec<_> = before.all.difference(&after.all).collect();
    let new: Vec<_> = after.all.difference(&before.all).collect();
    let is_kept = match effect {
        Some(Effect::Read) => gone.is_empty() && new.iter().all(|row| is_note_of_a_reading(row)),
        // A sum of what is there changes with it, and search reads the page again that a comment is about.
        Some(Effect::Add) => gone.iter().all(|row| {
            row.starts_with("workspace_storage ")
                || new.iter().any(|new| is_page_to_read_again(row, new))
        }),
        Some(Effect::Change | Effect::Share | Effect::Destroy) | None => true,
    };
    ensure!(
        is_kept,
        "the effect is {effect:?}, and {gone:?} became {new:?}"
    );
    let changed = before.access.changed(&after.access)?;
    ensure!(
        changed.is_empty() || effect >= Some(Effect::Share),
        "who can do what has changed, and the effect is {effect:?}: {changed:?}"
    );
    Ok(())
}

#[test]
fn a_route_that_does_not_say_that_it_shares_is_found() -> Result<()> {
    let set = |items: &[&str]| items.iter().map(|item| (*item).to_owned()).collect();
    let state = |rows: &[&str], ids: &[&str]| Rows {
        access: Access {
            rows: set(rows),
            ids: set(ids),
            trashed: BTreeSet::new(),
        },
        all: BTreeSet::new(),
    };
    let before = state(
        &["page p uses l|w,p", "member u guest|w,u"],
        &["w", "p", "u"],
    );
    let same = state(
        &["page p uses l|w,p", "member u guest|w,u"],
        &["w", "p", "u"],
    );
    let new = state(
        &[
            "page p uses l|w,p",
            "member u guest|w,u",
            "page q uses l|w,q",
            "member v owner|x,u",
        ],
        &["w", "p", "u", "q", "x"],
    );
    let moved = state(
        &["page p uses k|w,p", "member u guest|w,u"],
        &["w", "p", "u"],
    );
    let removed = state(&["page p uses l|w,p"], &["w", "p"]);
    let added = state(
        &[
            "page p uses l|w,p",
            "member u guest|w,u",
            "grant k u 10|w,p,u",
        ],
        &["w", "p", "u"],
    );
    for (after, is_shared) in [
        (&same, false),
        (&new, false),
        (&moved, true),
        (&removed, true),
        (&added, true),
    ] {
        for (effect, tells) in [
            (None, false),
            (Some(Effect::Change), false),
            (Some(Effect::Share), true),
            (Some(Effect::Destroy), true),
        ] {
            let found = check(effect, &before, after).is_err();
            assert_eq!(found, is_shared && !tells, "{effect:?}");
        }
    }
    Ok(())
}

#[test]
fn a_route_that_does_more_than_read_or_add_is_found() {
    let state = |rows: &[&str]| Rows {
        access: Access {
            rows: BTreeSet::new(),
            ids: BTreeSet::new(),
            trashed: BTreeSet::new(),
        },
        all: rows.iter().map(|row| (*row).to_owned()).collect(),
    };
    let before = state(&["a", "b"]);
    for (after, reads, adds) in [
        (state(&["a", "b"]), true, true),
        (state(&["a", "b", "c"]), false, true),
        (state(&["a", "c"]), false, false),
        (state(&["a"]), false, false),
    ] {
        let fits = |effect| check(Some(effect), &before, &after).is_ok();
        assert_eq!((fits(Effect::Read), fits(Effect::Add)), (reads, adds));
        assert!(fits(Effect::Change));
    }
    // A page that search has to read again, and nothing else about it.
    let page =
        |title, version| format!(r#"pages {{"title": "{title}", "search_version": {version}}}"#);
    let adds = |after: String| {
        let before = state(&[&page("Plan", 1)]);
        check(Some(Effect::Add), &before, &state(&[&after])).is_ok()
    };
    assert!(adds(page("Plan", 2)));
    assert!(!adds(page("Budget", 2)));
    // What is written down about a reading, and nothing else of the log.
    let shown = r#"audit_log {"id": "1", "action": "public_link_address_shown", "detail": null}"#;
    let other = r#"audit_log {"id": "1", "action": "public_link_renewed", "detail": "public_link_address_shown"}"#;
    let reads = |rows: &[&str]| check(Some(Effect::Read), &before, &state(rows)).is_ok();
    assert!(reads(&["a", "b", shown]));
    assert!(!reads(&["a", "b", other]));
    assert!(!reads(&["a", shown]));
}
