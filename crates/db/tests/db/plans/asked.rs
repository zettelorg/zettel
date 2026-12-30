//! Every way in which this crate asks something for a reader.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result, bail};
use zettel_api::{
    AccessChangeConsent, AccessLevel, AiQuestion, ChangeKey, CommentBody, GrantChange, Grantee,
    ImportId, InviteToken, MovePage, NewAiConversation, NewPage, NewSpace, NewThread,
    NotificationState, PageEdit, PageOrder, PageTitle, ParentRef, PublicLinkSecret, RestrictKeep,
    SetGrant, SpaceName, StartImport, SubpageCopy, ThreadState, ThreadTarget, UnlinkedChoice,
};
use zettel_db::assistant::{AskedTurn, GoOn};
use zettel_db::search::PageFilters;
use zettel_db::{NamedChange, PageIds, Principal, Scope, SecretHash, Visit};
use zettel_test_support::fixtures::{Imports, words};

use super::Round;
use super::filled::{Filled, below};
use crate::support::{principal, session};

/// What somebody reads. Whatever they may not see is asked all the same: that it is refused has its price as well.
pub(super) async fn reads(
    round: &mut Round,
    filled: &Filled,
    (who, scope): (&str, &Scope),
) -> Result<()> {
    let db = round.db().clone();
    let popular = filled.sheet(7)?;
    round
        .ask((who, "their lists"), db.readable_lists(scope))
        .await?;
    round.ask((who, "the spaces"), db.spaces(scope)).await?;
    round
        .ask((who, "the tree"), db.tree_page(scope, None))
        .await?;
    round
        .ask(
            (who, "more of the tree"),
            db.tree_page(scope, Some(filled.sheet(4000)?)),
        )
        .await?;
    round
        .ask((who, "every page"), db.every_page(scope, None))
        .await?;
    let some = PageIds::try_from(filled.sheets((1..100).map(|n| n * 83))?)?;
    round
        .ask((who, "pages by id"), db.pages_by_id(scope, &some))
        .await?;
    round
        .ask(
            (who, "the space"),
            db.space_audience(scope, filled.pages.team.id),
        )
        .await?;
    round
        .ask(
            (who, "who is in the space"),
            db.space_sharing(scope, filled.pages.team.id),
        )
        .await?;
    round.ask((who, "favourites"), db.favorites(scope)).await?;
    round.ask((who, "recent pages"), db.recent(scope)).await?;
    round.ask((who, "the trash"), db.trash(scope, None)).await?;
    let known = round
        .ask((who, "tags"), db.tags(scope))
        .await?
        .context("nobody is refused")?;
    for tag in [1, 5, 25] {
        let tag = filled.label(tag)?;
        // Of one that they do not know the pages are asked for all the same, and nobody waits for the answer: it would
        // come in the middle of what is asked next.
        if known.iter().any(|it| it.id == tag) {
            round
                .ask((who, "pages with a tag"), db.tagged_pages(scope, tag, None))
                .await?;
        }
    }
    round
        .ask((who, "the inbox"), db.notifications(scope, None, None))
        .await?;
    round.ask((who, "what is unread"), db.unread(scope)).await?;
    round.ask((who, "the log"), db.audit(scope, None)).await?;
    round
        .ask((who, "what programs did"), db.token_activity(scope, None))
        .await?;
    round
        .ask((who, "public links"), db.public_links(scope, None))
        .await?;
    round.ask((who, "who searches"), db.searcher(scope)).await?;
    round
        .ask((who, "how many pages"), db.count_readable(scope))
        .await?;
    round
        .ask(
            (who, "pages below"),
            db.pages_below(scope, &[filled.pages.root, popular]),
        )
        .await?;
    let found = filled.sheets((1..100).map(|n| n * 71))?;
    round
        .ask(
            (who, "results"),
            db.confirm(scope, &PageFilters::default(), &found),
        )
        .await?;
    let filters = PageFilters {
        below: vec![popular],
        tags: vec![filled.label(1)?],
        spaces: vec![filled.pages.team.id],
        ..PageFilters::default()
    };
    round
        .ask(
            (who, "results with filters"),
            db.confirm(scope, &filters, &found),
        )
        .await?;
    round
        .ask(
            (who, "results as shown"),
            db.found_pages(scope, &found[..20]),
        )
        .await?;
    round
        .ask((who, "a long text"), db.text_of_page(scope, popular))
        .await?;
    let (named, nobody) = (found.iter().copied().collect(), BTreeSet::new());
    round
        .ask((who, "names"), db.names(scope, &named, &nobody))
        .await?;
    round
        .ask(
            (who, "what to copy"),
            db.plan_copy(scope, popular, SubpageCopy::All),
        )
        .await?;
    for page in [
        popular,
        filled.sheet(5005)?,
        filled.sheet(7010)?,
        filled.pages.extended,
    ] {
        page_of(round, (who, scope), page).await?;
    }
    Ok(())
}

