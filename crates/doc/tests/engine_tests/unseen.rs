//! Text that an update kills without its author knowing of it.

use std::ops::Range;

use zettel_doc::engine::{
    AddedText, Applied, DocEngine, Edit, Element, NodePath, OctoEngine, Refusal, Stands, TextRun,
    UnseenText,
};

use crate::crafted::{Bytes, HAS_LEFT, HAS_RIGHT, STRING, TEXT, TYPE, hex};
use crate::documents::{
    added_text, apply, block, changed, client, empty, everything, insert, is_unchanged, loaded,
    refusal,
};
use crate::fixtures::Fixture;
use crate::peers::{Peer, merge};
use crate::plain_text::PlainText as _;

/// Ana has typed into three blocks. Bob, who has not seen that, deletes one, moves one, or turns
/// one into code, and his update names only what he saw.
struct AnaAndBob {
    fixture: Fixture,
    log: Vec<Vec<u8>>,
    room: OctoEngine,
}

const ANA: u64 = 11;

impl AnaAndBob {
    fn new() -> Self {
        let fixture = Fixture::load("unseen");
        let log = fixture.all("update").into_iter().map(<[u8]>::to_vec);
        let log: Vec<_> = log.collect();
        let room = loaded(None, &log);
        Self { fixture, log, room }
    }

    /// Applies an update to the page, stores it, and gives the text that it killed.
    fn apply(&mut self, name: &str) -> Vec<UnseenText> {
        let update = self.fixture.one(name);
        let found = unseen_in(apply(&mut loaded(None, &self.log), update));
        // It makes no difference whether the page has just been loaded.
        assert_eq!(unseen_in(apply(&mut self.room, update)), found);
        self.log.push(update.to_vec());
        found
    }
}

/// The text that an update killed, which deletes nothing that was dead before.
fn unseen_in(applied: Applied) -> Vec<UnseenText> {
    let Applied::Changed { unseen, erased, .. } = applied else {
        panic!("it is new");
    };
    assert!(erased.is_empty());
    unseen
}

fn from_ana(clocks: Range<u64>, text: &str, block: &str, after: Option<&str>) -> UnseenText {
    UnseenText {
        client: client(ANA),
        clocks: vec![clocks],
        text: text.to_owned(),
        element: Some("textBlock".to_owned()),
        block: Some(block.to_owned()),
        after: after.map(str::to_owned),
    }
}

#[test]
fn text_that_dies_unseen_is_found() {
    for (deed, block, after) in [
        ("deleted", "first", None),
        ("moved", "second", Some("first")),
        ("coded", "third", Some("second")),
    ] {
        let mut page = AnaAndBob::new();
        let found = page.apply(deed);
        let text = format!("🔥 to {block}");
        assert_eq!(
            found,
            [from_ana(found[0].clocks[0].clone(), &text, block, after)]
        );

        // Ana goes on in all three before she hears of it, and one of the updates comes too late.
        for name in ["first", "second", "third"] {
            let found = page.apply(&format!("late-{name}"));
            if name == block {
                assert_eq!(
                    found,
                    [from_ana(found[0].clocks[0].clone(), "late", block, after)]
                );
            } else {
                assert_eq!(found, []);
            }
        }
    }
}

/// Once a snapshot has replaced the log, nothing tells where a block was that is gone.
#[test]
fn text_for_a_block_long_gone_is_found_without_its_place() {
    let mut page = AnaAndBob::new();
    page.apply("deleted");
    let snapshot = loaded(None, &page.log).encode_snapshot().unwrap();
    page.log = vec![snapshot.into_bytes()];
    page.room = loaded(None, &page.log);
    let found = page.apply("late-first");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "late");
    let UnseenText {
        element,
        block,
        after,
        ..
    } = &found[0];
    assert_eq!((element, block, after), (&None, &None, &None));
}

/// Whoever deletes what they have seen has decided so.
#[test]
fn text_that_somebody_deleted_is_not_unseen() {
    assert_eq!(AnaAndBob::new().apply("seen"), []);
}

