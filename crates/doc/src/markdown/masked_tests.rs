use proptest::prelude::*;
use serde_json::json;
use zettel_api::ThreadId;

use super::*;

const SITE: &str = "https://example.org/secret-plan";

fn text(words: &str, marks: Vec<Mark>) -> Inline {
    Inline::Text {
        text: words.to_owned(),
        marks,
    }
}

fn to(address: &str) -> Mark {
    Mark::Link {
        href: LinkHref::parse(address).unwrap(),
    }
}

fn paragraph(id: &str, text: Vec<Inline>) -> Block {
    Block {
        id: Some(id.to_owned().try_into().unwrap()),
        ..Block::new(BlockContent::Paragraph { text })
    }
}

/// A line with a link, a mention of somebody, a link to a page, a comment and a colour.
fn rich() -> (Vec<Block>, PageId, UserId) {
    let (page_id, user_id) = (PageId::generate(), UserId::generate());
    let mention = Inline::Mention {
        id: Some("m1".to_owned().try_into().unwrap()),
        user_id,
    };
    let comment = Mark::Comment {
        thread_id: ThreadId::generate(),
    };
    let color: Mark =
        serde_json::from_value(json!({ "type": "color", "text": "rose", "background": null }))
            .unwrap();
    let line = vec![
        text("Teh ", vec![]),
        text("plan", vec![to(SITE)]),
        text(" of ", vec![comment]),
        mention,
        text(" ", vec![]),
        text("is in", vec![Mark::Bold, color]),
        text(" ", vec![]),
        Inline::PageLink { page_id },
    ];
    let next = vec![text("Do not touch.", vec![Mark::Italic])];
    let blocks = vec![paragraph("a", line), paragraph("b", next)];
    (blocks, page_id, user_id)
}

#[test]
fn a_model_gets_the_words_and_no_address() {
    let (blocks, page, user) = rich();
    let masked = Masked::new(&blocks).unwrap();
    let sent = masked.markdown();
    assert_eq!(
        sent,
        "Teh [plan](https://link.invalid/1) of [@Someone](zettel:user/1) **is in** [Page](zettel:page/1)\n\n\
         _Do not touch._\n"
    );
    for secret in [SITE, &page.0.to_string(), &user.0.to_string()] {
        assert!(!sent.contains(secret), "{secret}");
    }
}

#[test]
fn what_the_model_keeps_leads_to_where_it_led() {
    let (blocks, page_id, user_id) = rich();
    let masked = Masked::new(&blocks).unwrap();
    let answer = masked.markdown().replace("Teh", "The");
    let new = masked.changed(&answer).unwrap();
    assert_eq!(new.len(), 2);
    // The one that nobody has changed is the same to the letter, and both are the blocks that they were.
    assert_eq!(new[1], blocks[1]);
    assert_eq!(new[0].id, blocks[0].id);
    let (_, line) = new[0].content.as_line().unwrap();
    assert_eq!(line[1], text("plan", vec![to(SITE)]));
    assert!(line.contains(&Inline::PageLink { page_id }));
    let id = Some("m1".to_owned().try_into().unwrap());
    assert!(line.contains(&Inline::Mention { id, user_id }));
    // A comment stands on words that are on the page, and a suggestion is not.
    let json = serde_json::to_string(&new).unwrap();
    assert!(!json.contains("thread_id"), "{json}");

    // Written beside it, it is another mention.
    let beside = masked.beside(masked.markdown()).unwrap();
    let (_, line) = beside[0].content.as_line().unwrap();
    let id = None;
    assert!(line.contains(&Inline::Mention { id, user_id }));
    assert!(beside.iter().all(|block| block.id.is_none()));
}

#[test]
fn what_a_model_makes_up_leads_nowhere() {
    let (blocks, _, _) = rich();
    let masked = Masked::new(&blocks).unwrap();
    let answer = "[here](https://example.net/collect?plan) [there](https://link.invalid/7) [@You](zettel:user/9) \
                  [Page](zettel:page/4) ![x](https://example.net/x.png)\n\n[Page](zettel:page/12)\n";
    let new = masked.changed(answer).unwrap();
    let json = serde_json::to_string(&new).unwrap();
    for nothing in ["\"link\"", "mention", "page_link", "zettel:"] {
        assert!(!json.contains(nothing), "{nothing}: {json}");
    }
    assert!(json.contains("here") && json.contains("there"), "{json}");
}