async fn page_of(
    round: &mut Round,
    (who, scope): (&str, &Scope),
    page: zettel_api::PageId,
) -> Result<()> {
    let db = round.db().clone();
    round
        .ask((who, "who reads a page"), db.page_audience(scope, page))
        .await?;
    round
        .ask(
            (who, "threads"),
            db.threads(scope, page, ThreadState::Open, None),
        )
        .await?;
    round
        .ask((who, "a page again"), db.enter_again_at(scope, page))
        .await?;
    let access = db.page_access(scope, page, AccessLevel::View);
    let Some(access) = round.ask((who, "access to a page"), access).await? else {
        return Ok(());
    };
    round.ask((who, "a page"), db.page(&access)).await?;
    round
        .ask((who, "its tags"), db.tags_on_page(&access))
        .await?;
    round
        .ask((who, "what links to it"), db.backlinks(&access, None))
        .await?;
    round
        .ask((who, "its access"), db.page_sharing(&access))
        .await?;
    round
        .ask((who, "its links"), db.page_public_links(&access))
        .await?;
    Ok(())
}

/// What somebody with a public link reads.
pub(super) async fn visits(round: &mut Round, filled: &Filled) -> Result<()> {
    let (db, who) = (round.db().clone(), "a visitor");
    let secret = SecretHash::of(&PublicLinkSecret::try_from(filled.public.secret.clone())?);
    let visitor = round.ask((who, "a link"), db.visitor(&secret)).await?;
    let (visitor, open) = (visitor.context("it is good")?, filled.public.open);
    round
        .ask((who, "a page"), db.visited_page(&visitor, open))
        .await?;
    round
        .ask((who, "its text"), db.visited_blocks(&visitor, open))
        .await?;
    let pages = BTreeSet::from([filled.public.inside, filled.pages.restricted]);
    round
        .ask((who, "links"), db.visited_links(&visitor, &pages))
        .await?;
    let people = BTreeSet::from([filled.world.a.member.id]);
    round
        .ask((who, "people"), db.visited_people(&visitor, &people))
        .await?;
    round
        .ask((who, "below"), db.visited_below(&visitor, open, None))
        .await?;
    let after = Some(filled.public.inside);
    round
        .ask((who, "more below"), db.visited_below(&visitor, open, after))
        .await?;
    let files = BTreeSet::from([filled.public.picture]);
    round
        .ask((who, "files"), db.visited_files(&visitor, open, &files))
        .await?;
    round
        .ask(
            (who, "a file"),
            db.visited_file(&visitor, open, filled.public.picture),
        )
        .await?;
    let links = BTreeSet::from(["https://example.org/".to_owned().try_into()?]);
    round
        .ask(
            (who, "previews"),
            db.visited_previews(&visitor, open, &links),
        )
        .await?;
    Ok(())
}

fn new_page(parent: ParentRef, order: PageOrder) -> Result<NewPage> {
    Ok(NewPage {
        parent,
        order,
        title: PageTitle::try_from("Soup".to_owned())?,
        icon: None,
        markdown: None,
    })
}