/// The browser of the author puts the text back itself. That shows as letters that are new, which an
/// old update that comes again has none of.
#[test]
fn only_what_is_new_counts_as_added() {
    let page = AnaAndBob::new();
    let room = loaded(None, &page.log);
    let added = |update: &[u8]| added_text(&room, update, client(ANA));
    let late = added(page.fixture.one("late-first"));
    assert_eq!(late.len(), 1);
    assert_eq!(late[0].text, "late");
    assert_eq!(added(page.log.last().unwrap()), []);
    assert_eq!(added(&[1, 2, 3]), []);
    // Two letters after one that is known, of which the second is deleted again.
    let text = |letters| {
        let update = Bytes::default().uints([1, 2, 5, 0]);
        let update = update.item(TYPE).in_root().uint(TEXT);
        update.item(STRING).in_item(5, 0).text(letters)
    };
    let typed = text("abc").uints([1, 5, 1, 3, 1]).0;
    let added = |clock, text: &str| {
        let (text, stands) = (text.to_owned(), Stands::Apart);
        vec![AddedText {
            clock,
            text,
            stands,
        }]
    };
    let mut room = empty(1_000);
    assert_eq!(added_text(&room, &typed, client(5)), added(1, "abc"));
    // Of nobody else.
    assert_eq!(added_text(&room, &typed, client(6)), []);
    let first = text("a").uint(0).0;
    let _ = apply(&mut room, &first);
    assert_eq!(added_text(&room, &typed, client(5)), added(2, "bc"));
}

/// Several edits that Yjs has merged, in which Ana deletes some of what she typed. The clocks are the
/// ones that Yjs reads.
#[test]
fn what_an_update_adds_has_the_clocks_that_yjs_gives_it() {
    let fixture = Fixture::load("rescued");
    let mut room = loaded(None, &[fixture.one("update").to_vec()]);
    let update = fixture.one("rescued");
    let clocks = fixture.texts("clock").into_iter();
    let clocks = clocks.map(|clock| clock.parse::<u64>().unwrap());
    // The second was typed into the first.
    let expected = clocks.zip(fixture.texts("letters")).map(|(clock, text)| {
        let (text, stands) = (text.to_owned(), Stands::Apart);
        AddedText {
            clock,
            text,
            stands,
        }
    });
    let expected: Vec<_> = expected.collect();
    assert_eq!(expected[0].text, "one 🔥 two");
    assert_eq!(added_text(&room, update, client(ANA)), expected);
    let _ = apply(&mut room, update);
    assert_eq!(added_text(&room, update, client(ANA)), []);
}

/// Ana's page puts back a sentence with a bold word in it: three strings and the marks of the second. She
/// types a letter directly behind it, one into its first word and a word in another block. What stands
/// behind what is read from where Yjs says that each string was written, whether her browser sends
/// its edits put together or writes out what its document has by now, which cuts the first string in two.
#[test]
fn what_was_written_in_one_go_is_told_from_what_was_typed_elsewhere() {
    let fixture = Fixture::load("written");
    let log: Vec<_> = fixture
        .all("update")
        .into_iter()
        .map(<[u8]>::to_vec)
        .collect();
    let room = loaded(None, &log);
    for name in ["put-together", "written-out"] {
        let strings = fixture.texts(&format!("{name}-string"));
        let expected = strings
            .into_iter()
            .map(|string| match string.split_once(':') {
                Some(("behind", text)) => (text.to_owned(), Stands::Behind),
                Some(("apart", text)) => (text.to_owned(), Stands::Apart),
                Some(_) | None => panic!("{string}"),
            });
        let expected: Vec<_> = expected.collect();
        let added = added_text(&room, fixture.one(name), client(12));
        let added: Vec<_> = added
            .into_iter()
            .map(|part| (part.text, part.stands))
            .collect();
        assert_eq!(added, expected, "{name}");
        assert_eq!(
            expected
                .iter()
                .filter(|(_, stands)| *stands == Stands::Behind)
                .count(),
            3
        );
    }
    // What the document has already was not written by this update: nothing stands behind it.
    let mut room = room;
    let _ = apply(&mut room, fixture.one("put-together"));
    assert_eq!(
        added_text(&room, fixture.one("written-out"), client(12)),
        []
    );
}

