//! The lists are real ones, read from the database twice: nothing else can make a [`ReadableLists`].

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, ApiTokenId, ApiTokenSecret, Grantee, SessionId, TokenScope, UserId};
use zettel_db::{AccountSignal, Channel, ClientInfo, Credential, Db, SecretHash, SessionSecret};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PageWorld, Tree, World};

use super::*;

#[path = "feed_access_tests.rs"]
mod access_changes;
#[path = "feed_story_tests.rs"]
mod stories;
#[path = "feed_value_tests.rs"]
mod values;

/// A list, by when the member can read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum List {
    Always,
    BeforeOnly,
    AfterOnly,
    Never,
}

const LISTS: [List; 4] = [List::Always, List::BeforeOnly, List::AfterOnly, List::Never];

impl List {
    fn reads_before(self) -> bool {
        matches!(self, Self::Always | Self::BeforeOnly)
    }

    fn reads_after(self) -> bool {
        matches!(self, Self::Always | Self::AfterOnly)
    }
}

struct Rig {
    test_db: TestDb,
    world: World,
    pages: PageWorld,
    listener: Listener,
    before: Access,
    after: Access,
}

async fn listener(db: &Db, actor: &Actor, workspace: WorkspaceId) -> Result<Listener> {
    let secret = SessionSecret::parse(&actor.session_token).context("not a secret")?;
    let secret = SecretHash::of(&secret);
    let caller = db
        .principal_by_session(&secret, ClientInfo::default())
        .await?;
    Ok(Listener {
        caller: caller.context("not signed in")?.into(),
        workspace,
    })
}

async fn access(db: &Db, listener: &Listener) -> Result<Access> {
    let scope = db.enter(&listener.caller, listener.workspace).await?;
    let lists = db.readable_lists(&scope).await?;
    Ok(Access { scope, lists })
}

impl Rig {
    async fn new() -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let db = Db::from_pool(test_db.pool().clone());
        let member = &world.a.member;
        let listener = listener(&db, member, world.a.id).await?;
        let before = access(&db, &listener).await?;
        let list = pages.restricted_list.0.to_string();
        let revoke = "DELETE FROM access_grants WHERE access_list_id = $1::uuid";
        test_db.run(revoke, &[&list]).await?;
        let user = Grantee::User { user_id: member.id };
        Tree::new(&test_db, &world.a)
            .grant(pages.closed.list, user, AccessLevel::View)
            .await?;
        Ok(Self {
            after: access(&db, &listener).await?,
            before,
            listener,
            test_db,
            world,
            pages,
        })
    }

    fn id(&self, list: List) -> AccessListId {
        match list {
            List::Always => self.pages.team.list,
            List::BeforeOnly => self.pages.restricted_list,
            List::AfterOnly => self.pages.closed.list,
            List::Never => self.pages.orphaned_list,
        }
    }

    fn commit(&self, signals: Vec<WorkspaceSignal>) -> Arc<Committed> {
        let id = self.listener.workspace;
        Arc::new(Committed::Workspace { id, signals })
    }

    fn heard(&self, commits: Vec<Vec<WorkspaceSignal>>) -> Backlog {
        let mut backlog = Backlog::default();
        for signals in commits {
            let heard = self.listener.hear(&mut backlog, self.commit(signals));
            assert_eq!(heard, Ok(()));
        }
        backlog
    }

    /// What the member is told about commits that all left access as it was.
    fn told(&self, commits: Vec<Vec<WorkspaceSignal>>) -> Vec<WorkspaceEvent> {
        tell(&self.before, None, &self.heard(commits))
    }

    /// The same when access changed in one of them.
    fn told_after(&self, commits: Vec<Vec<WorkspaceSignal>>) -> Vec<WorkspaceEvent> {
        tell(&self.before, Some(&self.after), &self.heard(commits))
    }

    /// Moves pages from one list to another. `None` is the trash.
    fn moved(
        &self,
        from: Option<List>,
        to: Option<List>,
        page_ids: Vec<PageId>,
    ) -> WorkspaceSignal {
        let (from, to) = (from.map(|list| self.id(list)), to.map(|list| self.id(list)));
        WorkspaceSignal::Pages(match (from, to) {
            (None, Some(after)) => PageSet::Appeared { after, page_ids },
            (Some(before), None) => PageSet::Disappeared { before, page_ids },
            (Some(before), Some(after)) => PageSet::Changed {
                before,
                after,
                page_ids,
            },
            (None, None) => panic!("nothing changes"),
        })
    }
}