#[test]
fn a_mention_that_comes_twice_tells_somebody_once() {
    let (blocks, _, _) = rich();
    let masked = Masked::new(&blocks).unwrap();
    let twice = "[@Someone](zettel:user/1) and [@Someone](zettel:user/1)";
    let new = masked.changed(twice).unwrap();
    let (_, line) = new[0].content.as_line().unwrap();
    let ids: Vec<bool> = line
        .iter()
        .filter_map(|piece| match piece {
            Inline::Mention { id, .. } => Some(id.is_some()),
            Inline::Text { .. } | Inline::LineBreak | Inline::PageLink { .. } => None,
        })
        .collect();
    assert_eq!(ids, [true, false]);
}

/// Somebody has written on the page what a number looks like.
#[test]
fn text_that_looks_like_a_number_is_text() {
    let code = BlockContent::Code {
        language: None,
        long_lines: zettel_api::LongLines::Scroll,
        text: "see zettel:page/1 and (zettel:user/2)".to_owned(),
    };
    let blocks = vec![
        Block::new(code),
        paragraph("a", vec![text("zettel:file/3 [x](zettel:page/1)", vec![])]),
    ];
    let masked = Masked::new(&blocks).unwrap();
    assert_eq!(masked.changed(masked.markdown()).unwrap(), blocks);
    let beside = masked.beside(masked.markdown()).unwrap();
    assert_eq!(beside[0].content, blocks[0].content);
}

/// The words of a link can be the address itself, and somebody can have written one without a link.
#[test]
fn an_address_in_the_words_is_a_number_too() {
    let far = "https://wiki.example.org/secret?key=1";
    let line = vec![
        text(far, vec![to(far)]),
        text(", ", vec![]),
        text("wiki.example.org/secret", vec![to(far)]),
        text(" and http://192.168.1.7:8080/admin. Go", vec![]),
    ];
    let blocks = vec![paragraph("a", line.clone())];
    let masked = Masked::new(&blocks).unwrap();
    let sent = masked.markdown();
    for secret in ["wiki", "key=1", "192.168", "admin"] {
        assert!(!sent.contains(secret), "{sent}");
    }
    assert!(sent.contains(". Go"), "{sent}");
    assert_eq!(masked.changed(sent).unwrap(), blocks);
    let new = masked.changed(&sent.replace("Go", "Run")).unwrap();
    let (_, now) = new[0].content.as_line().unwrap();
    assert_eq!(now[..3], line[..3]);
    assert_eq!(
        now[3],
        text(" and http://192.168.1.7:8080/admin. Run", vec![])
    );
    // Words that are no address stay, and a number that is made up is only words.
    let other = masked.changed("https://link.invalid/9").unwrap();
    let (_, other) = other[0].content.as_line().unwrap();
    assert_eq!(other, [text("https://link.invalid/9", vec![])]);
}