/// A text has few marks. A string behind more of them than any text has begins a writing of its own.
#[test]
fn a_string_behind_more_marks_than_a_text_has_stands_apart() {
    let fixture = Fixture::load("written");
    let log: Vec<_> = fixture
        .all("update")
        .into_iter()
        .map(<[u8]>::to_vec)
        .collect();
    let mut room = loaded(None, &log);
    let _ = apply(&mut room, fixture.one("put-together"));
    for (name, stands) in [("few-marks", Stands::Behind), ("many-marks", Stands::Apart)] {
        let added = added_text(&room, fixture.one(name), client(12));
        let added: Vec<_> = added
            .into_iter()
            .map(|part| (part.text, part.stands))
            .collect();
        let expected = [("ab".to_owned(), Stands::Apart), ("cd".to_owned(), stands)];
        assert_eq!(added, expected, "{name}");
        let _ = apply(&mut room, fixture.one(name));
    }
}

#[test]
fn what_is_on_the_page_again_can_be_taken_out() {
    let mut text = from_ana(10..20, "0123456789", "first", None);
    assert!(!text.take_out(&[0..10, 20..30]));
    // In any order, and more than once.
    assert!(text.take_out(&[18..25, 12..14, 13..15]));
    assert_eq!(text.text, "01567");
    assert_eq!(text.clocks, [10..12, 15..18]);
    assert!(text.take_out(std::slice::from_ref(&(0..100))));
    assert_eq!((text.text.as_str(), text.clocks.len()), ("", 0));
}

/// Ana corrects a word, so its letters are not in the order of their clocks.
#[test]
fn unseen_text_reads_as_it_did() {
    let block = insert(&mut empty(ANA), 0, vec![block("wrd").into()]);
    // An "o" after the "w", which is at clock 2.
    let correction = Bytes::default().uints([1, 1, ANA, 5]);
    let correction = correction.item(HAS_LEFT | HAS_RIGHT | STRING);
    let correction = correction.uints([ANA, 2, ANA, 3]).text("o").uint(0).0;
    let log = vec![block, correction];
    let mut room = loaded(None, &log);
    assert_eq!(room.tree().unwrap().plain_text(), "word");

    // Somebody deletes the block, the text node and the "w", and knows of nothing else.
    let deletes = Bytes::default().uints([0, 1, ANA, 1, 0, 3]).0;
    let found = unseen_in(apply(&mut room, &deletes));
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].text.as_str(), found[0].clock()), ("ord", 5));
    assert_eq!(found[0].clocks, [5..6, 3..5]);
}

const BOB: u64 = 12;

/// A page with blocks that have these names, and "x" in each.
fn page(names: &[&str]) -> OctoEngine {
    let mut room = empty(1_000);
    let named = |name: &&str| {
        let block = Element::new("textBlock").with_attribute("id", *name);
        block.with_child(TextRun::new("x")).into()
    };
    insert(&mut room, 0, names.iter().map(named).collect());
    room
}

/// Somebody who has the page open.
fn visitor(id: u64, room: &OctoEngine) -> Peer {
    let mut peer = Peer::new(id);
    peer.receive(&everything(room));
    peer
}

/// What a room does with text that died unseen.
#[derive(Default)]
struct PutBack(Vec<UnseenText>);

impl PutBack {
    fn take(&mut self, applied: Applied) {
        let (new, erased) = match applied {
            Applied::Unchanged { erased } => (Vec::new(), erased),
            Applied::Changed { unseen, erased, .. } => (unseen, erased),
        };
        for text in &mut self.0 {
            text.erase(&erased);
        }
        self.0.extend(new);
    }

    fn texts(&self) -> String {
        self.0.iter().map(|unseen| unseen.text.as_str()).collect()
    }
}

/// Ana types "teh" into a block that is gone, sees the mistake and types "the". Each stroke comes on
/// its own, and before she hears that the block is gone.
fn ana_corrects_herself(ana: &Peer) -> Vec<Vec<u8>> {
    let mut text = ana.text(0);
    text.insert(1, "t").unwrap();
    text.insert(2, "e").unwrap();
    text.insert(3, "h").unwrap();
    text.remove(2, 2).unwrap();
    text.insert(2, "he").unwrap();
    ana.take()
}