/// A change to what the member can open.
fn touching(rig: &Rig) -> WorkspaceSignal {
    WorkspaceSignal::AccessChanged(Readers::People(vec![rig.world.a.member.id]))
}

/// A token of `owner` for the team space.
async fn program(rig: &Rig, db: &Db, owner: &Actor) -> Result<Access> {
    let (a, space) = (&rig.world.a, rig.pages.team.id);
    let secret = a.space_token(&rig.test_db, owner, TokenScope::Read, space);
    let secret = SecretHash::of(&ApiTokenSecret::try_from(secret.await?)?);
    let caller = db.principal_by_token(&secret, Channel::Rest).await?;
    let program = Listener {
        caller: caller.context("no token")?,
        workspace: a.id,
    };
    access(db, &program).await
}

fn changed(page: PageId) -> WorkspaceEvent {
    WorkspaceEvent::PagesChanged {
        page_ids: vec![page],
    }
}

fn removed(page: PageId) -> WorkspaceEvent {
    WorkspaceEvent::PagesRemoved {
        page_ids: vec![page],
    }
}

#[tokio::test]
async fn a_page_is_named_to_whoever_could_or_can_read_it() -> Result<()> {
    let rig = Rig::new().await?;
    let page = PageId::generate();
    let places = || LISTS.into_iter().map(Some).chain([None]);
    for from in places() {
        for to in places().filter(|to| from.is_some() || to.is_some()) {
            let signal = rig.moved(from, to, vec![page]);

            let (was, is) = (
                from.is_some_and(List::reads_before),
                to.is_some_and(List::reads_before),
            );
            let expected = match (was, is) {
                (_, true) => vec![changed(page)],
                (true, false) => vec![removed(page)],
                (false, false) => vec![],
            };
            let told = rig.told(vec![vec![signal.clone()]]);
            assert_eq!(told, expected, "{from:?} to {to:?}");

            let is = to.is_some_and(List::reads_after);
            let mut expected = match (was, is) {
                (_, true) => vec![changed(page)],
                (true, false) => vec![removed(page)],
                (false, false) => vec![],
            };
            expected.push(WorkspaceEvent::AccessChanged);
            let told = rig.told_after(vec![vec![touching(&rig), signal]]);
            assert_eq!(told, expected, "{from:?} to {to:?}, and access changes");
        }
    }
    rig.test_db.close().await
}

#[tokio::test]
async fn more_than_100_pages_are_a_changed_tree() -> Result<()> {
    let rig = Rig::new().await?;
    let pages = |count| (0..count).map(|_| PageId::generate()).collect::<Vec<_>>();
    let changed = |list, count| rig.moved(Some(list), Some(list), pages(count));
    let told = rig.told(vec![vec![changed(List::Always, 100)]]);
    assert!(
        matches!(&told[..], [WorkspaceEvent::PagesChanged { page_ids }] if page_ids.len() == 100)
    );
    let tree = [WorkspaceEvent::TreeChanged];
    assert_eq!(rig.told(vec![vec![changed(List::Always, 101)]]), tree);
    let gone = rig.moved(Some(List::Always), None, pages(101));
    assert_eq!(rig.told(vec![vec![gone]]), tree);
    let in_parts = vec![
        vec![changed(List::Always, 60)],
        vec![changed(List::BeforeOnly, 60)],
    ];
    assert_eq!(rig.told(in_parts), tree);
    // Those were gone before the reader could see the list, which must not show in any way.
    let left = rig.moved(Some(List::AfterOnly), Some(List::Never), pages(101));
    let told = rig.told_after(vec![vec![left], vec![touching(&rig)]]);
    assert_eq!(told, [WorkspaceEvent::AccessChanged]);
    // Nobody hears of what they cannot see, however much it is.
    assert_eq!(rig.told(vec![vec![changed(List::Never, 101)]]), []);
    rig.test_db.close().await
}

