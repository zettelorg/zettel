//! Pages change hands at random, and three people listen, and a program that is confined to one space.

use std::collections::BTreeSet;

use proptest::prelude::*;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::TestRunner;
use zettel_api::{
    AccessLevel, AccessListId, ApiTokenSecret, Grantee, ParentRef, SpaceId, TokenScope, UserId,
};
use zettel_db::{Channel, DbError, Refusal, Scope, SecretHash, SessionSecret};
use zettel_test_support::fixtures::Tree;

use super::*;

#[tokio::test]
async fn restricting_a_page_names_it_to_those_who_lose_it_and_to_nobody_else() -> Result<()> {
    let rig = Rig::new().await?;
    let page = rig.pages.child;
    let mut loses = rig.ready(&rig.world.a.member).await?;
    let mut keeps = rig.ready(&rig.world.a.owner).await?;
    // Sees one page, and not this one.
    let mut never = rig.ready(&rig.world.a.guest).await?;

    let list = AccessListId::generate();
    let restrict = "WITH list AS (
                      INSERT INTO access_lists (workspace_id, id, space_id, page_id)
                      SELECT workspace_id, $2::uuid, space_id, id FROM pages WHERE id = $1::uuid
                      RETURNING workspace_id, id
                    ), kept AS (
                      INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
                      SELECT workspace_id, id, $3::uuid, 40 FROM list
                    )
                    UPDATE pages SET access_list_id = $2::uuid WHERE id = $1::uuid";
    let ids = [page.0, list.0, rig.world.a.owner.id.0];
    rig.change(restrict, &ids).await?;
    rig.announce(vec![
        ACCESS_CHANGED,
        WorkspaceSignal::Pages(PageSet::Changed {
            before: rig.pages.team.list,
            after: list,
            page_ids: vec![page],
        }),
        WorkspaceSignal::WorkspaceChanged,
    ]);
    let page_ids = vec![page];
    let removed = WorkspaceEvent::PagesRemoved { page_ids };
    loses.hears(removed).await?;
    loses.hears(WorkspaceEvent::WorkspaceChanged).await?;
    let page_ids = vec![page];
    let changed = WorkspaceEvent::PagesChanged { page_ids };
    keeps.hears(changed).await?;
    keeps.hears(WorkspaceEvent::AccessChanged).await?;
    never.hears(WorkspaceEvent::WorkspaceChanged).await?;
    rig.close().await
}

const PAGES: usize = 6;
/// Whose access changes. A program listens as well.
const PEOPLE: usize = 3;

/// One change, as somebody could make it.
#[derive(Debug, Clone, Copy)]
enum Step {
    Rename(usize),
    /// Puts a person on the list that the page uses, or takes them off it.
    Share(usize, usize),
    /// Puts a person in the group, or takes them out of it.
    Join(usize),
    /// Moves the page to the list of another space.
    Move(usize, usize),
    /// Puts a page in the trash, or takes it out.
    Trash(usize),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0..PAGES).prop_map(Step::Rename),
        (0..PAGES, 0..PEOPLE).prop_map(|(page, person)| Step::Share(page, person)),
        (0..PEOPLE).prop_map(Step::Join),
        (0..PAGES, 0..4usize).prop_map(|(page, space)| Step::Move(page, space)),
        (0..PAGES).prop_map(Step::Trash),
    ]
}

/// A page, as the test knows it.
#[derive(Debug, Clone, Copy)]
struct Page {
    id: PageId,
    space: usize,
    is_live: bool,
}

struct Reader {
    id: UserId,
    scope: Scope,
    client: Client,
    /// Announced last in every round, and what the reader is told about it.
    marker: (WorkspaceSignal, WorkspaceEvent),
    /// The pages in their tree, as the UI would show it after what it was told.
    shown: BTreeSet<PageId>,
}

struct Play<'a> {
    rig: &'a Rig,
    /// Every page has the list of its space.
    lists: Vec<(SpaceId, AccessListId)>,
    pages: Vec<Page>,
    people: Vec<Reader>,
}

impl<'a> Play<'a> {
    async fn new(rig: &'a Rig) -> Result<Self> {
        let tree = Tree::new(&rig.test_db, &rig.world.a);
        let mut lists = Vec::new();
        for n in 0..4 {
            let space = tree.team_space(&format!("Space {n}")).await?;
            lists.push((space.id, space.list));
        }
        let group_id = rig.world.a.group;
        let to_group = tree.grant(lists[1].1, Grantee::Group { group_id }, AccessLevel::View);
        to_group.await?;
        let to_all = tree.grant(lists[2].1, Grantee::Everyone, AccessLevel::Edit);
        to_all.await?;
        let mut pages = Vec::new();
        for n in 0..PAGES {
            let space = n % 4;
            let parent = ParentRef::Space {
                space_id: lists[space].0,
            };
            pages.push(Page {
                id: tree.page(parent, "Title").await?,
                space,
                is_live: true,
            });
        }
        let mut play = Self {
            rig,
            lists,
            pages,
            people: Vec::new(),
        };
        let a = &rig.world.a;
        for actor in [&a.member, &a.guest, &a.owner] {
            let secret = SessionSecret::parse(&actor.session_token).context("no secret")?;
            let secret = SecretHash::of(&secret);
            let db = rig.state.db();
            let caller = db.principal_by_session(&secret, Default::default()).await?;
            let marker = WorkspaceSignal::FavoritesChanged(actor.id);
            play.people.push(Reader {
                id: actor.id,
                scope: db
                    .enter(&caller.context("not signed in")?.into(), a.id)
                    .await?,
                client: rig.ready(actor).await?,
                marker: (marker, WorkspaceEvent::FavoritesChanged),
                shown: BTreeSet::new(),
            });
        }
        play.people.push(play.program().await?);
        for n in 0..play.people.len() {
            play.people[n].shown = play.readable(&play.people[n].scope).await?;
        }
        Ok(play)
    }

