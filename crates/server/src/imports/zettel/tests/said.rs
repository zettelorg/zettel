//! What was said about a page is on it, in the right mouth, or the report says how much is not.

use zettel_api::{CommentBody, PageId, UnlinkedChoice, UserId, WIRE_LIMITS};
use zettel_db::imports::{ImportedThread, PendingNote};

use super::super::super::care::Care;
use super::super::super::labels::Tags;
use super::super::super::pages::draft_some;
use super::super::super::session::Wishes;
use super::super::super::testing::InMemory;
use super::*;

fn by(number: u32) -> Value {
    json!({ "kind": "person", "person": { "user_id": uuid(number), "display_name": "Ana" }, "through": null })
}

fn on_words(number: u32, quote: &str, comments: Vec<Value>) -> Value {
    json!({ "id": uuid(number), "anchor": { "kind": "text", "quote": quote }, "status": { "state": "open" }, "comments": comments })
}

fn words(text: &str) -> Value {
    json!([{ "type": "text", "text": text, "marks": [] }])
}

/// A line whose words have the mark of this thread.
fn marked(number: u32) -> Value {
    paragraph(json!([text(
        "Soup",
        json!([{ "type": "comment", "thread_id": uuid(number) }])
    )]))
}

fn threads(whole: &Whole) -> Vec<&ImportedThread> {
    let parts = whole.parts.iter();
    parts.flat_map(|part| &part.extras.threads).collect()
}

fn comments(whole: &Whole) -> usize {
    let threads = threads(whole).into_iter();
    threads.map(|thread| thread.comments.len()).sum()
}

fn made(session: &mut InMemory, room: usize) -> Result<Whole> {
    let is_over = &|| false;
    Ok(whole(
        session,
        ItemOrdinal(0),
        &[],
        Bounds { room, is_over },
    )?)
}

/// Where a thread is, is where its mark is, whatever the file says of it.
#[test]
fn a_thread_is_where_its_mark_is() -> Result<()> {
    let one = || vec![comment(by(80), words("yes"))];
    let mut about_the_page = on_words(62, "", one());
    about_the_page["anchor"] = json!({ "kind": "page" });
    let mut marked_page = on_words(63, "", one());
    marked_page["anchor"] = json!({ "kind": "page" });
    let said = json!([
        on_words(60, "Something else", one()),
        on_words(61, "Bread", one()),
        about_the_page,
        marked_page,
    ]);
    let (whole, _) = first(export(
        &[(json!([]), json!([marked(60), marked(63)]), said)],
        &[],
    )?)?;
    let threads = threads(&whole).into_iter();
    let anchors: Vec<_> = threads
        .map(|thread| serde_json::to_value(&thread.anchor))
        .collect::<Result<_, _>>()?;
    assert_eq!(
        anchors,
        [
            json!({ "kind": "text", "quote": "Soup" }),
            json!({ "kind": "detached", "quote": "Bread" }),
            json!({ "kind": "page" }),
            json!({ "kind": "text", "quote": "Soup" }),
        ]
    );
    Ok(())
}

/// Anybody can write a file in which the person who imports it says something, so the report says how much of it they do.
#[test]
fn what_comes_in_as_your_own_is_counted() -> Result<()> {
    let said = json!([on_words(
        60,
        "Soup",
        vec![
            comment(by(80), words("mine")),
            comment(by(81), words("theirs")),
            comment(by(80), words("mine as well")),
        ]
    )]);
    let mut session = session(export(&[(json!([]), json!([marked(60)]), said)], &[])?)?;
    session.importer = Some(serde_json::from_value::<UserId>(json!(uuid(80)))?);
    let whole = made(&mut session, PLENTY)?;
    assert_eq!(
        counts(&whole),
        [(W::CommentByAnother, 1), (W::CommentAsOwn, 2)]
    );
    Ok(())
}

