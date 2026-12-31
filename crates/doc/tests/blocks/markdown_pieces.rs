//! Pieces of the Markdown of a page: which place they name, and what is written there.

use zettel_api::{
    Block, BlockContent, CellKind, HeadingLevel, Inline, Mark, PageTitle, TableRow, WIRE_LIMITS,
};
use zettel_doc::markdown::{
    Exchange, Exchanged, Names, Occurs, Rewrite, RewriteError, Rewritten, render, rewrite,
};
use zettel_doc::words::{Likeness, NotOne, Written};

use crate::markdown_rewrite::{assert_rewritten, exchange, pieces, sentence};
use crate::markdown_support::{bulleted, cell, code, heading, line, names, one, page, toggle};
use crate::support::{marked, page_id, paragraph, text};

pub(crate) fn everywhere(
    current: &[Block],
    old: &str,
    new: &str,
) -> Result<Rewritten, RewriteError> {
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

/// The page stays as it is, and the author gets the stretch as the page writes it. That is accepted, and does what
/// the author has asked for.
#[track_caller]
fn assert_quoted(have: &[Block], (old, new): (&str, &str), written: &str, want: &[Block]) {
    let error = exchange(have, &[(old, new)]).unwrap_err();
    let quoted = RewriteError::Unlike {
        piece: 1,
        written: Written::Whole(written.to_owned()),
    };
    assert_eq!(error, quoted, "{old} > {new}");
    assert_exchanged(have, (written, new), want);
}

#[test]
fn a_piece_occurs_exactly_once() {
    let current = page(vec![
        (0, paragraph("one two")),
        (0, paragraph("two ababa")),
        (0, bulleted("three")),
    ]);
    let failed = |of: &[(&str, &str)]| exchange(&current, of).unwrap_err();
    let twice = |of: &str| {
        let error = failed(&[(of, "x")]);
        let RewriteError::NotOne {
            piece: 1,
            why: NotOne::Several { found, how, places },
        } = &error
        else {
            panic!("expected two places, not {error:?}");
        };
        assert_eq!((*found, *how), (2, Likeness::Exact));
        places.iter().map(ToString::to_string).collect::<Vec<_>>()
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
    // A sign that is a mark on the page is no letter.
    let mut want = have.clone();
    want[2].content = paragraph("_really_ so");
    let piece = (r"\_really\_", r"\_really\_ so");
    assert_quoted(&have, piece, "_really_", &want);
}

/// What is put on the page is the new text, to the letter: nothing of how the page writes the old one gets into it.
#[test]
fn what_is_put_in_is_the_new_text_alone() {
    let have = one(paragraph("5 * 3"));
    let code_mark = |text: &str| marked(text, &[Mark::Code]);
    let want = one(sentence(vec![code_mark("5 * 3")]));
    assert_exchanged(&have, ("5 * 3", "`5 * 3`"), &want);
    let want = one(sentence(vec![
        text("5 "),
        marked("times", &[Mark::Italic]),
        text(" 3"),
    ]));
    assert_exchanged(&have, ("5 * 3", "5 *times* 3"), &want);
    let have = one(paragraph("Use <div> here"));
    let want = one(sentence(vec![
        text("Use "),
        code_mark("<div>"),
        text(" here"),
    ]));
    let written = "Use &lt;div> here";
    assert_exchanged(&have, (written, "Use `<div>` here"), &want);
    // Without the escape it is read as a tag, which is text on a page too.
    assert_exchanged(&have, ("Use <div> here", "Use `<div>` here"), &want);
}

/// Stars that are letters on the page would be marks in the piece as it came.
#[test]
fn a_piece_that_means_something_else_is_not_taken() {
    let have = one(paragraph("a*b*c and d"));
    let want = one(paragraph("a*b*C and d"));
    assert_quoted(&have, ("a*b*c", r"a\*b\*C"), r"a\*b\*c", &want);

    // Quotes and spaces are letters as well.
    let have = one(paragraph("She said: “it’s 5\u{a0}km – or more…”"));
    let old = "said:  \"it's 5 km - or more...\"";
    let written = "said: “it’s 5\u{a0}km – or more…”";
    let want = one(paragraph("She said nothing"));
    assert_quoted(&have, (old, "said nothing"), written, &want);

    // The words are in two items, and somebody takes them for a line.
    let have = page(vec![(0, bulleted("Call Bob")), (0, bulleted("Monday"))]);
    let mut want = have.clone();
    want[0].content = bulleted("Call Bob on Tuesday");
    want.pop();
    let piece = ("Call Bob - Monday", "Call Bob on Tuesday");
    assert_quoted(&have, piece, "Call Bob\n- Monday", &want);

    // In code nothing has an escape, and all white space counts.
    let have = one(code(None, "if x:\n\ty = \"&lt;\""));
    let want = one(code(None, "if x:\n\ty = 1"));
    let piece = ("if x:\n    y = \"&lt;\"", "if x:\n\ty = 1");
    assert_quoted(&have, piece, "if x:\n\ty = \"&lt;\"", &want);
    assert_quoted(&have, ("y = \"<\"", "y = 1"), "y = \"&lt;\"", &want);
}

/// Ends of lines and the depth of a list are taken as they mean the same, and the new text says how deep each item is.
#[test]
fn a_piece_with_other_lines_is_taken_if_it_is_the_same_list() {
    let have = page(vec![(0, bulleted("one")), (0, bulleted("two"))]);
    let mut want = have.clone();
    want[1].content = bulleted("two more");
    for end in ["\n", "\r\n", "  \n"] {
        let of = |last: &str| format!("- one{end}- {last}");
        assert_exchanged(&have, (&of("two"), &of("two more")), &want);
    }

    let have = page(vec![(0, bulleted("a")), (1, bulleted("b"))]);
    let rewritten = exchange(&have, &[("- a\n    - b", "- a\n    - b\n    - c")]).unwrap();
    let indents: Vec<_> = rewritten.blocks.iter().map(|it| it.indent.get()).collect();
    assert_eq!(indents, [0, 1, 1]);
    assert_eq!(rewritten.blocks[..2], have);
    // Somewhat deeper, it would not have the item below it any more.
    let have = page(vec![
        (0, bulleted("a")),
        (1, bulleted("b")),
        (2, bulleted("c")),
    ]);
    let error = exchange(&have, &[("- a\n     - b", "- x")]).unwrap_err();
    let written = Written::Whole("- a\n  - b".to_owned());
    assert_eq!(error, RewriteError::Unlike { piece: 1, written });
    let rewritten = exchange(&have, &[("- a\n  - b", "- x")]).unwrap();
    assert_eq!(rewritten.blocks.len(), 2);
}

/// What a piece begins and ends with is as much of the white space of the page as it says, so the new text goes with the
/// rest of it.
#[test]
fn white_space_at_the_ends_of_a_piece_is_taken_to_the_letter() {
    let nested = page(vec![(0, bulleted("a")), (1, bulleted("b * c"))]);
    let mut want = nested.clone();
    want[1].content = bulleted("b * d");
    for before in ["", " ", "  ", "\n  "] {
        let of = |line: &str| format!("{before}- b * {line}");
        assert_exchanged(&nested, (&of("c"), &of("d")), &want);
    }

    // What is below an item stays there.
    for (below, after) in [(paragraph("p"), "\n\n"), (bulleted("p"), "\n")] {
        let have = page(vec![(0, bulleted("a * b")), (1, below)]);
        let mut want = have.clone();
        want[0].content = bulleted("a * c");
        let of = |line: &str| format!("- a * {line}{after}");
        assert_exchanged(&have, (&of("b"), &of("c")), &want);
    }

    // What the new text does to the line behind it is what it does without any slip.
    let have = one(BlockContent::Bulleted {
        text: vec![text("a * b"), Inline::LineBreak, text("c")],
    });
    let new = "a * d\n\n";
    let exact = exchange(&have, &[("a \\* b\\\n", new)]).unwrap();
    assert_eq!(exchange(&have, &[("a * b\\\n", new)]).unwrap(), exact);

    let have = one(code(None, "if x:\n\ty = “1”"));
    let want = one(code(None, "if x:\n\ty = 2"));
    assert_quoted(&have, ("\ty = \"1\"", "\ty = 2"), "\ty = “1”", &want);
}

/// A backslash at the end of a line breaks it, so for whoever compares it is white space, also where it is a letter of
/// code. At an end of a piece it is there to the letter, with all of the white space beside it.
#[test]
fn a_line_break_at_an_end_of_a_piece_is_white_space() {
    let have = page(vec![(0, code(None, "a\\")), (0, paragraph("b"))]);
    let want = page(vec![(0, code(None, "ac")), (0, paragraph("b"))]);
    assert_exchanged(&have, ("\\\n```\n\nb", "c\n```\n\nb"), &want);
    let error = exchange(&have, &[("\\\n  ```\n\nb", "c\n```\n\nb")]).unwrap_err();
    assert_eq!(error, RewriteError::OtherEnds { piece: 1 });
}

/// How the new text would go with other white space than it was written for is a guess.
#[test]
fn a_piece_with_other_white_space_at_its_ends_changes_nothing() {
    let have = page(vec![(0, paragraph("a * b")), (0, paragraph("c"))]);
    assert_exchanged(&have, ("a * b\n\n", ""), &have[1..]);
    let code = one(code(None, "if x:\n\ta * b"));
    let refused = RewriteError::OtherEnds { piece: 1 };
    for (have, old) in [
        (&have, " a * b "),
        (&have, "a * b "),
        (&have, "\n\na * b"),
        (&have, "a * b\n\n\n"),
        (&code, "    a * b"),
        (&code, "\n    a * b"),
    ] {
        let error = exchange(have, &[(old, "c")]).unwrap_err();
        assert_eq!(error, refused, "{old:?}");
        // What it says to do is enough.
        assert!(exchange(have, &[(old.trim(), "c")]).is_ok(), "{old:?}");
    }
    assert!(refused.to_string().contains("out of `old`"), "{refused}");
}

/// The page writes some characters with several, and a part of one is no text of the page.
#[test]
fn a_part_of_an_escape_is_no_place() {
    // The star alone means the same, so all that stands for it goes.
    let have = one(paragraph("5 * 3"));
    assert_exchanged(&have, ("* 3", "times 3"), &one(paragraph("5 times 3")));
    let everywhere_blocks = |have: &[Block], old: &str, new: &str| {
        let rewritten = everywhere(have, old, new);
        rewritten.map(|rewritten| (rewritten.blocks, rewritten.exchanged))
    };
    let done = |places, alike| vec![Exchanged::Everywhere { places, alike }];

    let have = one(paragraph("5 * 3 * 2"));
    let error = everywhere_blocks(&have, "*", "x").unwrap_err();
    assert!(
        error.to_string().contains("copy it from the page"),
        "{error}"
    );
    let want = (one(paragraph("5 x 3 x 2")), done(2, 0));
    assert_eq!(everywhere_blocks(&have, r"\*", "x").unwrap(), want);

    let have = one(paragraph("a < b & c"));
    let want = (one(paragraph("a < b and c")), done(1, 0));
    assert_eq!(everywhere_blocks(&have, "&", "and").unwrap(), want);
    let have = one(paragraph("AT&T"));
    let error = everywhere(&have, "amp", "speaker").unwrap_err();
    let sign = "&amp;".to_owned();
    assert_eq!(error, RewriteError::Cut { piece: 1, sign });

    // In a paragraph, a character is written once: these are two.
    let have = one(paragraph("R&D and &lt;"));
    let want = (one(paragraph("RandD and andlt;")), done(2, 0));
    assert_eq!(everywhere_blocks(&have, "&amp;", "and").unwrap(), want);
    let RewriteError::NotOne { why, .. } = exchange(&have, &[("&amp;", "and")]).unwrap_err() else {
        panic!("it is there twice");
    };
    assert!(matches!(why, NotOne::Several { found: 2, .. }), "{why:?}");

    // Even in code, a table writes a bar with a backslash.
    let bars = |words: &str| {
        let words = vec![marked(words, &[Mark::Code])];
        let cells = vec![cell(CellKind::Header, 1, 1, words)];
        let rows = vec![TableRow { cells }];
        one(BlockContent::Table { rows })
    };
    let error = exchange(&bars(r"a\|b"), &[("|b`", "x`")]).unwrap_err();
    let sign = r"\|".to_owned();
    assert_eq!(error, RewriteError::Cut { piece: 1, sign });
    assert_exchanged(&bars(r"a\|b"), (r"\|b`", "x`"), &bars(r"a\x"));

    // In code there is no escape.
    let have = one(code(None, r"\*\*"));
    let want = (one(code(None, r"\x\x")), done(2, 0));
    assert_eq!(everywhere_blocks(&have, "*", "x").unwrap(), want);
}

#[test]
fn whoever_changes_a_piece_everywhere_is_told_what_is_only_like_it() {
    let have = one(paragraph("it's it’s it’s"));
    let rewritten = everywhere(&have, "it's", "it is").unwrap();
    assert_eq!(rewritten.blocks, one(paragraph("it is it’s it’s")));
    let (places, alike) = (1, 2);
    assert_eq!(
        rewritten.exchanged,
        [Exchanged::Everywhere { places, alike }]
    );
    let mut of = pieces(&[("it's", "x"), ("it’s", "y")]);
    of[1].occurs = Occurs::Everywhere;
    let rewritten = rewrite(&have, &names(), Rewrite::Pieces(&of)).unwrap();
    let (places, alike) = (2, 1);
    assert_eq!(
        rewritten.exchanged,
        [Exchanged::Once, Exchanged::Everywhere { places, alike }]
    );
}

/// Of several pieces that are not on the page as they are written, the one that means something else is named.
#[test]
fn the_piece_that_is_wrong_is_named() {
    let have = page(vec![
        (0, paragraph("1 * a")),
        (0, paragraph("2 * b")),
        (0, paragraph("*c*")),
        (0, paragraph("4 * d")),
    ]);
    let of = [("4 * d", "4"), ("*c*", "3"), ("2 * b", "2"), ("1 * a", "1")];
    let error = exchange(&have, &of).unwrap_err();
    let written = Written::Whole(r"\*c\*".to_owned());
    assert_eq!(error, RewriteError::Unlike { piece: 2, written });
    let mut right = of;
    right[1].0 = r"\*c\*";
    let rewritten = exchange(&have, &right).unwrap();
    let texts = ["1", "2", "3", "4"].map(|line| (0, paragraph(line)));
    assert_eq!(rewritten.blocks, page(texts.into()));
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