/// What asks for a reader in the middle of a change.
pub(super) async fn changes(
    round: &mut Round,
    filled: &Filled,
    (who, scope): (&str, &Scope),
) -> Result<()> {
    let db = round.db().clone();
    let (team, popular) = (filled.pages.team, filled.sheet(7)?);
    let beside = PageOrder::After {
        page_id: filled.sheet(150)?,
    };
    let crowded = PageOrder::After {
        page_id: filled.crowded()?,
    };
    let mut made = None;
    for (what, parent, order) in [
        ("a page at the end", team.top(), PageOrder::Last),
        ("a page at the beginning", team.top(), PageOrder::First),
        ("a page beside another", team.top(), beside),
        ("a page below another", below(popular), PageOrder::Last),
        ("a page without room", team.top(), crowded),
    ] {
        let new = new_page(parent, order)?;
        round
            .ask((who, "may make a page"), db.may_create_in(scope, parent))
            .await?;
        made = round
            .ask((who, what), db.create_page(scope, &new))
            .await?
            .or(made);
    }
    round
        .ask((who, "their own changes"), db.own_changes(scope))
        .await?;
    let made = made.context("they may write")?.node.id;
    round
        .ask((who, "a visit"), db.record_visit(scope, made))
        .await?;
    round
        .ask(
            (who, "a favourite"),
            db.set_favorite(scope, made, PageOrder::First),
        )
        .await?;
    let title = PageEdit::SetTitle {
        title: PageTitle::try_from("Salad".to_owned())?,
        expected: None,
    };
    round
        .ask((who, "a title"), db.edit_page(scope, made, &title))
        .await?;
    let text = CommentBody::try_from(words("Yes."))?;
    let thread = NewThread {
        target: ThreadTarget::Page,
        text: text.clone(),
    };
    round
        .ask((who, "a thread"), db.create_thread(scope, popular, &thread))
        .await?;
    round
        .ask(
            (who, "a thread on its way"),
            db.place_thread(scope, popular, &text),
        )
        .await?;
    let list = db.notifications(scope, None, None).await?;
    if let Some(newest) = list.notifications.first() {
        let unread = db.set_notification_state(scope, newest.id, NotificationState::Unread);
        round.ask((who, "unread again"), unread).await?;
        round
            .ask(
                (who, "all read"),
                db.set_notifications_read(scope, newest.id),
            )
            .await?;
    }
    for (what, parent) in [
        ("a move", below(filled.pages.root)),
        ("a move to another space", filled.pages.empty.top()),
        ("a move back", team.top()),
    ] {
        let to = MovePage {
            parent,
            order: PageOrder::Last,
            access_change: AccessChangeConsent::Accept,
        };
        round
            .ask((who, what), db.move_page(scope, made, &to))
            .await?;
    }
    round
        .ask((who, "into the trash"), db.trash_page(scope, made))
        .await?;
    round
        .ask((who, "for good"), db.delete_page(scope, made))
        .await?;
    Ok(())
}

/// What only an owner does here, with who may read what.
pub(super) async fn shares(round: &mut Round, filled: &Filled, scope: &Scope) -> Result<()> {
    let (db, who) = (round.db().clone(), "owner");
    let new = NewSpace {
        name: SpaceName::try_from("Shed".to_owned())?,
        icon: None,
        everyone: None,
    };
    round
        .ask((who, "a space"), db.create_space(scope, &new))
        .await?;
    let page = filled.sheet(5200)?;
    let wish = |user_id, level| SetGrant {
        grantee: Grantee::User { user_id },
        change: GrantChange::Set { level },
    };
    let member = filled.world.a.member.id;
    round
        .ask(
            (who, "a line"),
            db.set_page_grant(scope, page, wish(member, AccessLevel::Full)),
        )
        .await?;
    round
        .ask(
            (who, "a restriction"),
            db.restrict_page(scope, filled.sheet(8)?, RestrictKeep::OnlyMe),
        )
        .await?;
    let caller = principal(&db, &filled.world.a.owner).await?;
    let change = NamedChange::new(ChangeKey::generate(), "POST", "/api/somewhere", b"{}");
    let named = caller.naming(Some(change));
    let again = db.enter(&named, scope.workspace_id()).await?;
    let new = new_page(filled.pages.team.top(), PageOrder::Last)?;
    round
        .ask((who, "a change with a name"), db.create_page(&again, &new))
        .await?;
    round
        .ask((who, "the same again"), db.done_already(&named))
        .await?;
    Ok(())
}

