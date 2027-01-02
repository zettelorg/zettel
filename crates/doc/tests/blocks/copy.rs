//! What stands on the copy of a page.

use proptest::prelude::*;
use uuid::Uuid;
use zettel_api::{FileId, ImageAlign, LinkHref, Mark, PageId};
use zettel_doc::blocks::{Copies, copy_of, links, read, view_in, write};
use zettel_doc::engine::{Element, Node, TextRun, Tree};

use crate::generate::any_page;
use crate::support::{VIEW, block, commented, file_id, marked, page_id, text_block, tree, view_id};

/// The copy of a page is called like this.
fn page_copy(page: PageId) -> PageId {
    PageId(copy_of_id(page.0))
}

fn copy_of_id(id: Uuid) -> Uuid {
    Uuid::from_u128(id.as_u128() ^ 1)
}

fn everything_on(page: &Tree) -> Copies {
    let named = links(&read(page));
    Copies {
        pages: named.pages.iter().map(|it| (*it, page_copy(*it))).collect(),
        files: (named.files.iter())
            .map(|it| (*it, FileId(copy_of_id(it.0))))
            .collect(),
    }
}

#[test]
fn links_between_copied_pages_lead_to_the_copies() {
    let link = |href| marked("there", &[Mark::Link { href }]);
    let line = zettel_api::BlockContent::Paragraph {
        text: vec![
            link(LinkHref::page(page_id())),
            zettel_api::Inline::PageLink { page_id: page_id() },
            link(LinkHref::file(file_id())),
            link(LinkHref::parse("https://example.org").unwrap()),
        ],
    };
    let image = zettel_api::BlockContent::Image {
        file_id: Some(file_id()),
        alt: "A cat".to_owned(),
        width: None,
        align: ImageAlign::default(),
    };
    let page_link = zettel_api::BlockContent::PageLink { page_id: page_id() };
    let rows = zettel_api::BlockContent::Database {
        page_id: page_id(),
        view_id: Some(view_id()),
    };
    let blocks = [line, image, page_link, rows].map(|content| block("b", 0, content));
    let original = tree(write(&blocks).unwrap());
    // Whatever was not copied is where it was.
    assert_eq!(copy_of(&original, &Copies::default()), original);

    let copies = everything_on(&original);
    let copy = read(&copy_of(&original, &copies));
    let named = links(&copy);
    assert_eq!(
        named.pages.into_iter().collect::<Vec<_>>(),
        [page_copy(page_id())]
    );
    let file = FileId(copy_of_id(file_id().0));
    assert_eq!(named.files.into_iter().collect::<Vec<_>>(), [file]);
    let json = serde_json::to_string(&copy).unwrap();
    assert!(json.contains("https://example.org"));
    assert!(!json.contains(&page_id().0.to_string()), "{json}");
    assert!(!json.contains(&file_id().0.to_string()), "{json}");
    // The copy of the database calls its views so as well.
    let view = view_in(page_copy(page_id()), view_id());
    assert!(json.contains(&view.0.to_string()), "{json}");
    assert!(!json.contains(VIEW), "{json}");
}

#[test]
fn a_view_is_called_the_same_by_whoever_asks_and_another_thing_in_each_database() {
    let here = view_in(page_id(), view_id());
    assert_eq!(here, view_in(page_id(), view_id()));
    assert_ne!(here, view_in(page_copy(page_id()), view_id()));
    assert_ne!(here, view_id());
    // It is stored, and a later version has to find it.
    assert_eq!(here.0.to_string(), "f8934cbc-1699-836c-92df-0604a5997565");
}

#[test]
fn comments_stay_behind_and_what_nobody_knows_comes_along() {
    let unknown = Element::new("fromTheFuture").with_child(TextRun::new("inside"));
    let line = Element::new("textBlock").with_child(Node::Text(vec![
        TextRun::new("a "),
        commented("word", "t1"),
    ]));
    let original = tree(vec![line.into(), unknown.clone().into()]);
    let copy = copy_of(&original, &Copies::default());
    let runs = Node::Text(vec![TextRun::new("a "), TextRun::new("word")]);
    let without = Element::new("textBlock").with_child(runs);
    assert_eq!(copy, tree(vec![without.into(), unknown.into()]));
    let plain = tree(vec![text_block("same").into()]);
    assert_eq!(copy_of(&plain, &Copies::default()), plain);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    /// The other ids are put into the original by hand, wherever they stand.
    #[test]
    fn nothing_else_changes(nodes in any_page()) {
        let original = tree(nodes);
        let copies = everything_on(&original);
        let copy = read(&copy_of(&original, &copies));
        let mut expected = serde_json::to_string(&read(&copy_of(&original, &Copies::default()))).unwrap();
        for (page, copy) in &copies.pages {
            expected = expected.replace(&page.0.to_string(), &copy.0.to_string());
        }
        // The page that the blocks of any page show rows of is this one alone.
        let view = view_in(page_copy(page_id()), view_id());
        expected = expected.replace(VIEW, &view.0.to_string());
        for (file, copy) in &copies.files {
            expected = expected.replace(&file.0.to_string(), &copy.0.to_string());
        }
        let expected: Vec<zettel_api::Block> = serde_json::from_str(&expected).unwrap();
        prop_assert_eq!(copy, expected);
    }
}