/// A list that somebody is put on may have lost a page before that.
#[tokio::test]
async fn a_page_that_was_never_readable_is_not_named_later() -> Result<()> {
    let rig = Rig::new().await?;
    let page = PageId::generate();
    let step = |from, to| vec![rig.moved(Some(from), Some(to), vec![page])];
    let told = rig.told_after(vec![
        step(List::AfterOnly, List::AfterOnly),
        step(List::AfterOnly, List::Never),
        vec![touching(&rig)],
    ]);
    // Fetching the tree is all that is left to do, and this says so.
    assert_eq!(told, [WorkspaceEvent::AccessChanged]);

    // The same when the reader's own access is as it was: it might have changed in between.
    let step = |from, to| vec![rig.moved(Some(from), Some(to), vec![page])];
    let backlog = rig.heard(vec![
        step(List::Never, List::Always),
        step(List::Always, List::Never),
        vec![WorkspaceSignal::AccessChanged(Readers::People(vec![]))],
    ]);
    let told = tell(&rig.before, Some(&rig.before), &backlog);
    assert_eq!(told, [WorkspaceEvent::TreeChanged]);
    rig.test_db.close().await
}

/// The client may have fetched it in between.
#[tokio::test]
async fn a_page_that_was_readable_for_a_moment_is_removed() -> Result<()> {
    let rig = Rig::new().await?;
    let page = PageId::generate();
    let step = |from, to| vec![rig.moved(from, to, vec![page])];
    let (always, never) = (Some(List::Always), Some(List::Never));
    let told = rig.told(vec![step(never, always), step(always, never)]);
    assert_eq!(told, [removed(page)]);
    let told = rig.told(vec![step(None, always), step(always, None)]);
    assert_eq!(told, [removed(page)]);
    rig.test_db.close().await
}

#[tokio::test]
async fn other_changes_have_events_of_the_same_name() -> Result<()> {
    let rig = Rig::new().await?;
    let db = Db::from_pool(rig.test_db.pool().clone());
    let guest = listener(&db, &rig.world.a.guest, rig.world.a.id).await?;
    let guest = access(&db, &guest).await?;
    let me = rig.world.a.member.id;
    let space = |list| WorkspaceSignal::SpacesChanged(rig.id(list));
    for (signal, member, for_guest) in [
        (
            WorkspaceSignal::WorkspaceChanged,
            Some(WorkspaceEvent::WorkspaceChanged),
            Some(WorkspaceEvent::WorkspaceChanged),
        ),
        (
            WorkspaceSignal::MembersChanged,
            Some(WorkspaceEvent::MembersChanged),
            None,
        ),
        (
            WorkspaceSignal::TagsChanged(vec![rig.id(List::Always)]),
            Some(WorkspaceEvent::TagsChanged),
            None,
        ),
        (
            WorkspaceSignal::FavoritesChanged(me),
            Some(WorkspaceEvent::FavoritesChanged),
            None,
        ),
        (
            WorkspaceSignal::FavoritesChanged(UserId::generate()),
            None,
            None,
        ),
        // An inbox is its person's: of several people each hears it, and nobody else.
        (
            WorkspaceSignal::InboxChanged(vec![UserId::generate(), me]),
            Some(WorkspaceEvent::InboxChanged),
            None,
        ),
        (
            WorkspaceSignal::InboxChanged(vec![rig.world.a.guest.id]),
            None,
            Some(WorkspaceEvent::InboxChanged),
        ),
        (
            WorkspaceSignal::InboxChanged(vec![UserId::generate()]),
            None,
            None,
        ),
        (
            space(List::Always),
            Some(WorkspaceEvent::SpacesChanged),
            None,
        ),
        (
            WorkspaceSignal::BodyProjected(PageId::generate()),
            None,
            None,
        ),
        (space(List::AfterOnly), None, None),
        (space(List::Never), None, None),
        (
            WorkspaceSignal::TokenEnded(ApiTokenId::generate()),
            None,
            None,
        ),
    ] {
        let twice = rig.heard(vec![vec![signal.clone()], vec![signal.clone()]]);
        let told = tell(&rig.before, None, &twice);
        assert_eq!(told, Vec::from_iter(member), "{signal:?}");
        let told = tell(&guest, None, &twice);
        assert_eq!(told, Vec::from_iter(for_guest), "{signal:?} for a guest");
    }
    for (list, is_told) in [
        (List::BeforeOnly, true),
        (List::AfterOnly, true),
        (List::Never, false),
    ] {
        let told = rig.told_after(vec![vec![touching(&rig), space(list)]]);
        assert_eq!(
            told.contains(&WorkspaceEvent::SpacesChanged),
            is_told,
            "{list:?}"
        );
    }
    rig.test_db.close().await
}