/// Whether everybody who has a page open may still have it, all at once.
pub(super) async fn stands(
    round: &mut Round,
    filled: &Filled,
    callers: &[Principal],
) -> Result<()> {
    let db = round.db().clone();
    let pages = filled.sheets((1..100).map(|n| n * 71))?;
    let visits = pages.iter().zip(callers.iter().cycle());
    let visits: Vec<_> = visits
        .map(|(page, caller)| Visit {
            caller,
            page: *page,
        })
        .collect();
    round
        .ask(
            ("everybody", "open pages"),
            db.standings(filled.world.a.id, &visits),
        )
        .await?;
    let person = session(&db, &filled.world.a.member)
        .await?
        .context("signed in")?;
    round
        .ask(
            ("everybody", "what is unread anywhere"),
            db.unread_everywhere(&person),
        )
        .await?;
    let token = InviteToken::try_from(filled.pages.page_invite_token.clone())?;
    let token = SecretHash::of(&token);
    round
        .ask(("somebody", "an invite"), db.preview_invite(&token, None))
        .await?;
    Ok(())
}

/// What the assistant is asked, before each call to its provider.
pub(super) async fn asks_the_assistant(
    round: &mut Round,
    filled: &Filled,
    member: &Scope,
) -> Result<()> {
    let db = round.db().clone();
    let new = NewAiConversation {
        title: "Rent".to_owned().try_into()?,
    };
    let conversation = db.create_ai_conversation(member, &new).await?.id;
    let question = AiQuestion::try_from("When is the rent due?".to_owned())?;
    let asked = AskedTurn {
        conversation,
        question: &question,
        instead_of: None,
    };
    let mut turn = match db.begin_ai_turn(member, asked).await? {
        Ok(turn) => turn,
        Err(why) => bail!("not begun: {why:?}"),
    };
    turn.give(filled.sheet(7)?).context("too many pages")?;
    let next = round
        .ask(
            ("the assistant", "a call"),
            db.go_on_with_ai_turn(&turn, |_| 100),
        )
        .await?;
    anyhow::ensure!(matches!(next, Some(GoOn::Send(_))), "{next:?}");
    Ok(())
}

/// An import of notes that are there already from another one.
pub(super) async fn imports(round: &mut Round, filled: &Filled, owner: &Scope) -> Result<()> {
    let (db, who) = (round.db().clone(), "an import");
    let a = &filled.world.a;
    let made = Imports::new(&filled.test_db, a);
    let import: ImportId = made.ready(&a.owner, "notes.zip").await?;
    let start = StartImport {
        parent: filled.pages.team.top(),
        tags: Vec::new(),
        unlinked_attachments: UnlinkedChoice::Leave,
    };
    let import_id = import.0.to_string();
    filled.test_db.run(MORE_ITEMS, &[&import_id]).await?;
    filled
        .test_db
        .run("ANALYZE imports, import_items", &[])
        .await?;
    round
        .ask((who, "those that wait"), db.imports(owner))
        .await?;
    round
        .ask(
            (who, "its beginning"),
            db.start_import(owner, import, &start),
        )
        .await?;
    filled
        .test_db
        .run(
            "UPDATE import_items SET state = 'failed' WHERE state = 'pending'",
            &[],
        )
        .await?;
    let job = db
        .claim_import(&filled.server.writer)
        .await?
        .context("it runs")?;
    round
        .ask((who, "earlier ones"), db.earlier_pages(&job))
        .await?;
    round.ask((who, "its end"), db.finish_import(&job)).await?;
    Ok(())
}

/// Two thousand notes in the import, and the same ones in an earlier one, where each has become a page.
const MORE_ITEMS: &str = "WITH earlier AS (
       INSERT INTO imports (workspace_id, id, status, file_name, report, created_by, ready_at, finished_at, root_page_id, choices, outcome)
       SELECT workspace_id, uuidv7(interval '-1 day'), 'done', 'earlier.zip', report, created_by, now(), now(), (SELECT root FROM here),
              '{\"tags\": [], \"unlinked_attachments\": \"leave\"}',
              '{\"imported\": 0, \"existing\": 0, \"skipped\": 0, \"failed\": 0, \"warnings\": []}'
         FROM imports WHERE id = $1::uuid RETURNING workspace_id, id
     ), the_two AS (
       SELECT workspace_id, id, 'imported' AS state FROM earlier
       UNION ALL SELECT workspace_id, id, 'pending' FROM imports WHERE id = $1::uuid
     )
     INSERT INTO import_items (workspace_id, import_id, ordinal, source_id, title, note_type, state, page_id)
     SELECT b.workspace_id, b.id, 100 + s.n, 'sheet' || s.n, '', 'text', b.state,
            CASE b.state WHEN 'imported' THEN s.id ELSE uuidv7() END
       FROM the_two b, sheet s WHERE s.n <= 2000";
