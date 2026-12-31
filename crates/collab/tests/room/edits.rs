//! Changes by the server.

use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Weak};

use zettel_api::{
    Block, BlockContent, EditRefusal as EditRefusalOnPage, HeadingLevel, Indent, Inline,
    PageServerMessage, ThreadId, WIRE_LIMITS,
};
use zettel_collab::{
    Allowance, CloseReason, EditName, EditRefused, EditTicket, Input, Output, Plan, Planned,
    Policy, Receipt, ReloadReason, SaveResult,
};
use zettel_doc::blocks::{COMMENT_RANGE, KnownThreads, comment_mark, read};
use zettel_doc::engine::{
    DocEngine, Edit, EditRefusal, Element, MarkName, Node, NodePath, TextRange, TextRun,
};
use zettel_doc::markdown::{Names, parse};
use zettel_doc::words::HeadingError;

use crate::support::account;
use crate::support::db::Db;
use crate::support::rig::{Rig, logs, messages};

fn insert(index: usize, text: &str) -> Edit {
    let block = Element::new("textBlock").with_child(TextRun::new(text));
    Edit::Insert {
        parent: NodePath::ROOT,
        index,
        nodes: vec![block.into()],
    }
}

fn edit(rig: &mut Rig, ticket: u64, edits: Vec<Edit>) {
    rig.input(Input::Edit {
        plan: Plan::new(0, move |_, _| Ok(edits)),
        author: account(7),
        ticket: EditTicket(ticket),
    });
}

/// Adds a block at the end of the page.
pub(crate) fn append<E: DocEngine>(rig: &mut Rig<E>, ticket: u64, text: &'static str) {
    rig.input(Input::Edit {
        plan: Plan::new(0, move |tree, _| {
            Ok(vec![insert(tree.children.len(), text)])
        }),
        author: account(7),
        ticket: EditTicket(ticket),
    });
}

/// Adds a block, and then one where there is no place for it.
pub(crate) fn append_and_fail(rig: &mut Rig, ticket: u64) {
    edit(rig, ticket, vec![insert(0, "never"), insert(1_000, "-")]);
}

fn answers(rig: &mut Rig) -> Vec<(u64, Result<zettel_api::BodyPoint, EditRefused>)> {
    let mut answers = Vec::new();
    for said in std::mem::take(&mut rig.said) {
        if let Output::Answer { ticket, result } = said {
            answers.push((ticket.0, result));
        }
    }
    answers
}

#[test]
fn a_change_is_one_batch_and_one_frame_and_answered_after_the_commit() {
    let mut rig = Rig::new();
    let mut ana = rig.join(1, 1);
    let edits = (0..5).map(|index| insert(index, &format!("line {index}")));
    edit(&mut rig, 1, edits.collect());
    assert_eq!(answers(&mut rig), []);
    assert!(rig.take(ana.peer).is_empty());

    rig.save();
    assert!(!rig.has_unsaved());
    assert_eq!(answers(&mut rig), [(1, Ok(rig.db.point(5)))]);
    let frames = rig.read(&mut ana);
    assert_eq!(logs(&frames).len(), 1);
    assert_eq!(logs(&frames)[0].entries.len(), 5);
    assert_eq!(ana.editor.text(), "line 0\nline 1\nline 2\nline 3\nline 4");
    assert_eq!(rig.db.rows[&1].author, Some(account(7)));
}

#[test]
fn one_refused_edit_undoes_the_others() {
    let mut rig = Rig::new();
    let mut ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "by Ana");
    rig.send(&ana, update);
    let edits = [
        insert(0, "1"),
        insert(0, "2"),
        insert(99, "3"),
        insert(0, "4"),
        insert(0, "5"),
    ];
    edit(&mut rig, 1, edits.into());
    let mut said = rig.said.iter();
    assert!(said.any(|said| matches!(said, Output::Reload(ReloadReason::Undo))));
    let refused = EditRefused::Refused(EditRefusal::IndexOutOfRange { len: 3 });
    assert_eq!(answers(&mut rig), [(1, Err(refused))]);

    // Nobody notices, and what others had written is saved.
    let update = ana.editor.type_in(0, true, "!");
    rig.send(&ana, update);
    rig.save_all();
    assert_eq!(rig.text(), ["by Ana!"]);
    let frames = rig.read(&mut ana);
    assert_eq!(logs(&frames).last().unwrap().received, 2);
    assert!(rig.closed.is_empty());
}

