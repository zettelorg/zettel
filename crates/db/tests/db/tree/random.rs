//! Random changes by four people, one after the other, next to [`Model`]: each has to be made or refused
//! as the model says, and afterwards everything has to be where the model has it.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, bail, ensure};
use proptest::prelude::*;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use uuid::Uuid;
use zettel_api::{
    AccessChangeConsent, AccessLevel, AccessListId, ApiErrorCode, MovePage, PageId, PageOrder,
    ParentRef, RestorePage, SubpageCopy, UserId,
};
use zettel_db::{Db, DbError, Scope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Tree;

use super::model::{Model, Node, Own};
use super::support::new;
use crate::support::{scope, world};

/// Numbers are cut to what there is: one of the four people, a page, or one of the places, which are the
/// spaces and then the pages.
#[derive(Debug, Clone, Copy)]
enum Step {
    Create {
        who: usize,
        place: usize,
    },
    Move {
        who: usize,
        page: usize,
        place: usize,
        agrees: bool,
    },
    Trash {
        who: usize,
        page: usize,
    },
    Restore {
        who: usize,
        page: usize,
        into: Option<usize>,
        agrees: bool,
    },
    Purge {
        who: usize,
        page: usize,
    },
    Duplicate {
        who: usize,
        page: usize,
        all: bool,
    },
    /// `None` takes somebody off the list.
    Grant {
        place: usize,
        to: usize,
        level: Option<AccessLevel>,
    },
    /// Leaves one person on a list that stands alone.
    Restrict {
        page: usize,
        to: usize,
    },
    Inherit {
        page: usize,
    },
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let n = any::<usize>;
    let level = || prop::option::weighted(0.8, prop::sample::select(AccessLevel::ALL.to_vec()));
    let step = prop_oneof![
        5 => (n(), n()).prop_map(|(who, place)| Step::Create { who, place }),
        5 => (n(), n(), n(), prop::bool::weighted(0.7))
            .prop_map(|(who, page, place, agrees)| Step::Move { who, page, place, agrees }),
        3 => (n(), n()).prop_map(|(who, page)| Step::Trash { who, page }),
        4 => (n(), n(), prop::option::of(n()), prop::bool::weighted(0.7))
            .prop_map(|(who, page, into, agrees)| Step::Restore { who, page, into, agrees }),
        2 => (n(), n()).prop_map(|(who, page)| Step::Purge { who, page }),
        2 => (n(), n(), prop::bool::weighted(0.8)).prop_map(|(who, page, all)| Step::Duplicate { who, page, all }),
        3 => (n(), n(), level()).prop_map(|(place, to, level)| Step::Grant { place, to, level }),
        1 => (n(), n()).prop_map(|(page, to)| Step::Restrict { page, to }),
        1 => n().prop_map(|page| Step::Inherit { page }),
    ];
    prop::collection::vec(step, 60)
}

fn consent(agrees: bool) -> AccessChangeConsent {
    if agrees {
        AccessChangeConsent::Accept
    } else {
        AccessChangeConsent::Ask
    }
}

/// What a client gets. Anything that is not an answer is a bug.
fn answer<T>(result: Result<T, DbError>) -> Result<Result<T, ApiErrorCode>> {
    match result {
        Ok(done) => Ok(Ok(done)),
        Err(DbError::Refused(refusal)) => Ok(Err(refusal.code)),
        Err(failed) => Err(failed).context("it failed"),
    }
}

/// How often each kind of change was made, and refused.
type Tally = BTreeMap<&'static str, (u32, u32)>;

struct Run<'a> {
    test_db: &'a TestDb,
    db: &'a Db,
    people: &'a [Scope],
    model: Model,
    tally: &'a mut Tally,
}