#[test]
fn what_its_author_erases_does_not_come_back() {
    let mut room = page(&["first", "second"]);
    let (ana, mut bob) = (visitor(ANA, &room), visitor(BOB, &room));
    let mut put_back = PutBack::default();
    put_back.take(apply(&mut room, &bob.deletion(0)));
    assert_eq!(put_back.texts(), "");

    let strokes = ana_corrects_herself(&ana);
    assert_eq!(strokes.len(), 5);
    for stroke in &strokes[..3] {
        put_back.take(apply(&mut room, stroke));
    }
    assert_eq!(put_back.texts(), "teh");
    let erases = apply(&mut room, &strokes[3]);
    let Applied::Unchanged { erased } = &erases else {
        panic!("it only deletes what is dead");
    };
    let clocks = [0, 1, 2, 3].map(|clock| erased.contains(client(ANA), clock));
    assert_eq!(clocks, [false, true, true, false]);
    put_back.take(erases);
    put_back.take(apply(&mut room, &strokes[4]));
    assert_eq!(put_back.texts(), "the");
    for unseen in &put_back.0 {
        assert_eq!(unseen.element.as_deref(), Some("textBlock"));
        assert_eq!(unseen.block.as_deref(), Some("first"));
    }

    // All at once it is the same.
    let mut room = page(&["first", "second"]);
    let (ana, mut bob) = (visitor(ANA, &room), visitor(BOB, &room));
    let _ = apply(&mut room, &bob.deletion(0));
    let mut put_back = PutBack::default();
    put_back.take(apply(&mut room, &merge(&ana_corrects_herself(&ana))));
    assert_eq!(put_back.texts(), "the");
}

/// Ana types in two blocks that are both gone, and it all comes in one update.
#[test]
fn text_for_two_blocks_is_two_pieces() {
    let mut room = page(&["first", "second", "third"]);
    let (ana, mut bob) = (visitor(ANA, &room), visitor(BOB, &room));
    let _ = apply(&mut room, &bob.deletion(2));
    let _ = apply(&mut room, &bob.deletion(1));
    ana.text(1).insert(1, "one").unwrap();
    ana.text(2).insert(1, "two").unwrap();
    // The third block went first, when the second was still there.
    let late = merge(&ana.take());
    let found = unseen_in(apply(&mut room, &late));
    let pieces = [("one", "second", "first"), ("two", "third", "second")];
    let expected = (0..).step_by(3).zip(pieces);
    let expected = expected
        .map(|(clock, (text, block, after))| from_ana(clock..clock + 3, text, block, Some(after)));
    assert_eq!(found, expected.collect::<Vec<_>>());
}

/// What dies when an attribute is set twice at once is no text.
#[test]
fn only_text_is_reported() {
    let mut room = page(&["first"]);
    let (ana, bob) = (visitor(ANA, &room), visitor(BOB, &room));
    for (peer, value) in [(&ana, "left"), (&bob, "right")] {
        let mut block = peer.block(0);
        block.set_attribute("align", value).unwrap();
        let update = merge(&peer.take());
        assert_eq!(unseen_in(apply(&mut room, &update)), []);
    }
}

/// An honest update names each clock once, but nothing keeps others from naming it twice.
#[test]
fn ranges_that_overlap_name_what_is_in_them() {
    let block = insert(&mut empty(ANA), 0, vec![block("word").into()]);
    let mut room = loaded(None, &[block]);
    // The block, its text node and the four letters, in ranges that are neither sorted nor apart.
    let deletes = Bytes::default().uints([0, 1, ANA, 4, 3, 2, 0, 4, 1, 1, 2, 4]);
    assert_eq!(unseen_in(apply(&mut room, &deletes.0)), []);
    assert!(is_unchanged(&apply(&mut room, &deletes.0)));
}

/// It is still known where the text belongs when the letter that it follows was erased before.
#[test]
fn text_after_an_erased_letter_is_found_with_its_place() {
    let mut room = page(&["first", "second"]);
    let (ana, mut bob) = (visitor(ANA, &room), visitor(BOB, &room));
    let mut text = ana.text(1);
    text.insert(1, "ab").unwrap();
    text.remove(2, 1).unwrap();
    for update in ana.take() {
        let _ = apply(&mut room, &update);
    }
    let found = unseen_in(apply(&mut room, &bob.deletion(1)));
    assert_eq!(found, [from_ana(0..1, "a", "second", Some("first"))]);
    // After the "b", which is clock 1.
    let late = Bytes::default().uints([1, 1, ANA, 2]);
    let late = late
        .item(HAS_LEFT | STRING)
        .uints([ANA, 1])
        .text("c")
        .uint(0);
    let found = unseen_in(apply(&mut room, &late.0));
    assert_eq!(found, [from_ana(2..3, "c", "second", Some("first"))]);
}

