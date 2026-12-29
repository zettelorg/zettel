//! A caller whose changes somebody has to agree to.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, AccessLevel, AccessListId, ApiErrorCode, Grantee, MovePage, PageEdit,
    PageId, PageOrder, PageTitle, TokenScope, TrashPages, WorkspaceRole,
};
use zettel_db::approval::{Deed, Hidden, Mark, Place, Readers, Thing};
use zettel_db::{DbError, Intent, Refusal, Scope};
use zettel_test_support::fixtures::{Actor, Tree};

use super::support::{Stage, below, refusal};
use crate::approver::Always;
use crate::support::{scope, token_scope};

fn people(people: u32, guests: u32) -> Readers {
    Readers {
        people,
        guests,
        is_public: false,
    }
}

async fn title(stage: &Stage, scope: &Scope) -> Option<String> {
    let page = stage.read(scope, stage.pages.child).await?;
    Some(page.node.title.as_str().to_owned())
}

#[tokio::test]
async fn only_what_is_agreed_to_happens_and_is_written_down() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, child) = (&stage.db, &stage.world.a, stage.pages.child);
    stage.test_db.run("DELETE FROM token_activity", &[]).await?;
    let mut signals = db.signals();
    let edit = PageEdit::SetTitle {
        title: PageTitle::try_from("Money".to_owned())?,
        expected: None,
    };
    for agrees in [false, true] {
        let program = token_scope(&stage.test_db, db, a, &a.member, TokenScope::Write).await?;
        let program = db
            .begin_activity(program, "change_page", None, Intent::ToChange)
            .await?;
        let approver = Always::new(agrees);
        let asking = program.asking(approver.clone());
        let changed = db.edit_page(&asking, child, &edit).await;
        let [Deed::Write { to, readers }] = &approver.asked()[..] else {
            anyhow::bail!("not asked once about a text: {approver:?}");
        };
        // As it was before: that is what was approved.
        let titles: Vec<_> = to.titles.iter().map(|title| title.name.as_str()).collect();
        assert_eq!((titles, *readers), (vec!["Plan", "Budget"], people(4, 0)));
        let lines = "SELECT coalesce(outcome, 'open') FROM token_activity ORDER BY id DESC LIMIT 1";
        let line = stage.test_db.texts(lines, &[]).await?;
        let title = title(&stage, &stage.member).await;
        if agrees {
            changed?;
            assert_eq!(title.as_deref(), Some("Money"));
            assert_eq!(line, [Some("done".to_owned())]);
            signals.try_recv()?;
        } else {
            assert_eq!(refusal(changed), Some(Refusal::NOT_APPROVED));
            assert_eq!(title.as_deref(), Some("Budget"));
            assert_eq!(line, [Some("open".to_owned())]);
            assert!(signals.try_recv().is_err(), "somebody was told");
        }
    }
    stage.close().await
}

/// Something that nobody has thought of here must not go through as if it had been approved.
#[tokio::test]
async fn what_does_not_say_what_it_does_is_not_done() -> Result<()> {
    let stage = Stage::new().await?;
    let approver = Always::new(true);
    let admin = stage.admin.clone().asking(approver.clone());
    let invite = stage.world.a.invite;
    let revoked = stage.db.revoke_invite(&admin, invite).await;
    assert!(matches!(revoked, Err(DbError::Internal(_))), "{revoked:?}");
    assert_eq!(approver.asked(), []);
    let invites = stage.db.invites(&stage.admin).await?;
    assert!(invites.iter().any(|it| it.id == invite), "it is gone");
    stage.close().await
}