/// A long comment by somebody else is two, and a thread has no more than any other for that.
#[test]
fn a_thread_has_as_many_comments_as_it_can_after_they_are_divided() -> Result<()> {
    let long = "x".repeat(CommentBody::MAX_CHARS);
    let most = WIRE_LIMITS.thread_comments;
    let said = json!([on_words(
        60,
        "Soup",
        vec![comment(by(80), words(&long)); most]
    )]);
    let (whole, _) = first(export(&[(json!([]), json!([marked(60)]), said)], &[])?)?;
    assert_eq!(comments(&whole), most);
    let begins = threads(&whole)[0].comments.iter().all(|comment| {
        serde_json::to_string(&comment.body).is_ok_and(|body| body.contains("Ana:"))
    });
    assert!(begins, "nobody has said one of them");
    let half = u32::try_from(most / 2)?;
    assert_eq!(
        counts(&whole),
        [(W::CommentByAnother, half), (W::CommentsLeftOut, half)]
    );
    Ok(())
}

/// Forty threads of twenty comments.
fn many() -> Value {
    let thread = |number| on_words(number, "Soup", vec![comment(by(80), words("yes")); 20]);
    (100..140).map(thread).collect::<Vec<_>>().into()
}

/// The text of a page comes first, and then as much as there is room for of what was said about it.
#[test]
fn many_comments_cost_no_page_its_text() -> Result<()> {
    let mut session = session(export(&[(json!([]), json!([marked(100)]), many())], &[])?)?;
    let mut found = Vec::new();
    for room in [200_000, 400_000, 1 << 20, 8 << 20] {
        (session.room, session.is_all) = (room, true);
        let whole = made(&mut session, room)?;
        assert!(!whole.is_lost, "{room}");
        assert_eq!(whole.parts[0].blocks.len(), 1);
        let left_out = whole.tally.counts().into_iter();
        let left_out = left_out.filter(|it| it.warning == W::CommentsLeftOut);
        let left_out: u32 = left_out.map(|it| it.count).sum();
        assert_eq!(comments(&whole) + usize::try_from(left_out)?, 800, "{room}");
        found.push(comments(&whole));
    }
    assert!(found.is_sorted() && found[0] < 800, "{found:?}");
    assert_eq!(found.last(), Some(&800));
    Ok(())
}

/// A page without its content still has what was said about it, and whatever is not there is counted: when its content is
/// something that nobody knows, when it is too much for this server, and when it cannot be stored.
#[test]
fn a_page_without_its_content_has_what_was_said() -> Result<()> {
    let unknown = export(&[(json!([]), json!([{ "id": 1 }]), many())], &[])?;
    let (whole, _) = first(unknown.clone())?;
    assert!(whole.is_lost);
    assert_eq!(comments(&whole), 800);
    let threads = threads(&whole);
    let is_detached = |it: &&ImportedThread| matches!(it.anchor, ThreadAnchor::Detached { .. });
    assert!(threads.iter().all(is_detached));
    assert_eq!(
        counts(&whole),
        [(W::DamagedContent, 1), (W::CommentByAnother, 800)]
    );

    let wishes = Wishes {
        root: PageId::generate(),
        tags: Tags::new(&[]),
        unlinked: UnlinkedChoice::Leave,
    };
    let large = vec![marked(100); 20_000];
    let large = export(&[(json!([]), large.into(), many())], &[])?;
    let analysed = read(large.clone())?;
    for (care, expected) in [(Care::None, 800), (Care::WithoutContent, 0)] {
        let mut session = session(large.clone())?;
        // Enough for what was said, and not for the text.
        let room = 6 << 20;
        (session.room, session.is_all) = (room, true);
        let is_over = &|| false;
        let bounds = Bounds { room, is_over };
        let next = PendingNote {
            ordinal: ItemOrdinal(0),
            unlinked: Vec::new(),
            warnings: Vec::new(),
        };
        let some = draft_some(&mut session, &wishes, &[next], (care, bounds))?;
        let [drafted] = &some[..] else {
            anyhow::bail!("{} pages", some.len());
        };
        let threads = drafted.parts.iter().flat_map(|part| &part.extras.threads);
        let there: usize = threads.map(|thread| thread.comments.len()).sum();
        assert_eq!(there, expected, "{care:?}");
        let told = drafted.tally.counts();
        let left_out = told.iter().find(|it| it.warning == W::CommentsLeftOut);
        let left_out = left_out.map_or(0, |it| it.count);
        assert_eq!(usize::try_from(left_out)?, 800 - expected, "{told:?}");
    }
    assert!(!analysed.is_hopeless(&analysed.items[0]));
    Ok(())
}