/// It hears of what it can read there, and not that anything else happens.
#[tokio::test]
async fn a_program_for_one_space_hears_of_that_space_only() -> Result<()> {
    let rig = Rig::new().await?;
    let db = Db::from_pool(rig.test_db.pool().clone());
    let (a, pages) = (&rig.world.a, &rig.pages);
    let owner = &a.owner;
    let program = program(&rig, &db, owner).await?;
    let person = listener(&db, owner, a.id).await?;
    let person = access(&db, &person).await?;
    // The owner reads both spaces.
    let (inside, outside) = (pages.team.list, pages.empty.list);
    let page = PageId::generate();
    let on = |list| {
        WorkspaceSignal::Pages(PageSet::Changed {
            before: list,
            after: list,
            page_ids: vec![page],
        })
    };
    for (signal, event, is_for_program) in [
        (on(inside), changed(page), true),
        (on(outside), changed(page), false),
        (
            WorkspaceSignal::SpacesChanged(inside),
            WorkspaceEvent::SpacesChanged,
            true,
        ),
        (
            WorkspaceSignal::SpacesChanged(outside),
            WorkspaceEvent::SpacesChanged,
            false,
        ),
        (
            WorkspaceSignal::WorkspaceChanged,
            WorkspaceEvent::WorkspaceChanged,
            false,
        ),
        (
            WorkspaceSignal::MembersChanged,
            WorkspaceEvent::MembersChanged,
            false,
        ),
        (
            WorkspaceSignal::TagsChanged(vec![outside]),
            WorkspaceEvent::TagsChanged,
            false,
        ),
        (
            WorkspaceSignal::TagsChanged(vec![outside, inside]),
            WorkspaceEvent::TagsChanged,
            true,
        ),
        (
            WorkspaceSignal::FavoritesChanged(owner.id),
            WorkspaceEvent::FavoritesChanged,
            false,
        ),
        (
            WorkspaceSignal::InboxChanged(vec![owner.id]),
            WorkspaceEvent::InboxChanged,
            false,
        ),
    ] {
        let backlog = rig.heard(vec![vec![signal.clone()]]);
        let told = tell(&person, None, &backlog);
        assert_eq!(told, vec![event.clone()], "{signal:?}");
        let told = tell(&program, None, &backlog);
        let expected = is_for_program.then_some(event);
        assert_eq!(told, Vec::from_iter(expected), "{signal:?} for the program");
    }
    rig.test_db.close().await
}

