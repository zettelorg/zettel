use anyhow::{Context as _, Result};
use zettel_api::{AccessListId, ApiTokenId, ApiTokenSecret, SessionId, TokenScope, UserId};
use zettel_db::{
    AccountSignal, Channel, ClientInfo, Credential, Db, Readers, SecretHash, SessionSecret,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::World;

use super::*;

struct Rig {
    test_db: TestDb,
    session: Visitor,
    session_id: SessionId,
    program: Visitor,
    token: ApiTokenId,
    commits: broadcast::Sender<Arc<Committed>>,
    watchers: Watchers,
}

impl Rig {
    async fn new() -> Result<Self> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let db = Db::from_pool(test_db.pool().clone());
        let secret = SessionSecret::parse(&world.a.member.session_token).context("a secret")?;
        let secret = SecretHash::of(&secret);
        let session = db.principal_by_session(&secret, ClientInfo::default());
        let secret = world
            .a
            .api_token(&test_db, &world.a.member, TokenScope::Read)
            .await?;
        let secret = SecretHash::of(&ApiTokenSecret::try_from(secret)?);
        let program = db.principal_by_token(&secret, Channel::Rest).await?;
        let program = program.context("no token")?;
        let Credential::Token { id: token, .. } = *program.credential() else {
            anyhow::bail!("not a token");
        };
        let page = PageId::generate();
        let visitor = |caller| Visitor {
            caller,
            workspace: world.a.id,
            page,
        };
        Ok(Self {
            session: visitor(session.await?.context("no session")?.into()),
            session_id: world.a.member.session,
            program: visitor(program),
            token,
            test_db,
            commits: broadcast::Sender::new(8),
            watchers: Watchers::default(),
        })
    }

    fn watch(&self, id: u64, visitor: &Visitor) -> Watch {
        let since = self.commits.subscribe();
        self.watchers.add(id, visitor.clone(), since)
    }
}

/// What became of a socket: whether it looks again, or why it ends.
fn heard(watch: &Watch) -> (bool, Option<CloseReason>) {
    let news = watch.watched.news.borrow();
    (news.changes > 1, news.ended)
}

const NOTHING: (bool, Option<CloseReason>) = (false, None);
const LOOK: (bool, Option<CloseReason>) = (true, None);

const fn end(why: CloseReason) -> (bool, Option<CloseReason>) {
    (false, Some(why))
}

#[tokio::test]
async fn each_socket_hears_what_concerns_it() -> Result<()> {
    use CloseReason::{Gone, Restarting, SignedOut};
    let rig = Rig::new().await?;
    let (workspace, page) = (rig.session.workspace, rig.session.page);
    let user = rig.session.caller.user_id();
    let (list, other_list) = (AccessListId::generate(), AccessListId::generate());
    let other = PageId::generate();
    let of_workspace = |signal| Committed::Workspace {
        id: workspace,
        signals: vec![signal],
    };
    let pages = |set| of_workspace(WorkspaceSignal::Pages(set));
    let changed = |page, after| {
        pages(PageSet::Changed {
            before: list,
            after,
            page_ids: vec![page],
        })
    };
    let gone = |page| {
        pages(PageSet::Disappeared {
            before: list,
            page_ids: vec![page],
        })
    };
    let account = |signal| Committed::Account(vec![signal]);
    let everybody_else = Readers::People(vec![UserId::generate()]);
    let cases = [
        // Whoever is named: nobody reads on because of a name too few.
        (
            of_workspace(WorkspaceSignal::AccessChanged(everybody_else)),
            LOOK,
            LOOK,
        ),
        (gone(page), LOOK, LOOK),
        (gone(other), NOTHING, NOTHING),
        (
            pages(PageSet::Appeared {
                after: list,
                page_ids: vec![page],
            }),
            LOOK,
            LOOK,
        ),
        (changed(page, other_list), LOOK, LOOK),
        (changed(other, other_list), NOTHING, NOTHING),
        // It has another title.
        (changed(page, list), NOTHING, NOTHING),
        (
            of_workspace(WorkspaceSignal::BodyProjected(page)),
            NOTHING,
            NOTHING,
        ),
        (
            of_workspace(WorkspaceSignal::MembersChanged),
            NOTHING,
            NOTHING,
        ),
        (
            of_workspace(WorkspaceSignal::WorkspaceDeleted),
            end(Gone),
            end(Gone),
        ),
        (
            of_workspace(WorkspaceSignal::TokenEnded(rig.token)),
            NOTHING,
            end(SignedOut),
        ),
        (
            account(AccountSignal::TokenEnded(rig.token)),
            NOTHING,
            end(SignedOut),
        ),
        (
            account(AccountSignal::SessionEnded(rig.session_id)),
            end(SignedOut),
            NOTHING,
        ),
        (
            account(AccountSignal::SessionEnded(SessionId::generate())),
            NOTHING,
            NOTHING,
        ),
        (
            account(AccountSignal::SessionRenewed {
                old: rig.session_id,
                new: SessionId::generate(),
            }),
            end(Restarting),
            NOTHING,
        ),
        (
            account(AccountSignal::UserSessionsEnded {
                user_id: user,
                except: None,
            }),
            end(SignedOut),
            NOTHING,
        ),
        (
            account(AccountSignal::UserDisabled(user)),
            end(SignedOut),
            end(SignedOut),
        ),
        (Committed::Resync, LOOK, LOOK),
    ];
    for (commit, of_session, of_program) in cases {
        let (person, program) = (rig.watch(1, &rig.session), rig.watch(2, &rig.program));
        rig.watchers.hear(&commit);
        let found = (heard(&person), heard(&program));
        assert_eq!(found, (of_session, of_program), "{commit:?}");
        // Another workspace has nothing to do with it.
        if let Committed::Workspace { signals, .. } = commit {
            let elsewhere = Committed::Workspace {
                id: WorkspaceId::generate(),
                signals,
            };
            let person = rig.watch(1, &rig.session);
            rig.watchers.hear(&elsewhere);
            assert_eq!(heard(&person), NOTHING);
        }
    }
    rig.test_db.close().await
}