#[test]
fn a_plan_sees_which_version_it_changes_and_may_refuse() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "one");
    rig.send(&ana, update);
    rig.save();
    let expected = rig.db.point(1);
    let replace = move |rig: &mut Rig, ticket| {
        rig.input(Input::Edit {
            plan: Plan::new(0, move |_, at| match at == Some(expected) {
                true => Ok(vec![insert(0, "new")]),
                false => Err(EditRefused::Changed),
            }),
            author: account(7),
            ticket: EditTicket(ticket),
        });
    };
    // An edit that is not stored yet is a change that nobody can have seen.
    let update = ana.editor.type_in(0, true, "!");
    rig.send(&ana, update);
    replace(&mut rig, 1);
    assert_eq!(answers(&mut rig), [(1, Err(EditRefused::Changed))]);
    rig.save();
    replace(&mut rig, 2);
    assert_eq!(answers(&mut rig), [(2, Err(EditRefused::Changed))]);
    assert_eq!(rig.text(), ["one!"]);
}

#[test]
fn a_change_of_nothing_is_answered_when_the_page_is_stored() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    edit(&mut rig, 1, Vec::new());
    assert_eq!(answers(&mut rig), [(1, Ok(rig.db.point(0)))]);
    let update = ana.editor.add_block(0, "a", "text");
    rig.send(&ana, update);
    edit(&mut rig, 2, Vec::new());
    assert_eq!(answers(&mut rig), []);
    rig.save();
    assert_eq!(answers(&mut rig), [(2, Ok(rig.db.point(1)))]);
}

#[test]
fn whoever_waits_for_a_page_that_ends_is_told() {
    let mut rig = Rig::new();
    append(&mut rig, 1, "never stored");
    let ended = EditRefused::Ended(zettel_collab::CloseReason::Gone);
    rig.input(Input::End(zettel_collab::CloseReason::Gone));
    append(&mut rig, 2, "too late");
    assert_eq!(
        answers(&mut rig),
        [(1, Err(ended.clone())), (2, Err(ended))]
    );
    assert!(!rig.has_unsaved());
}

fn paragraphs(count: usize) -> Vec<Block> {
    vec![Block::new(BlockContent::Paragraph { text: Vec::new() }); count]
}

fn plan(rig: &mut Rig, ticket: u64, plan: Plan) -> Result<zettel_api::BodyPoint, EditRefused> {
    let author = account(7);
    let ticket = EditTicket(ticket);
    rig.input(Input::Edit {
        plan,
        author,
        ticket,
    });
    rig.save_all();
    answers(rig).pop().unwrap().1
}

/// A short block takes some fifty times as much memory as is stored of it.
#[test]
fn programs_and_browsers_make_no_page_of_too_many_blocks() {
    let max = WIRE_LIMITS.page_blocks;
    let too_many = Err(EditRefused::TooManyBlocks { max });
    let mut rig = Rig::new();
    let at = plan(&mut rig, 1, Plan::append(paragraphs(max - 1), drop)).unwrap();
    let ana = rig.join(1, 1);
    assert_eq!(
        plan(&mut rig, 2, Plan::append(paragraphs(2), drop)),
        too_many
    );
    let more = Plan::replace(at, paragraphs(max + 1), KnownThreads::default(), drop);
    assert_eq!(plan(&mut rig, 3, more), too_many);
    // Nothing of it is there, and nobody else has noticed.
    assert_eq!(rig.text().len(), max - 1);
    assert_eq!(rig.closed, []);

    let update = ana.editor.add_block(0, "a", "the last one");
    rig.send(&ana, update);
    rig.save_all();
    assert_eq!(rig.text().len(), max);
    let update = ana.editor.add_block(0, "b", "too much");
    rig.send(&ana, update);
    let told = messages(&rig.take(ana.peer));
    let (first, reason) = (2, EditRefusalOnPage::DocumentFull);
    assert_eq!(
        told.last(),
        Some(&PageServerMessage::Refused { first, reason })
    );
    assert_eq!(rig.why_closed(&ana), Some(CloseReason::TooLarge));
    rig.save_all();
    assert_eq!(rig.text().len(), max);

    // And it can be made smaller.
    let bob = rig.join(2, 2);
    let at = rig.db.point(rig.db.last());
    plan(
        &mut rig,
        4,
        Plan::replace(at, paragraphs(3), KnownThreads::default(), drop),
    )
    .unwrap();
    assert_eq!(rig.text().len(), 3);
    assert_eq!(rig.why_closed(&bob), None);
}

