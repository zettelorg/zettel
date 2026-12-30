//! Pieces of the Markdown of a page: which place they name, and what is written there.

use proptest::prelude::*;
use zettel_api::{Block, BlockContent, HeadingLevel, Inline, Mark, PageTitle, WIRE_LIMITS};
use zettel_doc::markdown::{
    Exchange, Names, Occurs, Rewrite, RewriteError, Rewritten, render, rewrite,
};
use zettel_doc::words::{Likeness, NotOne};

use crate::generate::words;
use crate::markdown_rewrite::{assert_rewritten, colored, exchange, pieces, sentence};
use crate::markdown_support::{bulleted, code, heading, line, names, one, page, toggle};
use crate::support::{marked, page_id, paragraph, text};

fn everywhere(current: &[Block], old: &str, new: &str) -> Result<Rewritten, RewriteError> {
    let piece = Exchange {
        old: old.to_owned(),
        new: new.to_owned(),
        occurs: Occurs::Everywhere,
    };
    rewrite(current, &names(), Rewrite::Pieces(&[piece]))
}

#[track_caller]
fn assert_exchanged(have: &[Block], (old, new): (&str, &str), want: &[Block]) {
    let rewritten = exchange(have, &[(old, new)]).unwrap();
    assert_eq!(rewritten.blocks, want, "{old} > {new}");
}

#[test]
fn a_piece_occurs_exactly_once() {
    let current = page(vec![
        (0, paragraph("one two")),
        (0, paragraph("two ababa")),
        (0, bulleted("three")),
    ]);
    let failed = |of: &[(&str, &str)]| exchange(&current, of).unwrap_err();
    let twice = |of: &str| match failed(&[(of, "x")]) {
        RewriteError::NotOne {
            piece: 1,
            why: NotOne::Several { found, how, places },
        } => {
            assert_eq!((found, how), (2, Likeness::Exact));
            places.iter().map(ToString::to_string).collect::<Vec<_>>()
        }
        other => panic!("expected two places, not {other:?}"),
    };
    assert_eq!(twice("two"), ["one two", "two ababa"]);
    assert_eq!(twice("aba"), ["two ababa", "two ababa"]);
    let empty = RewriteError::NotOne {
        piece: 1,
        why: NotOne::Empty,
    };
    assert_eq!(failed(&[("", "x")]), empty);
    assert_eq!(
        failed(&[("three", "3"), ("one two", "x"), ("two\n\ntwo", "y")]),
        RewriteError::Overlap { piece: 2, other: 3 }
    );
    let error = failed(&[("one", "1"), ("four", "4")]).to_string();
    assert_eq!(
        error,
        "piece 2 is nowhere in the page, with other escapes, quotes and spaces neither"
    );
    let error = failed(&[("one", "1"), ("two ababe", "4")]).to_string();
    assert_eq!(
        error,
        "piece 2 is nowhere in the page, with other escapes, quotes and spaces neither. What is there and \
         most like it:\ntwo ababa"
    );
    let error = failed(&[("two", "2")]).to_string();
    assert_eq!(
        error,
        "piece 1 occurs 2 times in the page, and has to name one place: write more of what is around it. \
         It is there in:\none two\ntwo ababa"
    );

    // Over two blocks, next to another, and none is looked up in what another one brought.
    let rewritten = exchange(
        &current,
        &[
            ("ababa", "one two"),
            ("one two\n\ntwo", "ababa"),
            ("- three", "4"),
        ],
    );
    let contents: Vec<_> = rewritten
        .unwrap()
        .blocks
        .into_iter()
        .map(|block| block.content)
        .collect();
    assert_eq!(contents, [paragraph("ababa one two"), paragraph("4")]);
}

/// Between reading and writing a page is renamed, and another one is hidden from the reader.
#[test]
fn pieces_do_not_freeze_a_title_that_has_changed() {
    let page_link = Inline::PageLink { page_id: page_id() };
    let current = line(vec![text("see "), page_link.clone(), text(" today")]);
    let seen = render(&current, &names()).unwrap();
    assert!(seen.markdown.contains("Trip"));
    let mut renamed = names();
    let title = PageTitle::try_from("Journey".to_owned()).unwrap();
    renamed.pages.insert(page_id(), title);
    for names in [renamed, Names::default()] {
        assert_ne!(names.fingerprint(&current), seen.names);
        let one = pieces(&[("today", "now")]);
        let rewritten = rewrite(&current, &names, Rewrite::Pieces(&one)).unwrap();
        let wanted = line(vec![text("see "), page_link.clone(), text(" now")]);
        assert_rewritten(rewritten, &wanted, &[]);
        // With the old title in it, the piece is not found.
        let one = pieces(&[("see [Trip \\[2026\\]]", "read [Trip \\[2026\\]]")]);
        let error = rewrite(&current, &names, Rewrite::Pieces(&one)).unwrap_err();
        let RewriteError::NotOne { piece: 1, why } = error else {
            panic!("{error:?}");
        };
        assert!(matches!(why, NotOne::Nowhere { .. }), "{why:?}");
    }
}