impl Run<'_> {
    /// The first one, who starts with full access to everything, more often than the others.
    fn person(&self, index: usize) -> (&Scope, UserId) {
        let index = index % (self.people.len() + 3);
        let person = self.people.get(index).unwrap_or(&self.people[0]);
        (person, person.user_id())
    }

    /// Mostly one that is in the trash, for what can be done with nothing else.
    fn page_in_trash(&self, index: usize) -> Option<PageId> {
        let pages = self.model.pages.iter();
        let trashed = pages.filter(|(_, node)| node.trash_root.is_some());
        let trashed: Vec<PageId> = trashed.map(|(page, _)| *page).collect();
        match index.checked_rem(trashed.len()) {
            Some(at) if !index.is_multiple_of(5) => trashed.get(at).copied(),
            Some(_) | None => self.page(index),
        }
    }

    fn page(&self, index: usize) -> Option<PageId> {
        let count = self.model.pages.len();
        self.model
            .pages
            .keys()
            .nth(index.checked_rem(count)?)
            .copied()
    }

    fn place(&self, index: usize) -> ParentRef {
        let spaces = self.model.spaces;
        let index = index % (spaces.len() + self.model.pages.len());
        match index
            .checked_sub(spaces.len())
            .and_then(|index| self.page(index))
        {
            Some(page_id) => ParentRef::Page { page_id },
            None => spaces[index].top(),
        }
    }

    /// Compares an answer with what the model says, and goes on with `next` if it was a yes.
    fn settle<T, U>(
        &mut self,
        what: &'static str,
        next: Model,
        expected: Result<T, ApiErrorCode>,
        got: Result<U, ApiErrorCode>,
    ) -> Result<Option<(T, U)>> {
        let (made, refused) = self.tally.entry(what).or_default();
        match (expected, got) {
            (Ok(expected), Ok(got)) => {
                *made += 1;
                self.model = next;
                Ok(Some((expected, got)))
            }
            (Err(expected), Err(got)) if expected == got => {
                *refused += 1;
                Ok(None)
            }
            (expected, got) => bail!(
                "the model says {:?}, and the answer is {:?}",
                expected.err(),
                got.err()
            ),
        }
    }

    async fn step(&mut self, step: Step) -> Result<()> {
        let mut next = self.model.clone();
        match step {
            Step::Create { who, place } => {
                let ((scope, who), place) = (self.person(who), self.place(place));
                let asked = new(place, PageOrder::Last, "page")?;
                let made = answer(self.db.create_page(scope, &asked).await)?;
                let node = next.create(who, place);
                if let Some((node, made)) = self.settle("create", next, node, made)? {
                    self.model.pages.insert(made.node.id, node);
                }
            }
            Step::Move {
                who,
                page,
                place,
                agrees,
            } => {
                let Some(page) = self.page(page) else {
                    return Ok(());
                };
                let ((scope, who), parent) = (self.person(who), self.place(place));
                let to = MovePage {
                    parent,
                    order: PageOrder::First,
                    access_change: consent(agrees),
                };
                let moved = answer(self.db.move_page(scope, page, &to).await)?;
                let expected = next.relocate(who, page, parent, agrees);
                self.settle("move", next, expected, moved)?;
            }
            Step::Trash { who, page } => {
                let Some(page) = self.page(page) else {
                    return Ok(());
                };
                let (scope, who) = self.person(who);
                let trashed = answer(self.db.trash_page(scope, page).await)?;
                let expected = next.trash(who, page);
                self.settle("trash", next, expected, trashed)?;
            }
            Step::Restore {
                who,
                page,
                into,
                agrees,
            } => {
                let Some(page) = self.page_in_trash(page) else {
                    return Ok(());
                };
                let (scope, who) = self.person(who);
                let into = into.map(|place| (self.place(place), agrees));
                let to = into.map_or(RestorePage::Original, |(parent, agrees)| {
                    RestorePage::Into {
                        parent,
                        access_change: consent(agrees),
                    }
                });
                let restored = answer(self.db.restore_page(scope, page, &to).await)?;
                let expected = next.restore(who, page, into);
                self.settle("restore", next, expected, restored)?;
            }
            Step::Purge { who, page } => {
                let Some(page) = self.page_in_trash(page) else {
                    return Ok(());
                };
                let (scope, who) = self.person(who);
                let purged = answer(self.db.delete_page(scope, page).await)?;
                let expected = next.purge(who, page);
                self.settle("purge", next, expected, purged)?;
            }
            Step::Duplicate { who, page, all } => self.duplicate(who, page, all).await?,
            Step::Grant { .. } | Step::Restrict { .. } | Step::Inherit { .. } => {
                self.share(step).await?;
            }
        }
        self.check(step).await
    }

    async fn duplicate(&mut self, who: usize, page: usize, all: bool) -> Result<()> {
        let Some(page) = self.page(page) else {
            return Ok(());
        };
        let (scope, who) = self.person(who);
        let subpages = if all {
            SubpageCopy::All
        } else {
            SubpageCopy::None
        };
        let copied = answer(self.db.duplicate_page(scope, page, subpages).await)?;
        let expected = self.model.duplicate(who, page, all);
        let next = self.model.clone();
        let Some(((sources, left_out), copied)) =
            self.settle("duplicate", next, expected, copied)?
        else {
            return Ok(());
        };
        ensure!(
            copied.skipped_restricted == left_out,
            "{left_out} are left out"
        );
        let source = self.model.pages[&page];
        let mut top = Node {
            own: None,
            ..source
        };
        if source.own.is_some_and(|own| own.is_restricted) {
            let list = sqlx::query_scalar("SELECT id FROM access_lists WHERE page_id = $1");
            let list = list
                .bind(copied.page.node.id.0)
                .fetch_one(self.test_db.pool());
            let list = AccessListId(list.await.context("the copy has no list")?);
            top.own = Some(Own {
                list,
                is_restricted: true,
            });
            let alone = [(who, AccessLevel::Full)].into_iter().collect();
            self.model.grants.insert(list, alone);
        }
        let mut copies: BTreeMap<PageId, PageId> = BTreeMap::new();
        for source in sources {
            let (copy, node) = if source == page {
                (copied.page.node.id, top)
            } else {
                let node = self.model.pages[&source];
                let parent = node.parent.and_then(|parent| copies.get(&parent).copied());
                let parent = parent.context("the copy of what is above comes first")?;
                // A copy has the place among its siblings that the original has.
                let copy = sqlx::query_scalar(
                    "SELECT c.id FROM pages c JOIN pages o ON o.id = $2 AND o.position = c.position
                      WHERE c.parent_id = $1",
                );
                let copy = copy
                    .bind(parent.0)
                    .bind(source.0)
                    .fetch_one(self.test_db.pool());
                let copy = PageId(copy.await.context("a page is not copied")?);
                (
                    copy,
                    Node {
                        parent: Some(parent),
                        own: None,
                        ..node
                    },
                )
            };
            self.model.pages.insert(copy, node);
            copies.insert(source, copy);
        }
        for (source, copy) in copies {
            for person in self.people {
                let who = person.user_id();
                let (copy, source) = (self.model.level(who, copy), self.model.level(who, source));
                ensure!(
                    copy.is_none() || source.is_some(),
                    "{who:?} reads a copy and not its source"
                );
            }
        }
        Ok(())
    }

    /// Changes who can read something, as the server does it, but with nothing of its code.
    async fn share(&mut self, step: Step) -> Result<()> {
        let mut next = self.model.clone();
        let fresh = AccessListId::generate();
        match step {
            Step::Grant { place, to, level } => {
                let (_, to) = self.person(to);
                let list = match self.place(place) {
                    ParentRef::Space { space_id } => next.default_list(space_id),
                    ParentRef::Page { page_id } => {
                        let adds = Own {
                            list: fresh,
                            is_restricted: false,
                        };
                        let own = next.pages[&page_id].own.unwrap_or(adds);
                        next.change(page_id, |node| node.own = Some(own));
                        own.list
                    }
                };
                let grants = next.grants.entry(list).or_default();
                match level {
                    Some(level) => grants.insert(to, level),
                    None => grants.remove(&to),
                };
            }
            Step::Restrict { page, to } => {
                let Some(page) = self.page(page) else {
                    return Ok(());
                };
                let (_, to) = self.person(to);
                let list = next.pages[&page].own.map_or(fresh, |own| own.list);
                let own = Some(Own {
                    list,
                    is_restricted: true,
                });
                next.change(page, |node| node.own = own);
                next.grants
                    .insert(list, [(to, AccessLevel::Full)].into_iter().collect());
            }
            Step::Inherit { page } => {
                let Some(page) = self.page(page) else {
                    return Ok(());
                };
                next.change(page, |node| node.own = None);
            }
            Step::Create { .. }
            | Step::Move { .. }
            | Step::Trash { .. }
            | Step::Restore { .. }
            | Step::Purge { .. }
            | Step::Duplicate { .. } => bail!("not about sharing"),
        }
        self.model = next;
        self.store_lists().await
    }

    /// Writes the lists and grants of the model.
    async fn store_lists(&self) -> Result<()> {
        let model = &self.model;
        let workspace = self.people[0].workspace_id().0;
        let mut tx = self.test_db.pool().begin().await?;
        let owned = model
            .pages
            .iter()
            .filter_map(|(page, node)| Some((page, node, node.own?)));
        let (mut lists, mut spaces, mut pages, mut above) = (vec![], vec![], vec![], vec![]);
        for (page, node, own) in owned {
            lists.push(own.list.0);
            spaces.push(node.space.0);
            pages.push(page.0);
            above.push(model.inherits_from(*page).map(|list| list.0));
        }
        sqlx::query(
            "INSERT INTO access_lists (workspace_id, id, space_id, page_id, inherits_from)
             SELECT $1, * FROM unnest($2::uuid[], $3::uuid[], $4::uuid[], $5::uuid[])
             ON CONFLICT (workspace_id, id) DO UPDATE SET inherits_from = EXCLUDED.inherits_from",
        )
        .bind(workspace)
        .bind(&lists)
        .bind(spaces)
        .bind(pages)
        .bind(above)
        .execute(&mut *tx)
        .await?;
        let (pages, used): (Vec<Uuid>, Vec<Uuid>) = model
            .pages
            .keys()
            .map(|page| (page.0, model.list(*page).0))
            .unzip();
        sqlx::query(
            "UPDATE pages p SET access_list_id = new.list
               FROM unnest($1::uuid[], $2::uuid[]) AS new (page, list) WHERE p.id = new.page",
        )
        .bind(&pages)
        .bind(used)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM access_lists WHERE page_id = ANY($1) AND id <> ALL($2)")
            .bind(&pages)
            .bind(&lists)
            .execute(&mut *tx)
            .await?;
        lists.extend(model.spaces.iter().map(|space| space.list.0));
        sqlx::query("DELETE FROM access_grants WHERE access_list_id = ANY($1)")
            .bind(&lists)
            .execute(&mut *tx)
            .await?;
        for list in lists {
            for (who, level) in model.grants.get(&AccessListId(list)).into_iter().flatten() {
                sqlx::query(
                    "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
                     VALUES ($1, $2, $3, $4)",
                )
                .bind(workspace)
                .bind(list)
                .bind(who.0)
                .bind(level.as_i16())
                .execute(&mut *tx)
                .await?;
            }
        }
        Ok(tx.commit().await?)
    }

    /// Every page is where the model has it, with that list. Then what one of the four can read.
    async fn check(&self, step: Step) -> Result<()> {
        type Row = (Uuid, Option<Uuid>, Uuid, Uuid, Option<Uuid>);
        let spaces: Vec<Uuid> = self.model.spaces.iter().map(|space| space.id.0).collect();
        let stored: Vec<Row> = sqlx::query_as(
            "SELECT id, parent_id, space_id, access_list_id, trash_root_id FROM pages
              WHERE space_id = ANY($1) ORDER BY id",
        )
        .bind(spaces)
        .fetch_all(self.test_db.pool())
        .await?;
        let expected: Vec<Row> = self
            .model
            .pages
            .iter()
            .map(|(page, node)| {
                let (parent, root) = (node.parent.map(|p| p.0), node.trash_root.map(|p| p.0));
                (page.0, parent, node.space.0, self.model.list(*page).0, root)
            })
            .collect();
        ensure!(
            stored == expected,
            "stored: {stored:#?}\nexpected: {expected:#?}"
        );
        let (Step::Create { who, .. }
        | Step::Move { who, .. }
        | Step::Trash { who, .. }
        | Step::Restore { who, .. }
        | Step::Purge { who, .. }
        | Step::Duplicate { who, .. }
        | Step::Grant { to: who, .. }
        | Step::Restrict { to: who, .. }
        | Step::Inherit { page: who }) = step;
        let (scope, who) = self.person(who);
        let lists = self.db.readable_lists(scope).await?;
        for page in self.model.pages.keys() {
            let (level, expected) = (
                lists.level(self.model.list(*page)),
                self.model.level(who, *page),
            );
            ensure!(
                level == expected,
                "{page:?}: {level:?} instead of {expected:?}"
            );
        }
        Ok(())
    }

    /// What everybody gets to see in the end.
    async fn check_views(&self) -> Result<()> {
        for scope in self.people {
            let who = scope.user_id();
            let tree = self.db.tree_page(scope, None).await?.pages;
            let tree: Vec<_> = tree
                .iter()
                .map(|node| (node.id, node.space_id, node.placement, node.level))
                .collect();
            let expected = self.model.tree(who);
            ensure!(
                tree == expected,
                "{who:?}: {tree:#?}\nexpected: {expected:#?}"
            );
            let trash = self.db.trash(scope).await?;
            let mut trash: Vec<_> = trash.iter().map(|p| (p.id, p.level, p.restore)).collect();
            trash.sort_by_key(|line| line.0);
            let expected = self.model.trash_list(who);
            ensure!(
                trash == expected,
                "{who:?}: {trash:#?}\nexpected: {expected:#?}"
            );
        }
        Ok(())
    }
}