/// As many people as before are not the same people.
#[tokio::test]
async fn a_move_says_who_comes_and_who_goes() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let tree = Tree::new(&stage.test_db, a);
    // The member reads both, one with the admin, and the other with the guest.
    let from = pages.restricted;
    let to = tree.page(pages.closed.top(), "Party").await?;
    let list = tree.restrict(to).await?;
    for (list, person, level) in [
        (pages.restricted_list, &a.admin, AccessLevel::View),
        (list, &a.member, AccessLevel::Full),
        (list, &a.guest, AccessLevel::View),
    ] {
        let grantee = Grantee::User { user_id: person.id };
        tree.grant(list, grantee, level).await?;
    }
    let below_it = stage
        .create(&stage.member, below(from), PageOrder::Last, "Bonus")
        .await?;
    let approver = Always::new(true);
    let member = stage.member.clone().asking(approver.clone());
    let to = MovePage {
        parent: below(to),
        order: PageOrder::Last,
        access_change: AccessChangeConsent::Accept,
    };
    let page = below_it.node.id;
    stage.db.move_page(&member, page, &to).await?;
    let deed = approver.asked().pop().context("not asked")?;
    let Deed::Move {
        page,
        to,
        readers,
        only_below,
    } = deed
    else {
        anyhow::bail!("{deed:?}");
    };
    let names = |place: &Place| {
        let names = place
            .titles
            .iter()
            .map(|title| title.name.as_str().to_owned());
        names.collect::<Vec<_>>()
    };
    assert_eq!(only_below, people(0, 0));
    // The member cannot open the space `Board`.
    assert_eq!(to.space, None);
    assert_eq!(names(&to), ["Party"]);
    // Nobody can say whether there is another party in a space that is not named.
    assert!(matches!(to.titles[0].mark, Some(Mark::Made(_))), "{to:?}");
    let Thing {
        place,
        below,
        hidden,
    } = page;
    assert_eq!(names(&place), ["Plan", "Budget", "Salaries", "Bonus"]);
    assert!(place.titles.iter().all(|title| title.mark.is_none()));
    assert_eq!((place.is_cut, below, hidden), (false, 0, Hidden::Nothing));
    assert_eq!(
        (readers.before, readers.after),
        (people(2, 0), people(2, 1))
    );
    let guest_comes = BTreeMap::from([(Some(AccessLevel::View), 1)]);
    assert_eq!(
        (readers.more.who, readers.more.to),
        (people(1, 1), guest_comes)
    );
    let admin_goes = BTreeMap::from([(None, 1)]);
    assert_eq!(
        (readers.less.who, readers.less.to),
        (people(1, 0), admin_goes)
    );
    stage.close().await
}

/// A program that may only go into one space cannot take away what it does not see. The person can.
#[tokio::test]
async fn a_confined_program_trashes_only_what_it_sees() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let program = stage.program_for(pages.team.id).await?;
    for page in [pages.child, pages.root] {
        let trashed = db.trash_page(&program, page).await;
        let refusal = refusal(trashed).context("it was trashed")?;
        assert_eq!(refusal.code, ApiErrorCode::Forbidden);
    }
    let leaf = stage
        .create(&program, below(pages.child), PageOrder::Last, "Leaf")
        .await?;
    let together = TrashPages {
        page_ids: vec![leaf.node.id, pages.child],
    };
    let refusal =
        refusal(db.trash_pages(&program, &together).await).context("they were trashed")?;
    assert_eq!(refusal.code, ApiErrorCode::Forbidden);
    db.trash_page(&program, leaf.node.id).await?;
    db.trash_page(&stage.member, pages.child).await?;
    stage.close().await
}

/// Whoever agrees to put several pages in the trash is told of everybody who reads one of them, once.
#[tokio::test]
async fn several_pages_have_the_readers_of_all_of_them() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let tree = Tree::new(&stage.test_db, a);
    let open = tree.page(below(pages.root), "Open").await?;
    let closed = tree.page(below(pages.root), "Closed").await?;
    let list = tree.restrict(closed).await?;
    let person = |actor: &Actor| Grantee::User { user_id: actor.id };
    tree.grant(list, person(&a.member), AccessLevel::Edit)
        .await?;
    tree.grant(list, person(&a.guest), AccessLevel::View)
        .await?;
    let asked = async |page_ids: Vec<PageId>| {
        let approver = Always::new(false);
        let member = stage.member.clone().asking(approver.clone());
        let refused = db.trash_pages(&member, &TrashPages { page_ids }).await;
        assert_eq!(refusal(refused), Some(Refusal::NOT_APPROVED));
        let deed = approver.asked().pop().context("not asked")?;
        let Deed::Trash { pages, readers } = deed else {
            anyhow::bail!("{deed:?}");
        };
        let title = |page: &Thing| {
            page.place
                .titles
                .last()
                .map(|it| it.name.as_str().to_owned())
        };
        let mut titles: Vec<_> = pages.iter().filter_map(title).collect();
        titles.sort();
        anyhow::Ok((titles, readers))
    };
    let named = |titles: &[&str]| titles.iter().map(|&it| it.to_owned()).collect::<Vec<_>>();
    assert_eq!(asked(vec![open]).await?, (named(&["Open"]), people(4, 0)));
    let (_, of_closed) = asked(vec![closed]).await?;
    assert_eq!(of_closed.guests, 1);
    // The member reads both and is one person, and the guest reads only the second.
    let both = asked(vec![open, closed]).await?;
    assert_eq!(both, (named(&["Closed", "Open"]), people(5, 1)));
    stage.close().await
}