/// The server's own edits delete what it has seen, but browsers may still write there.
#[test]
fn text_for_a_block_that_the_server_removed_is_found() {
    let mut room = page(&["first", "second"]);
    let ana = visitor(ANA, &room);
    let revision = room.revision();
    let edit = Edit::Replace {
        parent: NodePath::ROOT,
        range: 1..2,
        nodes: Vec::new(),
    };
    room.edit(revision, &edit).unwrap().unwrap();
    ana.text(1).insert(1, "late").unwrap();
    let update = merge(&ana.take());
    let found = unseen_in(apply(&mut room, &update));
    assert_eq!(found, [from_ana(0..4, "late", "second", Some("first"))]);
}

/// An element or a text next to letters makes y-octo panic in a debug build when somebody else
/// deletes it.
#[test]
fn nothing_but_letters_is_next_to_letters() {
    let page = insert(&mut empty(ANA), 0, vec![block("words").into()]);
    let crafted = hex("01034200840b050361626344420003616263c742000b050600");
    for mut room in [
        loaded(None, std::slice::from_ref(&page)),
        loaded(Some(&page), &[]),
    ] {
        assert!(matches!(
            refusal(&mut room, &crafted),
            Refusal::Unsupported(_)
        ));
        // Bob deletes the block and all that is in it.
        let honest = room.apply_update(&[0, 1, 11, 1, 0, 7], client(BOB));
        assert_eq!(honest.unwrap(), changed());
        room.encode_snapshot().unwrap();
    }
}

/// The pieces of a text by where they are, as `(clocks, text)`, in the order of their first clocks.
type Pieces = Vec<(Vec<Range<u64>>, String)>;

/// Ana has typed in several places of a block that is gone, in any order, and corrected some of it.
/// What comes back has to read as Yjs shows it, and what she typed in two places is two pieces.
#[test]
fn late_text_is_a_piece_for_each_place_and_reads_as_in_yjs() {
    let records = Fixture::load("late").records();
    let cases: Vec<_> = records.split(|(name, _)| name == "case").skip(1).collect();
    assert_eq!(cases.len(), 60);
    let mut wrong = 0;
    for case in cases {
        let all = |wanted: &str| {
            let named = case.iter().filter(|(name, _)| name == wanted);
            named.map(|(_, bytes)| bytes.clone()).collect::<Vec<_>>()
        };
        let mut room = loaded(None, &all("update"));
        for deletion in all("deletion") {
            let _ = apply(&mut room, &deletion);
        }
        // She may have deleted something else that is gone, too.
        let Applied::Changed { unseen, .. } = apply(&mut room, &all("late")[0]) else {
            panic!("it is new");
        };
        let found = unseen.into_iter().map(|text| {
            assert_eq!(text.block.as_deref(), Some("first"));
            (text.clocks, text.text)
        });
        let mut found: Pieces = found.collect();
        found.sort_by_key(|(clocks, _)| clocks[0].start);
        if found != places(case) {
            wrong += 1;
            println!("{found:?}, not {:?}", places(case));
        }
    }
    assert_eq!(wrong, 0);
}

fn places(case: &[(String, Vec<u8>)]) -> Pieces {
    let mut places = Pieces::new();
    let mut clock = 0;
    for (name, bytes) in case {
        let value = String::from_utf8_lossy(bytes);
        match name.as_str() {
            "place" => places.push(Default::default()),
            "clock" => clock = value.parse().unwrap(),
            "letters" => {
                let (clocks, text) = places.last_mut().unwrap();
                let letters = clock..clock + value.encode_utf16().count() as u64;
                match clocks.last_mut() {
                    Some(last) if last.end == letters.start => last.end = letters.end,
                    Some(_) | None => clocks.push(letters),
                }
                text.push_str(&value);
            }
            _ => {}
        }
    }
    places.retain(|(_, text)| !text.is_empty());
    places.sort_by_key(|(clocks, _)| clocks[0].start);
    places
}