#[tokio::test]
async fn nothing_is_missed_between_the_request_and_the_list() -> Result<()> {
    let rig = Rig::new().await?;
    let ended = AccountSignal::SessionEnded(rig.session_id);
    let since = rig.commits.subscribe();
    rig.commits
        .send(Arc::new(Committed::Account(vec![ended])))?;
    let watch = rig.watchers.add(1, rig.session.clone(), since);
    assert_eq!(watch.ended().await, CloseReason::SignedOut);
    drop(watch);

    // More than it can hold: then nobody knows what it was.
    let since = rig.commits.subscribe();
    for _ in 0..10 {
        let nothing = Committed::Account(Vec::new());
        rig.commits.send(Arc::new(nothing))?;
    }
    let watch = rig.watchers.add(2, rig.session.clone(), since);
    assert_eq!(heard(&watch), LOOK);
    watch.watched.looked(1, Standing::SignedOut);
    assert_eq!(watch.ended().await, CloseReason::Restarting);
    drop(watch);
    let watch = rig.watch(3, &rig.session);
    watch.watched.looked(1, Standing::SignedOut);
    assert_eq!(watch.ended().await, CloseReason::SignedOut);
    drop(watch);
    assert!(
        rig.watchers.lock().is_empty(),
        "a list of sockets that are gone"
    );
    rig.test_db.close().await
}

#[tokio::test]
async fn a_look_answers_for_what_came_before_it_and_not_for_more() -> Result<()> {
    let rig = Rig::new().await?;
    let watch = rig.watch(1, &rig.session);
    assert!(!watch.is_certain(), "nobody has looked");
    let may = |level, place| Standing::May { level, place };
    let edit = may(AccessLevel::Edit, PagePlace::Live);
    watch.watched.looked(1, edit);
    assert!(watch.is_certain());
    assert_eq!(watch.level(), AccessLevel::Edit);
    rig.watchers.hear(&Committed::Resync);
    assert!(!watch.is_certain());
    // It changes again while somebody looks.
    rig.watchers.hear(&Committed::Resync);
    watch.watched.looked(2, edit);
    assert!(!watch.is_certain());
    watch
        .watched
        .looked(3, may(AccessLevel::Full, PagePlace::InTrash));
    assert!(watch.is_certain());
    assert_eq!(watch.level(), AccessLevel::View, "in the trash");
    rig.watchers.hear(&Committed::Resync);
    watch.watched.looked(4, Standing::NoPage);
    assert!(!watch.is_certain());
    assert_eq!(watch.ended().await, CloseReason::Forbidden);
    rig.test_db.close().await
}

/// Whoever joins does not wait for a database that is away, and whoever is on the page does.
#[tokio::test]
async fn a_look_without_an_answer_sends_away_only_who_is_not_there_yet() -> Result<()> {
    let rig = Rig::new().await?;
    let watch = rig.watch(1, &rig.session);
    let (away, ()) = tokio::join!(watch.look(), async { watch.watched.has_no_answer() });
    assert_eq!(away, Err(CloseReason::Restarting));
    let edit = Standing::May {
        level: AccessLevel::Edit,
        place: PagePlace::Live,
    };
    let (there, ()) = tokio::join!(watch.look(), async { watch.watched.looked(3, edit) });
    assert_eq!(there, Ok(()));
    rig.watchers.hear(&Committed::Resync);
    watch.watched.has_no_answer();
    let waits = timeout(Duration::from_millis(20), watch.certain()).await;
    assert!(waits.is_err());
    rig.test_db.close().await
}

/// Nobody hears of a session that expires but by looking at everybody, so that has to be made up for when the database
/// did not answer.
#[tokio::test]
async fn a_look_at_everybody_without_an_answer_is_made_again() -> Result<()> {
    let rig = Rig::new().await?;
    let watch = rig.watch(1, &rig.session);
    let edit = Standing::May {
        level: AccessLevel::Edit,
        place: PagePlace::Live,
    };
    watch.watched.looked(1, edit);
    // The database is not needed until the end, and the clock stands still but for the pause before the next round.
    tokio::time::pause();
    let next = async || {
        loop {
            match rig.watchers.next_round() {
                // It ends here without an answer.
                Ok(round) => break Some(round.people()),
                Err(Some(later)) => {
                    let pause = later.saturating_duration_since(crate::collab::now());
                    zettel_test_support::passes(pause).await;
                }
                Err(None) => break None,
            }
        }
    };
    assert_eq!(next().await, None, "nobody has to be looked at");
    rig.watchers.look_at_everybody();
    assert_eq!(next().await, Some(1));
    assert!(
        matches!(rig.watchers.next_round(), Err(Some(at)) if at > crate::collab::now()),
        "a database that is away is asked without a pause"
    );
    assert_eq!(next().await, Some(1), "it was given up");
    tokio::time::resume();
    rig.test_db.close().await
}