/// The text is there, and the report says that something after it is not.
#[test]
fn a_file_that_is_damaged_after_the_text_says_so() -> Result<()> {
    let mut entries = entries(&[(json!([]), json!([marked(100)]), many())], &[]);
    let (_, record) = entries.get_mut(1).context("no page")?;
    let end = record.len() * 3 / 4;
    record.truncate(end);
    let (whole, _) = first(zipped(entries)?)?;
    assert!(!whole.is_lost);
    assert_eq!(whole.parts[0].blocks.len(), 1);
    let told = counts(&whole);
    assert!(told.contains(&(W::DamagedContent, 1)), "{told:?}");
    assert!((1..800).contains(&comments(&whole)));
    Ok(())
}

/// Nothing can end a computation from outside, so it asks itself.
#[test]
fn a_list_ends_once_nobody_waits_for_it() -> Result<()> {
    let page = (json!([]), json!([]), json!([]));
    let mut session = session(export(&vec![page; 50], &[])?)?;
    let asked = std::cell::Cell::new(0);
    let is_over = || {
        asked.set(asked.get() + 1);
        asked.get() > 10
    };
    assert_eq!(session.export.items(0..50, &is_over)?.len(), 10);
    asked.set(0);
    assert_eq!(session.export.report(&is_over).importable, 10);
    Ok(())
}

/// The text is one loss, and what was said after the damage another.
#[test]
fn damage_behind_a_text_that_is_too_large_is_told_of() -> Result<()> {
    let said = json!([
        on_words(60, "Soup", vec![comment(by(80), words("yes"))]),
        on_words(61, "Bread", vec![comment(by(80), words("no"))]),
    ]);
    let long = paragraph(words(&"long ".repeat(50_000)));
    let mut entries = entries(&[(json!([]), json!([marked(60), long]), said)], &[]);
    let record = format!("zettel/pages/{}.json", uuid(1));
    let (_, bytes) = entries
        .iter_mut()
        .find(|(name, _)| *name == record)
        .context("no page")?;
    let second = uuid(61);
    let cut = String::from_utf8(bytes.clone())?
        .find(&second)
        .context("no thread")?;
    bytes.truncate(cut);
    let mut session = session(zipped(entries)?)?;
    // The long line alone is more than a page of this server can be.
    session.most_of_page = 100_000;
    let choices = zettel_db::imports::ImportChoices {
        tags: Vec::new(),
        public: Vec::new(),
        unlinked_attachments: UnlinkedChoice::Leave,
    };
    let wishes = Wishes::new(PageId::generate(), &choices);
    let pending = PendingNote {
        ordinal: ItemOrdinal(0),
        unlinked: Vec::new(),
        warnings: Vec::new(),
    };
    let is_over = &|| false;
    let bounds = Bounds {
        room: PLENTY,
        is_over,
    };
    let some = draft_some(&mut session, &wishes, &[pending], (Care::None, bounds))?;
    let counts = some[0].tally.counts().into_iter();
    let counts: Vec<_> = counts.map(|told| (told.warning, told.count)).collect();
    assert!(counts.contains(&(W::PageTooLarge, 1)), "{counts:?}");
    assert!(counts.contains(&(W::DamagedContent, 1)), "{counts:?}");
    Ok(())
}