/// Each is looked for in the whole page.
#[test]
fn only_so_many_pieces_are_exchanged_at_once() {
    let many = vec![("a", "b"); 51];
    let error = exchange(&one(paragraph("a")), &many).unwrap_err();
    assert_eq!(error, RewriteError::TooManyPieces { found: 51, max: 50 });
}

/// Programs leave out what only Markdown needs, or write it where it is not.
#[test]
fn a_piece_with_other_escapes_is_found_and_ends_the_same() {
    let have = page(vec![
        (0, paragraph("5 * 3 [cm] <b> & so_on")),
        (0, toggle("a < b")),
        (0, sentence(vec![marked("really", &[Mark::Italic])])),
    ]);
    let markdown = render(&have, &names()).unwrap().markdown;
    assert!(
        markdown.contains(r"5 \* 3 \[cm\] &lt;b> & so_on"),
        "{markdown}"
    );
    let mut want = have.clone();
    want[0].content = paragraph("5 * 4 [cm] <b> & so_on");
    for piece in [
        (r"5 \* 3 \[cm\]", r"5 \* 4 \[cm\]"),
        ("5 * 3 [cm]", "5 * 4 [cm]"),
        (
            r"5 * 3 \[cm\] \<b\> &amp; so\_on",
            r"5 * 4 \[cm\] \<b\> &amp; so\_on",
        ),
    ] {
        assert_exchanged(&have, piece, &want);
    }
    let mut want = have.clone();
    want[1].content = toggle("a < c");
    assert_exchanged(&have, ("<summary>a < b", "<summary>a < c"), &want);
    let mut want = have.clone();
    want[2].content = sentence(vec![marked("really", &[Mark::Italic]), text(" so")]);
    assert_exchanged(&have, (r"\_really\_", r"\_really\_ so"), &want);
}

/// The signs of the page are signs, whatever they would mean in the piece as it came.
#[test]
fn stars_of_the_page_do_not_become_italics() {
    let have = one(paragraph("a*b*c and d*e*f"));
    let want = one(paragraph("a*b*C and d*e*F"));
    assert_exchanged(&have, ("a*b*c and d*e*f", "a*b*C and d*e*F"), &want);
}

#[test]
fn a_piece_with_other_quotes_and_spaces_is_found() {
    let have = page(vec![
        (0, paragraph("She said: “it’s 5\u{a0}km – or more…”")),
        (0, bulleted("one")),
        (0, bulleted("two")),
    ]);
    let mut want = have.clone();
    want[0].content = paragraph("She said: “it’s 6\u{a0}km – or more…”");
    let piece = (
        "said:  \"it's 5 km - or more...\"",
        "said:  \"it's 6 km - or more...\"",
    );
    assert_exchanged(&have, piece, &want);

    let mut want = have.clone();
    want[2].content = bulleted("two more");
    for end in ["\n", "\r\n", "  \n"] {
        let of = |last: &str| format!("- one{end}- {last}");
        assert_exchanged(&have, (&of("two"), &of("two more")), &want);
    }
}

/// Which white space goes is only certain where it was named as it is.
#[test]
fn white_space_beside_a_piece_goes_only_if_it_was_named() {
    let have = page(vec![(0, paragraph("a * b")), (0, paragraph("c"))]);
    assert_exchanged(&have, ("a * b\n\n", ""), &have[1..]);
    // What both begin or end with stays as it is on the page.
    let mut want = have.clone();
    want[0].content = paragraph("a * d");
    assert_exchanged(&have, (" a * b ", " a * d "), &want);
    for (old, new) in [
        ("a * b ", "a * d"),
        (" a * b", "a * b"),
        ("a * b\n\n\n", ""),
    ] {
        let result = exchange(&have, &[(old, new)]);
        let is_exact = render(&have, &names()).unwrap().markdown.contains(old);
        assert!(
            !is_exact && result.is_err(),
            "{old:?} > {new:?}: {result:?}"
        );
    }
}