/// The heading is looked for when the room makes the change, on the page that people type into.
#[test]
fn text_goes_under_a_heading_as_the_page_is_by_then() {
    let mut rig = Rig::new();
    let blocks = |markdown: &str| parse(markdown, &Names::default()).unwrap().blocks;
    let page = Plan::append(blocks("# Bread\n\nrye\n\n# Milk"), drop);
    plan(&mut rig, 1, page).unwrap();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(2, "a", "typed");
    rig.send(&ana, update);

    let (tell, told) = sync_channel(2);
    let under = |heading: &str| {
        let tell = tell.clone();
        let tell = move |planned| tell.send(planned).unwrap();
        Plan::append_under(heading.to_owned(), Names::default(), blocks("oat"), tell)
    };
    plan(&mut rig, 2, under("# Bread")).unwrap();
    assert_eq!(told.recv().unwrap(), Planned::Made);
    assert_eq!(rig.text(), ["Bread", "rye", "typed", "oat", "Milk"]);

    assert_eq!(
        plan(&mut rig, 3, under("Butter")),
        Err(EditRefused::Changed)
    );
    let refused = told.recv().unwrap();
    assert!(
        matches!(&refused, Planned::NoSection(HeadingError::Missing { headings }) if headings.listed().len() == 2),
        "{refused:?}"
    );
    assert_eq!(rig.text().len(), 5);
}

/// A heading can be inside of a toggle, and so is the text that goes under it.
#[test]
fn text_under_a_heading_in_a_toggle_stays_in_it() {
    let mut rig = Rig::new();
    let block = |indent: u8, content: BlockContent| Block {
        id: None,
        indent: Indent::try_from(indent).unwrap(),
        content,
    };
    let line = |text: &str| {
        vec![Inline::Text {
            text: text.to_owned(),
            marks: Vec::new(),
        }]
    };
    let level = HeadingLevel::One;
    let page = vec![
        block(0, BlockContent::Toggle { text: line("more") }),
        block(
            1,
            BlockContent::Heading {
                level,
                text: line("Bread"),
            },
        ),
        block(0, BlockContent::Paragraph { text: line("end") }),
    ];
    plan(&mut rig, 1, Plan::append(page, drop)).unwrap();
    let blocks = parse("oat\n\n- a\n  - b", &Names::default())
        .unwrap()
        .blocks;
    let under = Plan::append_under("Bread".to_owned(), Names::default(), blocks, drop);
    plan(&mut rig, 2, under).unwrap();
    assert_eq!(rig.text(), ["more", "Bread", "oat", "a", "b", "end"]);
    let now = read(&rig.db.document().tree().unwrap());
    let indents: Vec<u8> = now.iter().map(|block| block.indent.get()).collect();
    assert_eq!(indents, [0, 1, 1, 1, 2, 0]);
}

/// Whoever says which version they have read adds nothing to another one, also one that is not stored yet.
#[test]
fn text_is_added_only_to_the_version_that_was_named() {
    let mut rig = Rig::new();
    let first = plan(&mut rig, 1, Plan::append(paragraphs(1), drop)).unwrap();
    let on_it = |read| Plan::append(paragraphs(1), drop).only_on(read);
    let second = plan(&mut rig, 2, on_it(first)).unwrap();
    assert_eq!(rig.text().len(), 2);
    let late = plan(&mut rig, 3, on_it(first));
    assert_eq!(late, Err(EditRefused::Changed));
    assert_eq!(rig.text().len(), 2);
    plan(&mut rig, 4, on_it(second)).unwrap();
    assert_eq!(rig.text().len(), 3);
}