    /// A token of the admin, who can open every space, for the first one.
    async fn program(&self) -> Result<Reader> {
        let (rig, a) = (self.rig, &self.rig.world.a);
        let tree = Tree::new(&rig.test_db, a);
        let user_id = a.admin.id;
        for (_, list) in &self.lists {
            tree.grant(*list, Grantee::User { user_id }, AccessLevel::Full)
                .await?;
        }
        let (space, list) = self.lists[0];
        let secret = a
            .space_token(&rig.test_db, &a.admin, TokenScope::Write, space)
            .await?;
        let bearer = format!("Bearer {secret}");
        let mut client = rig.open((header::AUTHORIZATION, &bearer), ROOMY).await?;
        client.hears(WorkspaceEvent::Ready).await?;
        let secret = SecretHash::of(&ApiTokenSecret::try_from(secret)?);
        let db = rig.state.db();
        let caller = db.principal_by_token(&secret, Channel::Rest).await?;
        let marker = WorkspaceSignal::SpacesChanged(list);
        Ok(Reader {
            id: user_id,
            scope: db.enter(&caller.context("no token")?, a.id).await?,
            client,
            marker: (marker, WorkspaceEvent::SpacesChanged),
            shown: BTreeSet::new(),
        })
    }

    /// What is in somebody's tree now.
    async fn readable(&self, scope: &Scope) -> Result<BTreeSet<PageId>> {
        let mut readable = BTreeSet::new();
        for page in self.pages.iter().filter(|page| page.is_live) {
            let access = self.rig.state.db();
            match access.page_access(scope, page.id, AccessLevel::View).await {
                Ok(access) => {
                    readable.insert(access.page_id());
                }
                Err(DbError::Refused(Refusal::NO_PAGE)) => {}
                Err(other) => return Err(other.into()),
            }
        }
        Ok(readable)
    }

    async fn toggle(&self, remove: &'static str, add: &'static str, ids: &[&str]) -> Result<()> {
        if self.rig.test_db.run(remove, ids).await? == 0 {
            self.rig.test_db.run(add, ids).await?;
        }
        Ok(())
    }

    fn touching(&self, person: usize) -> WorkspaceSignal {
        WorkspaceSignal::AccessChanged(Readers::People(vec![self.people[person].id]))
    }

    /// Makes one change, and says what has to be announced.
    async fn change(&mut self, step: Step) -> Result<Vec<WorkspaceSignal>> {
        let workspace = self.rig.world.a.id.0.to_string();
        let list_of = |page: Page| self.lists[page.space].1;
        Ok(match step {
            Step::Rename(n) => {
                let page = self.pages[n];
                let list = list_of(page);
                if !page.is_live {
                    return Ok(Vec::new());
                }
                vec![moved(Some(list), Some(list), page.id)]
            }
            Step::Share(n, person) => {
                let list = list_of(self.pages[n]).0.to_string();
                let user = self.people[person].id.0.to_string();
                self.toggle(
                    "DELETE FROM access_grants
                      WHERE workspace_id = $1::uuid AND access_list_id = $2::uuid
                        AND user_id = $3::uuid",
                    "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
                     VALUES ($1::uuid, $2::uuid, $3::uuid, 20)",
                    &[&workspace, &list, &user],
                )
                .await?;
                vec![self.touching(person)]
            }
            Step::Join(person) => {
                let group = self.rig.world.a.group.0.to_string();
                let user = self.people[person].id.0.to_string();
                self.toggle(
                    "DELETE FROM group_members
                      WHERE workspace_id = $1::uuid AND group_id = $2::uuid
                        AND user_id = $3::uuid",
                    "INSERT INTO group_members (workspace_id, group_id, user_id)
                     VALUES ($1::uuid, $2::uuid, $3::uuid)",
                    &[&workspace, &group, &user],
                )
                .await?;
                vec![WorkspaceSignal::MembersChanged, self.touching(person)]
            }
            Step::Move(n, space) => {
                let page = self.pages[n];
                if !page.is_live || page.space == space {
                    return Ok(Vec::new());
                }
                let (space_id, list) = self.lists[space];
                // As many steps as there may be, and each has a position of its own.
                let sql = "UPDATE pages SET space_id = $2::uuid, access_list_id = $3::uuid,
                                  position = 'c' || substr(md5(random()::text), 1, 8) || '1'
                            WHERE id = $1::uuid";
                self.rig
                    .change(sql, &[page.id.0, space_id.0, list.0])
                    .await?;
                let from = list_of(page);
                self.pages[n].space = space;
                vec![moved(Some(from), Some(list), page.id)]
            }
            Step::Trash(n) => {
                let page = self.pages[n];
                let list = list_of(page);
                let sql = "UPDATE pages
                              SET trashed_at = CASE WHEN trashed_at IS NULL THEN now() END,
                                  trash_root_id = CASE WHEN trashed_at IS NULL THEN id END
                            WHERE id = $1::uuid";
                self.rig.change(sql, &[page.id.0]).await?;
                self.pages[n].is_live = !page.is_live;
                if page.is_live {
                    vec![moved(Some(list), None, page.id)]
                } else {
                    vec![moved(None, Some(list), page.id)]
                }
            }
        })
    }

