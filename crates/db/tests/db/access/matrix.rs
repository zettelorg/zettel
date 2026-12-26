//! Every role, against every way to be granted something on a page's own list and on the one above
//! it, for each kind of list. What is expected comes from the rules, as they are written for people:
//!
//! - A role by itself opens nothing.
//! - A grant counts for the person it names, for whoever is in the group it names, or for everyone in
//!   the workspace, which does not include guests.
//! - A page without a list of its own has the one above it. An extending list adds to the one above; a
//!   restricted one stands alone.
//! - The highest grant counts, and a guest never has more than `edit`.
//! - Someone who has left has nothing.

use anyhow::Result;
use zettel_api::{AccessLevel, ApiErrorCode, Grantee, GroupId, PageId, ParentRef, Placement};
use zettel_db::Scope;
use zettel_test_support::fixtures::{Actor, Fixture, Tree};

use crate::support::{refused_as, scope, world};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Person {
    Owner,
    Admin,
    Member,
    Guest,
    Removed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum To {
    /// To the person who reads.
    Them,
    /// To a group they are in.
    TheirGroup,
    Everyone,
}

type Grant = Option<(To, AccessLevel)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Inherited,
    Extended,
    Restricted,
}

/// A page below another one, which stands alone.
#[derive(Debug, Clone, Copy)]
struct Case {
    kind: Kind,
    /// On the list of the page above.
    above: Grant,
    /// On the page's own list.
    own: Grant,
}

const LEVELS: [AccessLevel; 4] = [
    AccessLevel::View,
    AccessLevel::Comment,
    AccessLevel::Edit,
    AccessLevel::Full,
];

fn every_grant() -> Vec<Grant> {
    let mut grants = vec![None];
    for to in [To::Them, To::TheirGroup, To::Everyone] {
        grants.extend(LEVELS.map(|level| Some((to, level))));
    }
    grants
}

fn every_case() -> Vec<Case> {
    let mut cases = Vec::new();
    for above in every_grant() {
        let (kind, own) = (Kind::Inherited, None);
        cases.push(Case { kind, above, own });
        for own in every_grant() {
            for kind in [Kind::Extended, Kind::Restricted] {
                cases.push(Case { kind, above, own });
            }
        }
    }
    cases
}

/// What `person` may do where only these grants count.
fn best_of(person: Person, grants: &[Grant]) -> Option<AccessLevel> {
    let highest = if person == Person::Guest {
        AccessLevel::Edit
    } else {
        AccessLevel::Full
    };
    grants
        .iter()
        .flatten()
        .filter(|(to, _)| match (person, to) {
            (Person::Removed, _) | (Person::Guest, To::Everyone) => false,
            (Person::Owner | Person::Admin | Person::Member, _)
            | (Person::Guest, To::Them | To::TheirGroup) => true,
        })
        .map(|(_, level)| (*level).min(highest))
        .max()
}

fn expected(person: Person, case: Case) -> Option<AccessLevel> {
    match case.kind {
        Kind::Inherited => best_of(person, &[case.above]),
        Kind::Extended => best_of(person, &[case.above, case.own]),
        Kind::Restricted => best_of(person, &[case.own]),
    }
}

/// The two pages of a case.
struct Made {
    case: Case,
    above: PageId,
    page: PageId,
}

struct Workshop<'a> {
    tree: Tree<'a>,
    everybody: &'a [&'a Actor],
    group: GroupId,
}

impl Workshop<'_> {
    async fn grant(&self, list: zettel_api::AccessListId, grant: Grant) -> Result<()> {
        let Some((to, level)) = grant else {
            return Ok(());
        };
        let grantees = match to {
            To::Them => self
                .everybody
                .iter()
                .map(|actor| Grantee::User { user_id: actor.id })
                .collect(),
            To::TheirGroup => vec![Grantee::Group {
                group_id: self.group,
            }],
            To::Everyone => vec![Grantee::Everyone],
        };
        for grantee in grantees {
            self.tree.grant(list, grantee, level).await?;
        }
        Ok(())
    }

    async fn make(&self, top: ParentRef, case: Case) -> Result<Made> {
        let above = self.tree.page(top, "above").await?;
        self.grant(self.tree.restrict(above).await?, case.above)
            .await?;
        let page = self
            .tree
            .page(ParentRef::Page { page_id: above }, "page")
            .await?;
        match case.kind {
            Kind::Inherited => {}
            Kind::Extended => self.grant(self.tree.extend(page).await?, case.own).await?,
            Kind::Restricted => {
                self.grant(self.tree.restrict(page).await?, case.own)
                    .await?
            }
        }
        Ok(Made { case, above, page })
    }
}

#[tokio::test]
async fn everybody_has_exactly_what_the_rules_give_them() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let gone = world
        .a
        .person(&test_db, "Gone", zettel_api::WorkspaceRole::Member)
        .await?;
    let Fixture {
        owner,
        admin,
        member,
        guest,
        ..
    } = &world.a;
    let everybody = [owner, admin, member, guest, &gone];
    let workshop = Workshop {
        tree: Tree::new(&test_db, &world.a),
        group: world.a.group_of(&test_db, "All", &everybody).await?,
        everybody: &everybody,
    };
    // Nobody can open the space, so the pages in it stand for themselves.
    let space = workshop.tree.team_space("Closed").await?;
    let mut made = Vec::new();
    for case in every_case() {
        made.push(workshop.make(space.top(), case).await?);
    }
    assert_eq!(made.len(), 13 + 2 * 13 * 13);

    let mut readers: Vec<(Person, Scope)> = Vec::new();
    for (person, actor) in [
        (Person::Owner, owner),
        (Person::Admin, admin),
        (Person::Member, member),
        (Person::Guest, guest),
        (Person::Removed, &gone),
    ] {
        readers.push((person, scope(&db, actor, world.a.id).await?));
    }
    // With the scope still in hand, as a request has that began before.
    test_db
        .run(
            "DELETE FROM memberships WHERE user_id = $1::uuid",
            &[&gone.id.0.to_string()],
        )
        .await?;

    for (person, scope) in &readers {
        for (index, Made { case, above, page }) in made.iter().enumerate() {
            let what = format!("{person:?}, {case:?}");
            let level = expected(*person, *case);
            let above_is_seen = best_of(*person, &[case.above]).is_some();
            let need = LEVELS[index % LEVELS.len()];
            let found = db.page_access(scope, *page, need).await;
            match (found, level) {
                (Ok(access), Some(level)) if need <= level => {
                    assert_eq!(access.level(), level, "{what}");
                    assert_eq!(access.space_id(), None, "{what}");
                    let placement = if above_is_seen {
                        Placement::Child { parent_id: *above }
                    } else {
                        Placement::Detached
                    };
                    assert_eq!(access.placement(), placement, "{what}");
                }
                (refused, Some(level)) if need > level => {
                    let refused = refused_as(refused);
                    assert_eq!(refused, Some(ApiErrorCode::Forbidden), "{what}, {need:?}");
                }
                (refused, None) => {
                    let refused = refused_as(refused);
                    assert_eq!(refused, Some(ApiErrorCode::NotFound), "{what}");
                }
                (wrong, _) => panic!("{what}, {need:?}: {wrong:?}"),
            }
        }
    }
    test_db.close().await
}