/// Whoever asks for the same once more waits for this to go.
fn with_turn(plan: Plan) -> (Plan, Weak<Receipt>) {
    let turn = Some(Box::new(()) as Box<_>);
    let name = Some(EditName {
        key: [1; 32],
        account: account(7),
        request: [2; 32],
    });
    let receipt = Arc::new(Receipt {
        turn,
        name,
        ..Receipt::default()
    });
    let turn = Arc::downgrade(&receipt);
    (plan.with(receipt), turn)
}

/// The receipt goes with the edit, and nobody can think that the edit is not on its way while it is.
#[test]
fn a_receipt_goes_with_the_rows_of_its_edit_until_they_are_stored() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let ask = |rig: &mut Rig, ticket, plan| {
        let (author, ticket) = (account(7), EditTicket(ticket));
        rig.input(Input::Edit {
            plan,
            author,
            ticket,
        });
    };
    let (plan, turn) = with_turn(Plan::append(paragraphs(1), drop));
    ask(&mut rig, 1, plan);
    let update = ana.editor.add_block(0, "a", "typed");
    rig.send(&ana, update);
    let out = rig.freeze();
    assert_eq!(out.receipts().count(), 1);
    // It comes back unsaved, and then somebody else has taken its numbers.
    rig.input(Input::Saved(out.ended(SaveResult::Unclear)));
    drop(out);
    assert!(turn.upgrade().is_some());
    let out = rig.freeze();
    assert_eq!(out.receipts().count(), 1);
    let saved = rig.db.save(&out, rig.db.epoch);
    rig.input(Input::Saved(out.ended(saved)));
    drop(out);
    assert!(turn.upgrade().is_none(), "nobody will ever get a turn");
    rig.save_all();

    // One that is refused leaves nothing behind.
    let too_many = paragraphs(WIRE_LIMITS.page_blocks);
    let (plan, turn) = with_turn(Plan::append(too_many, drop));
    ask(&mut rig, 2, plan);
    assert!(turn.upgrade().is_none());
    assert!(!rig.has_unsaved());
}

/// Whoever sends it again must hear that it was done, or a second one would take away what others have typed since.
#[test]
fn a_receipt_of_a_change_of_nothing_is_stored_before_the_answer() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "text");
    rig.send(&ana, update);
    rig.save_all();
    let _ = answers(&mut rig);
    let (nothing, turn) = with_turn(Plan::append(Vec::new(), drop));
    let (author, ticket) = (account(7), EditTicket(3));
    rig.input(Input::Edit {
        plan: nothing,
        author,
        ticket,
    });
    assert_eq!(answers(&mut rig), [], "nothing is stored yet");
    let out = rig.freeze();
    assert_eq!((out.receipts().count(), out.rows().count()), (1, 0));
    let saved = rig.db.save(&out, rig.db.epoch);
    rig.input(Input::Saved(out.ended(saved)));
    drop(out);
    assert_eq!(answers(&mut rig), [(3, Ok(rig.db.point(1)))]);
    assert!(turn.upgrade().is_none());
    assert!(!rig.has_unsaved());
}

/// The mark of a comment on all the text of the page: the server writes it for whoever commented, and
/// it will take `bytes` of memory until it is saved.
fn comment(ticket: u64, who: u128, bytes: usize) -> (Input, MarkName) {
    let mark = comment_mark(ThreadId::generate());
    let name = mark.name.clone();
    let plan = Plan::new(bytes, move |_, _| {
        let (range, most) = (TextRange::everything(), COMMENT_RANGE);
        Ok(vec![Edit::AddMark {
            range,
            mark,
            most,
            beside: zettel_doc::engine::Beside::Every,
        }])
    });
    let input = Input::Edit {
        plan: plan.as_server(),
        author: account(who),
        ticket: EditTicket(ticket),
    };
    (input, name)
}

