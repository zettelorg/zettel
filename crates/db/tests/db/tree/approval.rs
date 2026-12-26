//! A caller whose changes somebody has to agree to.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, AccessLevel, ApiErrorCode, Grantee, MovePage, PageEdit, PageOrder,
    PageTitle, TokenScope,
};
use zettel_db::approval::{Approver, Deed, Place, Readers, Thing};
use zettel_db::{DbError, Refusal, Scope};
use zettel_test_support::fixtures::Tree;

use super::support::{Stage, below, refusal};
use crate::support::token_scope;

/// Always decides the same, and remembers what it was asked about.
#[derive(Debug, Default)]
struct Always {
    agrees: bool,
    asked: Mutex<Vec<Deed>>,
}

impl Approver for Always {
    fn approves(&self, deed: &Deed) -> bool {
        self.list().push(deed.clone());
        self.agrees
    }
}

impl Always {
    fn new(agrees: bool) -> Arc<Self> {
        let asked = Mutex::default();
        Arc::new(Self { agrees, asked })
    }

    fn asked(&self) -> Vec<Deed> {
        self.list().clone()
    }

    fn list(&self) -> MutexGuard<'_, Vec<Deed>> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn people(people: u32, guests: u32) -> Readers {
    Readers { people, guests }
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
    };
    for agrees in [false, true] {
        let program = token_scope(&stage.test_db, db, a, &a.member, TokenScope::Write).await?;
        let program = db.begin_activity(program, "change_page", None).await?;
        let approver = Always::new(agrees);
        let asking = program.asking(approver.clone());
        let changed = db.edit_page(&asking, child, &edit).await;
        let [Deed::Write { to, readers }] = &approver.asked()[..] else {
            anyhow::bail!("not asked once about a text: {approver:?}");
        };
        // As it was before: that is what was approved.
        let titles: Vec<_> = to.titles.iter().map(|title| title.as_str()).collect();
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
    let Deed::Move { page, to, readers } = deed else {
        anyhow::bail!("{deed:?}");
    };
    let titled = |title: &str| -> Result<PageTitle> { Ok(PageTitle::try_from(title.to_owned())?) };
    // The member cannot open the space `Board`.
    assert_eq!(to.space, None);
    assert_eq!(to.titles, [titled("Party")?]);
    let Thing {
        place,
        below,
        hidden,
    } = page;
    let Place { is_cut, titles, .. } = place;
    let expected = ["Plan", "Budget", "Salaries", "Bonus"].map(titled);
    let expected = expected.into_iter().collect::<Result<Vec<_>>>()?;
    assert_eq!((is_cut, titles, below, hidden), (false, expected, 0, 0));
    assert_eq!(
        (readers.before, readers.after),
        (people(2, 0), people(2, 1))
    );
    assert_eq!((readers.gain, readers.lose), (people(1, 1), people(1, 0)));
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
    db.trash_page(&program, leaf.node.id).await?;
    db.trash_page(&stage.member, pages.child).await?;
    stage.close().await
}