    /// Makes a few changes one right after the other, and then sees what everybody was told.
    async fn round(&mut self, steps: &[Step]) -> Result<()> {
        let mut could_read: Vec<BTreeSet<PageId>> = Vec::new();
        for person in &self.people {
            could_read.push(self.readable(&person.scope).await?);
        }
        for step in steps {
            let signals = self.change(*step).await?;
            for (person, seen) in self.people.iter().zip(&mut could_read) {
                seen.extend(self.readable(&person.scope).await?);
            }
            self.rig.announce(signals);
        }
        // Everybody hears this last.
        for person in &self.people {
            self.rig.announce(vec![person.marker.0.clone()]);
        }
        for (n, could_read) in could_read.iter().enumerate() {
            let now = self.readable(&self.people[n].scope).await?;
            self.people[n].listen(could_read, &now).await?;
        }
        Ok(())
    }
}

impl Reader {
    /// Reads up to the marker, and does what the UI does.
    async fn listen(
        &mut self,
        could_read: &BTreeSet<PageId>,
        now: &BTreeSet<PageId>,
    ) -> Result<()> {
        loop {
            let Heard::Event(event) = self.client.next().await? else {
                anyhow::bail!("the socket ended");
            };
            if event == self.marker.1 {
                break;
            }
            let named = self.follow(event, now);
            assert!(
                named.is_subset(could_read),
                "a hidden page is named: {named:?}"
            );
        }
        assert_eq!(&self.shown, now, "{:?} shows a wrong tree", self.id);
        Ok(())
    }

    /// Returns the pages that the event names.
    fn follow(&mut self, event: WorkspaceEvent, now: &BTreeSet<PageId>) -> BTreeSet<PageId> {
        match event {
            // Asks for them, and shows those that it gets.
            WorkspaceEvent::PagesChanged { page_ids } => {
                let named = BTreeSet::from_iter(page_ids);
                self.shown.retain(|page| !named.contains(page));
                self.shown.extend(named.intersection(now));
                named
            }
            WorkspaceEvent::PagesRemoved { page_ids } => {
                let named = BTreeSet::from_iter(page_ids);
                self.shown.retain(|page| !named.contains(page));
                named
            }
            // Nothing about the tree, but an id all the same.
            WorkspaceEvent::ValuesChanged { page_ids } => BTreeSet::from_iter(page_ids),
            WorkspaceEvent::TreeChanged
            | WorkspaceEvent::AccessChanged
            | WorkspaceEvent::Resync => {
                self.shown.clone_from(now);
                BTreeSet::new()
            }
            WorkspaceEvent::Ready
            | WorkspaceEvent::FavoritesChanged
            | WorkspaceEvent::InboxChanged
            | WorkspaceEvent::SpacesChanged
            | WorkspaceEvent::MembersChanged
            | WorkspaceEvent::TagsChanged
            | WorkspaceEvent::PropertiesChanged { .. }
            | WorkspaceEvent::WorkspaceChanged => BTreeSet::new(),
        }
    }
}

fn moved(
    before: Option<AccessListId>,
    after: Option<AccessListId>,
    page: PageId,
) -> WorkspaceSignal {
    let page_ids = vec![page];
    WorkspaceSignal::Pages(match (before, after) {
        (Some(before), Some(after)) => PageSet::Changed {
            before,
            after,
            page_ids,
        },
        (Some(before), None) => PageSet::Disappeared { before, page_ids },
        (None, Some(after)) => PageSet::Appeared { after, page_ids },
        (None, None) => panic!("nothing changes"),
    })
}

/// `PROPTEST_CASES=2560` plays ten times as many rounds.
#[tokio::test]
async fn no_frame_names_a_page_that_its_reader_could_not_read() -> Result<()> {
    let rig = Rig::new().await?;
    let mut play = Play::new(&rig).await?;
    let rounds = 50 * ProptestConfig::default().cases.div_ceil(256);
    let mut runner = TestRunner::default();
    let round = prop::collection::vec(step(), 1..=3);
    for _ in 0..rounds {
        let steps = round.new_tree(&mut runner).ok().context("no steps")?;
        let steps = steps.current();
        // Shown when an assertion below fails.
        println!("{steps:?}");
        play.round(&steps).await?;
    }
    rig.close().await
}