/// The names of the marks on the words of the first block.
fn marks(rig: &Rig) -> Vec<MarkName> {
    let tree = rig.db.document().tree().unwrap();
    let Some(Node::Element(block)) = tree.children.first() else {
        panic!("no block");
    };
    let Some(Node::Text(runs)) = block.children.first() else {
        panic!("no text");
    };
    runs[0].marks.keys().cloned().collect()
}

/// Nobody has edited a page by commenting on it. What the server writes for a comment is still the
/// commenter's to wait for: it is their share of the page that fills up, and nobody else's.
#[test]
fn what_the_server_writes_for_somebody_has_no_author_and_waits_at_their_cost() {
    let policy = Policy {
        share_bytes: 10_000,
        ..Policy::default()
    };
    let mut rig = Rig::with(Db::new(), policy);
    let mut ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "words");
    rig.send(&ana, update);
    rig.save_all();

    let (first, one) = comment(1, 7, 0);
    rig.input(first);
    // While that waits, more of the same account does not fit, and as much of another one does.
    rig.input(comment(2, 7, 20_000).0);
    assert_eq!(answers(&mut rig), [(2, Err(EditRefused::Busy))]);
    let (other, two) = comment(3, 8, 20_000);
    rig.input(other);
    assert_eq!(answers(&mut rig), [], "answered after the commit");
    rig.save_all();
    let last = rig.db.last();
    let stored = [(1, Ok(rig.db.point(last - 1))), (3, Ok(rig.db.point(last)))];
    assert_eq!(answers(&mut rig), stored);

    let authors: Vec<_> = rig.db.history().map(|(_, row)| row.author).collect();
    assert_eq!(authors, [Some(account(1)), None, None]);
    let mut there = marks(&rig);
    there.sort();
    let mut expected = [one, two];
    expected.sort();
    assert_eq!(there, expected);
    // Everybody on the page gets the marks like any other edit, and the words are as they were.
    let frames = rig.read(&mut ana);
    assert_eq!(logs(&frames).len(), 2);
    assert_eq!(ana.editor.text(), "words");
    assert_eq!(rig.text(), ["words"]);
    // Once it is saved, the account has its share again.
    rig.input(comment(4, 7, 20_000).0);
    rig.save_all();
    assert!(matches!(answers(&mut rig)[..], [(4, Ok(_))]));
}

/// An account that has broken the page too often writes nothing to it, and the server writes nothing
/// to it in its place either.
#[test]
fn the_server_writes_nothing_for_an_account_that_may_only_read() {
    let mut rig = Rig::new();
    let ana = rig.join(1, 1);
    let update = ana.editor.add_block(0, "a", "words");
    rig.send(&ana, update);
    rig.save_all();
    let allow = |rig: &mut Rig, allowance| {
        let account = account(7);
        rig.input(Input::Allow { account, allowance });
    };
    allow(&mut rig, Allowance::Reading);
    rig.input(comment(1, 7, 0).0);
    assert_eq!(answers(&mut rig), [(1, Err(EditRefused::Busy))]);
    assert!(!rig.has_unsaved());
    assert_eq!(marks(&rig), []);
    // Nobody else is kept from it.
    let (other, theirs) = comment(2, 8, 0);
    rig.input(other);
    rig.save_all();
    assert!(matches!(answers(&mut rig)[..], [(2, Ok(_))]));
    assert_eq!(marks(&rig), [theirs]);
    // Less than everything is still enough, when it is not this, and so is all of it again.
    let rest = [
        Allowance::KnownClients,
        Allowance::Full,
        Allowance::Everything,
    ];
    for (ticket, allowance) in (3..).zip(rest) {
        allow(&mut rig, allowance);
        rig.input(comment(ticket, 7, 0).0);
        rig.save_all();
        assert!(
            matches!(answers(&mut rig)[..], [(_, Ok(_))]),
            "{allowance:?}"
        );
    }
    assert_eq!(marks(&rig).len(), 4);
    assert!(
        rig.db
            .history()
            .all(|(seq, row)| row.author.is_none() || *seq == 1)
    );
}