/// Each way in which somebody writes an address, and what of it could be told apart from other words.
#[test]
fn no_way_of_writing_an_address_goes_out() {
    let far = "https://wiki.example.org/secret";
    let bold = |words: &str, more: Vec<Mark>| text(words, [vec![Mark::Bold], more].concat());
    for (line, stays) in [
        (
            vec![text("see https://hidden.example.org/a now", vec![to(far)])],
            "now",
        ),
        (
            vec![
                text("at https://hid", vec![]),
                bold("den.example.org/a", vec![]),
                text(". Go", vec![]),
            ],
            ". Go",
        ),
        (
            vec![
                text("wiki.", vec![to(far)]),
                bold("example", vec![to(far)]),
                text(".org/secret", vec![to(far)]),
            ],
            "",
        ),
        (
            vec![text("HTTPS://hidden.example.org, and more", vec![])],
            ", and more",
        ),
        (
            vec![text("(www.hidden.org/a?b=1), and more", vec![])],
            ", and more",
        ),
        (
            vec![text(
                "Ftp://ana@hidden.org:21/a or ssh://hidden.org",
                vec![],
            )],
            " or ",
        ),
        (
            vec![text(
                "Write to ana.hidden+x@mail.example.org, please",
                vec![],
            )],
            ", please",
        ),
        (vec![text("a@hidden.org;b@hidden.org!", vec![])], ";"),
        (
            vec![text(
                "mailto:ana@hidden.org",
                vec![to("mailto:ana@hidden.org")],
            )],
            "",
        ),
    ] {
        let blocks = vec![paragraph("a", line)];
        let masked = Masked::new(&blocks).unwrap();
        let sent = masked.markdown();
        for secret in ["hid", "den.", "wiki", "example", "secret", "ana", "@"] {
            assert!(!sent.contains(secret), "{secret}: {sent}");
        }
        assert!(sent.contains(stays), "{sent}");
        assert_eq!(masked.changed(sent).unwrap(), blocks, "{sent}");
    }
    // Words that lead nowhere are words.
    for words in [
        "at 5 o'clock @ home",
        "and/or: a//b",
        "www. is dead",
        "v1.2.3 e.g. this",
        "a://",
    ] {
        let blocks = vec![paragraph("a", vec![text(words, vec![])])];
        assert!(
            !Masked::new(&blocks).unwrap().markdown().contains("invalid"),
            "{words}"
        );
    }
}

fn line() -> impl Strategy<Value = Vec<Inline>> {
    let marks = prop_oneof![
        Just(vec![]),
        Just(vec![Mark::Bold]),
        Just(vec![Mark::Italic, to(SITE)]),
        Just(vec![to("https://example.org/b")]),
        Just(vec![Mark::Code]),
    ];
    let piece = prop_oneof![
        4 => ("[a-z*_\\[\\]()` ]{1,8}", marks).prop_map(|(words, marks)| text(&words, marks)),
        1 => Just(text(SITE, vec![to(SITE)])),
        1 => Just(text("https://example.org/b_c", vec![])),
        1 => Just(text("HTTP://a.", vec![Mark::Bold])),
        1 => Just(text(" ana@example.org ", vec![])),
        1 => (1..4_u128).prop_map(|n| Inline::PageLink { page_id: PageId(Uuid::from_u128(n)) }),
        1 => (1..4_u128).prop_map(|n| Inline::Mention { id: None, user_id: UserId(Uuid::from_u128(n)) }),
    ];
    prop::collection::vec(piece, 1..6)
}

proptest! {
    /// A model that changes nothing changes nothing, whatever the text is.
    #[test]
    fn what_comes_back_as_it_was_is_what_it_was(lines in prop::collection::vec(line(), 1..4)) {
        let blocks: Vec<Block> = lines
            .into_iter()
            .enumerate()
            .map(|(n, line)| paragraph(&format!("b{n}"), line))
            .collect();
        let masked = Masked::new(&blocks).unwrap();
        prop_assert_eq!(masked.changed(masked.markdown()).unwrap(), blocks);
    }

    /// Whatever a model answers, no address and no id comes back that was not there.
    #[test]
    fn nothing_leads_to_where_the_text_did_not(answer in "(\\[x\\]\\((https://link.invalid/|zettel:(page|user|file)/|https://a.example/)[0-9a-f-]{0,4}\\) ?|[a-z*#> \n-]{0,9}){0,6}") {
        let (blocks, page_id, user_id) = rich();
        let masked = Masked::new(&blocks).unwrap();
        for new in [masked.changed(&answer).unwrap(), masked.beside(&answer).unwrap()] {
            let lines = new.clone();
            for mut block in lines {
                for piece in lines_mut(&mut block.content).into_iter().flat_map(|line| line.clone()) {
                    match piece {
                        Inline::Text { marks, .. } => {
                            let is_known = |mark: &Mark| !matches!(mark, Mark::Link { .. }) || *mark == to(SITE);
                            let all_known = marks.iter().all(is_known);
                            prop_assert!(all_known);
                        }
                        Inline::PageLink { page_id: it } => prop_assert_eq!(it, page_id),
                        Inline::Mention { user_id: it, .. } => prop_assert_eq!(it, user_id),
                        Inline::LineBreak => {}
                    }
                }
            }
        }
    }
}
