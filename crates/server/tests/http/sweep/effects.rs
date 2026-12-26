//! `x-effect`, by what happens. A route after which people can see or do more or less than before has
//! the effect `share`, or `destroy`. Whoever asks a person before such a route is called goes by that
//! word, and a name or a body does not always tell.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, ensure};
use zettel_test_support::TestDb;

/// Routes from before `x-effect` that change who can do what, and do not say so. The sweep fails on one
/// that says it, so the list can only get shorter.
const NOT_NAMED: &[&str] = &[
    "DELETE /api/workspaces/{workspace_id}",
    "DELETE /api/workspaces/{workspace_id}/groups/{group_id}",
    "DELETE /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
    "DELETE /api/workspaces/{workspace_id}/members/{user_id}",
    "PATCH /api/workspaces/{workspace_id}/members/{user_id}",
    "PUT /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}",
];

/// Who can do what, at one moment.
pub(super) struct AccessRows {
    /// Each with the ids of what it is about after the `|`.
    rows: BTreeSet<String>,
    /// Every workspace, person, space, page and group.
    ids: BTreeSet<String>,
}

impl AccessRows {
    pub(super) async fn read(db: &TestDb) -> Result<Self> {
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
                        concat_ws(',', workspace_id, id) FROM pages",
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
        Ok(Self {
            rows: rows.into_iter().flatten().collect(),
            ids: ids.into_iter().flatten().collect(),
        })
    }

    /// What is different in `after`, as far as it is about things that were there before. What a new
    /// page, person or workspace comes with takes nothing from anybody and shows nobody anything old.
    fn changed(&self, after: &Self) -> Result<Vec<String>> {
        let mut changed = Vec::new();
        for row in self.rows.symmetric_difference(&after.rows) {
            let (what, about) = row.split_once('|').context("no ids")?;
            if about.split(',').all(|id| self.ids.contains(id)) {
                changed.push(what.to_owned());
            }
        }
        Ok(changed)
    }
}

/// Fails if access changed between `before` and `after` and `effect` does not say so.
pub(super) fn check(
    op: &str,
    effect: Option<&str>,
    before: &AccessRows,
    after: &AccessRows,
) -> Result<()> {
    let changed = before.changed(after)?;
    let is_silent = !changed.is_empty() && !matches!(effect, Some("share" | "destroy"));
    let is_listed = NOT_NAMED.contains(&op);
    ensure!(
        !is_silent || is_listed,
        "who can do what has changed, and the effect is {effect:?}: {changed:?}"
    );
    ensure!(is_silent || !is_listed, "take it out of NOT_NAMED");
    Ok(())
}

#[test]
fn a_route_that_does_not_say_that_it_shares_is_found() -> Result<()> {
    let set = |items: &[&str]| items.iter().map(|item| (*item).to_owned()).collect();
    let state = |rows: &[&str], ids: &[&str]| AccessRows {
        rows: set(rows),
        ids: set(ids),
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
            (Some("change"), false),
            (Some("share"), true),
            (Some("destroy"), true),
        ] {
            let found = check("GET /", effect, &before, after).is_err();
            assert_eq!(found, is_shared && !tells, "{effect:?}");
        }
    }
    Ok(())
}