#[test]
fn a_piece_that_is_like_several_places_changes_none() {
    let have = page(vec![
        (0, paragraph("“so” it is")),
        (0, paragraph("‘so’ and \"so” again")),
    ]);
    let error = exchange(&have, &[("“so\"", "x")]).unwrap_err();
    let RewriteError::NotOne {
        piece: 1,
        why: NotOne::Several { found, how, places },
    } = error
    else {
        panic!("{error:?}");
    };
    assert_eq!((found, how, places.len()), (2, Likeness::Lenient, 2));
    assert_eq!(places[1].as_str(), "‘so’ and \"so” again");
    // Written as one of them is, it is that one.
    let mut want = have.clone();
    want[0].content = paragraph("x it is");
    assert_exchanged(&have, ("“so”", "x"), &want);
    // An empty line between two blocks is no space between two words.
    let have = page(vec![(0, paragraph("one")), (0, paragraph("two"))]);
    assert!(exchange(&have, &[("one two", "x")]).is_err());
}

#[test]
fn a_piece_can_be_meant_wherever_it_is() {
    let have = page(vec![
        (0, paragraph("ab ab")),
        (0, code(None, "ab = 1")),
        (0, heading(HeadingLevel::One, "Ab")),
    ]);
    let want = page(vec![
        (0, paragraph("c c")),
        (0, code(None, "c = 1")),
        (0, heading(HeadingLevel::One, "Ab")),
    ]);
    assert_eq!(everywhere(&have, "ab", "c").unwrap().blocks, want);
    // With one place it is that one, and without any it is an error.
    assert_eq!(everywhere(&have, "= 1", "= 1").unwrap().blocks, have);
    let error = everywhere(&have, "nothing", "x").unwrap_err();
    assert!(matches!(error, RewriteError::NotOne { piece: 1, .. }));
    // Like all others, it does not overlap with another piece.
    let mut of = pieces(&[("ab ab", "x"), ("ab", "c")]);
    of[1].occurs = Occurs::Everywhere;
    let error = rewrite(&have, &names(), Rewrite::Pieces(&of)).unwrap_err();
    assert_eq!(error, RewriteError::Overlap { piece: 1, other: 2 });
}

/// A letter that is everywhere on a page, and a long text for it: a small request could ask for any amount.
#[test]
fn what_is_put_everywhere_is_limited() {
    let have = one(paragraph(&"a".repeat(1_000)));
    let long = "b".repeat(WIRE_LIMITS.body_request_bytes / 1_000 + 1);
    let error = everywhere(&have, "a", &long).unwrap_err();
    assert!(matches!(error, RewriteError::Parse(_)), "{error}");
    let have = one(paragraph(&"a".repeat(100_001)));
    let error = everywhere(&have, "a", "b").unwrap_err();
    let (found, max) = (100_001, 100_000);
    assert_eq!(error, RewriteError::TooManyPlaces { found, max });
}

/// `text` as somebody writes it who escapes nothing, or everything.
fn with_escapes(text: &str, escapes: bool) -> String {
    let escaped = |c: char| match escapes && c.is_ascii_punctuation() {
        true => format!("\\{c}"),
        false => c.to_string(),
    };
    text.chars().map(escaped).collect()
}

proptest! {
    /// Beside the block that a piece names nothing is touched, and in it the words around what is new stay as
    /// they were, however the piece was escaped.
    #[test]
    fn a_page_ends_the_same_however_a_piece_is_escaped(
        before in words(),
        inside in "[a-z*_<&\\[\\]~`]{1,12}",
        after in words(),
        escapes in any::<bool>(),
    ) {
        let mark = [colored()];
        let with = |word: &str| page(vec![
            (0, BlockContent::Paragraph { text: vec![marked("above ", &mark), text(&format!("{before}."))] }),
            (0, paragraph(&format!("unique{inside} {word}"))),
            (0, BlockContent::Paragraph { text: vec![text(&format!(".{after}")), marked("below", &mark)] }),
        ]);
        let have = with("old");
        let piece = |word: &str| with_escapes(&format!("unique{inside} {word}"), escapes);
        let rewritten = exchange(&have, &[(&piece("old"), &piece("new"))]);
        prop_assert_eq!(rewritten.unwrap().blocks, with("new"));
    }
}