/// Forgets the case before this one.
async fn clear(test_db: &TestDb) -> Result<()> {
    for sql in ["DELETE FROM pages", "DELETE FROM spaces"] {
        sqlx::query(sql).execute(test_db.pool()).await?;
    }
    Ok(())
}

/// Runs the cases with these numbers. Each is the same every time.
async fn run(cases: std::ops::Range<u64>) -> Result<()> {
    let (test_db, world, db) = world().await?;
    let mut tally = Tally::new();
    let mut people = Vec::new();
    for person in [&world.a.owner, &world.a.member, &world.a.guest, &world.both] {
        people.push(scope(&db, person, world.a.id).await?);
    }
    for case in cases {
        clear(&test_db).await?;
        let mut seed = [0; 32];
        seed[..8].copy_from_slice(&case.to_le_bytes());
        let rng = TestRng::from_seed(RngAlgorithm::ChaCha, &seed);
        let mut runner = TestRunner::new_with_rng(Config::default(), rng);
        let steps = steps().new_tree(&mut runner);
        let steps = steps.map_err(|why| anyhow::anyhow!("{why}"))?.current();

        let tree = Tree::new(&test_db, &world.a);
        let spaces = [tree.team_space("One").await?, tree.team_space("Two").await?];
        let [owner, member, guest, both] = [0, 1, 2, 3].map(|index: usize| people[index].user_id());
        let (full, edit) = (AccessLevel::Full, AccessLevel::Edit);
        let one = [(owner, full), (both, full), (member, edit)]
            .into_iter()
            .collect();
        let two = [(owner, full), (member, full), (guest, edit)]
            .into_iter()
            .collect();
        let model = Model {
            grants: [(spaces[0].list, one), (spaces[1].list, two)]
                .into_iter()
                .collect(),
            pages: BTreeMap::new(),
            spaces,
            guest,
        };
        let mut run = Run {
            test_db: &test_db,
            db: &db,
            people: &people,
            model,
            tally: &mut tally,
        };
        run.store_lists().await?;
        for (count, step) in steps.iter().enumerate() {
            let done = run.step(*step).await;
            done.with_context(|| format!("case {case}, the last of {:#?}", &steps[..=count]))?;
        }
        let seen = run.check_views().await;
        seen.with_context(|| format!("case {case}, after {steps:#?}"))?;
    }
    for what in ["create", "move", "trash", "restore", "purge", "duplicate"] {
        let (made, refused) = tally.get(what).copied().unwrap_or_default();
        ensure!(made > 5 && refused > 5, "too little was tried: {tally:?}");
    }
    test_db.close().await
}

/// In parts, so that they run at the same time.
#[tokio::test]
async fn random_changes_do_what_the_rules_say_1() -> Result<()> {
    run(0..16).await
}

#[tokio::test]
async fn random_changes_do_what_the_rules_say_2() -> Result<()> {
    run(16..32).await
}

#[tokio::test]
async fn random_changes_do_what_the_rules_say_3() -> Result<()> {
    run(32..48).await
}

#[tokio::test]
async fn random_changes_do_what_the_rules_say_4() -> Result<()> {
    run(48..64).await
}