/// What the deed counts is what `readable_lists` says of each person.
#[tokio::test]
async fn a_change_says_what_everybody_can_do_and_not_only_who_reads() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let tree = Tree::new(&stage.test_db, a);
    // Everybody may edit the space, one of the guests as well, and each only reads this page, but for the
    // owner. A guest never has full access, whatever is written down, so for that one nothing changes.
    let leaf = tree.page(below(pages.root), "Leaf").await?;
    let list = tree.restrict(leaf).await?;
    let group = a
        .group_of(&stage.test_db, "All", &[&a.member, &a.guest])
        .await?;
    let person = |actor: &Actor| Grantee::User { user_id: actor.id };
    let visitor = a
        .person(&stage.test_db, "Visitor", WorkspaceRole::Guest)
        .await?;
    tree.grant(pages.team.list, person(&a.guest), AccessLevel::Edit)
        .await?;
    for (grantee, level) in [
        (Grantee::Everyone, AccessLevel::View),
        (Grantee::Group { group_id: group }, AccessLevel::Comment),
        (person(&a.owner), AccessLevel::Full),
        (person(&a.guest), AccessLevel::Full),
        (person(&visitor), AccessLevel::View),
    ] {
        tree.grant(list, grantee, level).await?;
    }
    let everybody = [
        &a.owner,
        &a.admin,
        &a.member,
        &a.guest,
        &visitor,
        &stage.world.both,
    ];
    let levels = async || {
        let list = "SELECT access_list_id FROM pages WHERE id = $1";
        let list = sqlx::query_scalar(list).bind(leaf.0);
        let list = AccessListId(list.fetch_one(stage.test_db.pool()).await?);
        let mut levels = Vec::new();
        for actor in everybody {
            let scope = scope(db, actor, a.id).await?;
            levels.push(db.readable_lists(&scope).await?.level(list));
        }
        anyhow::Ok(levels)
    };
    let before = levels().await?;
    let approver = Always::new(true);
    let owner = stage.owner.clone().asking(approver.clone());
    db.inherit_page_access(&owner, leaf).await?;
    let after = levels().await?;
    let deed = approver.asked().pop().context("not asked")?;
    let Deed::ChangeList { readers, .. } = deed else {
        anyhow::bail!("{deed:?}");
    };
    let count = |is_it: fn(&Option<AccessLevel>, &Option<AccessLevel>) -> bool| {
        let mut to = BTreeMap::new();
        for (_, after) in before.iter().zip(&after).filter(|(b, a)| is_it(b, a)) {
            *to.entry(*after).or_default() += 1_u32;
        }
        to
    };
    assert_eq!(readers.more.to, count(|before, after| after > before));
    assert_eq!(readers.less.to, count(|before, after| after < before));
    let edit = Some(AccessLevel::Edit);
    assert_eq!(
        readers.more.to,
        BTreeMap::from([(edit, 3)]),
        "{before:?} {after:?}"
    );
    assert_eq!(readers.less.to, BTreeMap::from([(None, 1)]));
    stage.close().await
}

/// Two that look the same are told apart, wherever they are in the place, and also in the trash.
#[tokio::test]
async fn whatever_looks_the_same_is_marked() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let tree = Tree::new(&stage.test_db, a);
    let twin = tree.page(below(pages.root), "BUDGET").await?;
    let inside = tree.page(below(twin), "Notes").await?;
    tree.page(below(pages.root), "Budgets").await?;
    let hidden = tree.page(below(pages.root), "Budget").await?;
    tree.restrict(hidden).await?;
    let marks = async |page: PageId| {
        let approver = Always::new(false);
        let member = stage.member.clone().asking(approver.clone());
        assert!(stage.db.trash_page(&member, page).await.is_err());
        let deed = approver.asked().pop().context("not asked")?;
        let Deed::Trash { pages, .. } = deed else {
            anyhow::bail!("{deed:?}");
        };
        let [page] = pages.as_slice() else {
            anyhow::bail!("{pages:?}");
        };
        let marks = page.place.titles.iter().map(|title| match title.mark {
            Some(Mark::Twin { nth, of, .. }) => (nth, of),
            Some(Mark::Made(_)) | None => (0, 0),
        });
        anyhow::Ok(marks.collect::<Vec<_>>())
    };
    assert_eq!(marks(pages.child).await?, [(0, 0), (1, 2)]);
    assert_eq!(marks(twin).await?, [(0, 0), (2, 2)]);
    assert_eq!(marks(inside).await?, [(0, 0), (2, 2), (0, 0)]);
    tree.trash(twin).await?;
    assert_eq!(marks(pages.child).await?, [(0, 0), (0, 0)]);
    stage.close().await
}