#[tokio::test]
async fn only_what_ends_this_very_credential_ends_the_socket() -> Result<()> {
    let rig = Rig::new().await?;
    let db = Db::from_pool(rig.test_db.pool().clone());
    let (member, workspace) = (&rig.world.a.member, rig.world.a.id);
    let secret = rig
        .world
        .a
        .api_token(&rig.test_db, member, TokenScope::Read)
        .await?;
    let secret = SecretHash::of(&ApiTokenSecret::try_from(secret)?);
    let caller = db
        .principal_by_token(&secret, Channel::Rest)
        .await?
        .context("no token")?;
    let Credential::Token { id: token, .. } = *caller.credential() else {
        anyhow::bail!("not a token");
    };
    let program = Listener { caller, workspace };
    let person = &rig.listener;

    let all_but = |except| AccountSignal::UserSessionsEnded {
        user_id: member.id,
        except,
    };
    let of_another = AccountSignal::UserSessionsEnded {
        user_id: UserId::generate(),
        except: None,
    };
    let here = |signal| Committed::Workspace {
        id: workspace,
        signals: vec![signal],
    };
    let elsewhere = |signal| Committed::Workspace {
        id: rig.world.b.id,
        signals: vec![signal],
    };
    let account = |signal| Committed::Account(vec![signal]);
    let renewed = |old, new| AccountSignal::SessionRenewed { old, new };
    let out = Err(Goodbye::SignedOut);
    let again = Err(Goodbye::Renewed);
    let deleted = Err(Goodbye::WorkspaceDeleted);
    for (committed, for_person, for_program) in [
        (
            account(AccountSignal::SessionEnded(member.session)),
            out,
            Ok(()),
        ),
        (
            account(AccountSignal::SessionEnded(SessionId::generate())),
            Ok(()),
            Ok(()),
        ),
        (
            account(renewed(member.session, SessionId::generate())),
            again,
            Ok(()),
        ),
        (
            account(renewed(SessionId::generate(), member.session)),
            Ok(()),
            Ok(()),
        ),
        // What a change of the password announces, to the other sessions and to its own.
        (
            Committed::Account(vec![
                all_but(Some(member.session)),
                renewed(member.session, SessionId::generate()),
            ]),
            again,
            Ok(()),
        ),
        (account(all_but(None)), out, Ok(())),
        (account(all_but(Some(SessionId::generate()))), out, Ok(())),
        (account(all_but(Some(member.session))), Ok(()), Ok(())),
        (account(of_another), Ok(()), Ok(())),
        (account(AccountSignal::UserDisabled(member.id)), out, out),
        (
            account(AccountSignal::UserDisabled(UserId::generate())),
            Ok(()),
            Ok(()),
        ),
        (account(AccountSignal::TokenEnded(token)), Ok(()), out),
        (here(WorkspaceSignal::TokenEnded(token)), Ok(()), out),
        (
            here(WorkspaceSignal::TokenEnded(ApiTokenId::generate())),
            Ok(()),
            Ok(()),
        ),
        (here(WorkspaceSignal::WorkspaceDeleted), deleted, deleted),
        (elsewhere(WorkspaceSignal::WorkspaceDeleted), Ok(()), Ok(())),
        (Committed::Resync, Ok(()), Ok(())),
    ] {
        let committed = Arc::new(committed);
        for (listener, expected) in [(person, for_person), (&program, for_program)] {
            let mut backlog = Backlog::default();
            let heard = listener.hear(&mut backlog, Arc::clone(&committed));
            assert_eq!(heard, expected, "{committed:?}");
            assert_eq!(backlog.has_missed_some(), *committed == Committed::Resync);
        }
    }

    // Nothing else of another workspace is kept.
    let mut backlog = Backlog::default();
    let theirs = elsewhere(touching(&rig));
    person
        .hear(&mut backlog, Arc::new(theirs))
        .ok()
        .context("it ended")?;
    assert!(backlog.is_loaded() && backlog.commits.is_empty());
    rig.test_db.close().await
}
