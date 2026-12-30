use serde_json::{Value, json};

use super::*;
use crate::Placement;
use crate::{NewPlace, ParentRef};

fn ids(count: usize) -> Vec<PageId> {
    std::iter::repeat_with(PageId::generate)
        .take(count)
        .collect()
}

fn field<T: std::fmt::Debug>(read: Result<T, WrongField>) -> &'static str {
    read.unwrap_err().field
}

#[test]
fn one_to_a_hundred_pages_are_named_and_each_counts_once() {
    for (count, is_fine) in [(0, false), (1, true), (100, true), (101, false)] {
        let page_ids = ids(count);
        for body in [
            serde_json::from_value::<TrashPages>(json!({ "page_ids": page_ids })).is_ok(),
            serde_json::from_value::<MovePages>(json!({ "page_ids": page_ids })).is_ok(),
            serde_json::from_value::<TagPages>(json!({ "page_ids": page_ids })).is_ok(),
            SeveralPages::try_from(page_ids).is_ok(),
        ] {
            assert_eq!(body, is_fine, "{count}");
        }
    }
    let [a, b, c] = [(); 3].map(|()| PageId::generate());
    let pages = SeveralPages::try_from(vec![b, a, b, c, a]).unwrap();
    assert_eq!(pages.as_slice(), [b, a, c]);
    assert_eq!(pages.only(), None);
    let twice = SeveralPages::try_from(vec![a, a]).unwrap();
    assert_eq!(twice.only(), Some(a));
    assert_eq!(twice, SeveralPages::from(a));
}

/// The numbers are in a message too, which is fixed text.
#[test]
fn the_message_says_how_many() {
    let wrong = SeveralPages::try_from(Vec::new()).unwrap_err();
    assert!(wrong.message.contains(&SeveralPages::MAX.to_string()));
}

#[test]
fn a_place_of_several_pages_is_read_like_that_of_one() {
    let (page_ids, there) = (ids(2), PageId::generate());
    let read = |place: Value| {
        let mut body = place;
        body["page_ids"] = json!(page_ids);
        serde_json::from_value::<MovePages>(body).unwrap()
    };
    let to = PagesMove::try_from(read(json!({ "parent_page_id": there }))).unwrap();
    assert_eq!(to.pages().as_slice(), page_ids);
    let parent = ParentRef::Page { page_id: there };
    assert_eq!(to.to().place, NewPlace::last_in(parent));
    assert_eq!(to.to().access_change, AccessChangeConsent::Accept);
    assert_eq!(PagesMove::try_from(MovePages::from(to.clone())), Ok(to));

    // Without a place nothing moves, and what leaves the trash goes back.
    assert_eq!(
        field(PagesMove::try_from(read(json!({})))),
        "parent_page_id"
    );
    let back = PagesRestore::try_from(read(json!({}))).unwrap();
    assert_eq!(*back.to(), PageRestore::Original);
    assert_eq!(
        PagesRestore::try_from(MovePages::from(back.clone())),
        Ok(back)
    );
    let two = json!({ "parent_page_id": there, "space_id": SpaceId::generate() });
    assert_eq!(field(PagesRestore::try_from(read(two))), "space_id");
}

/// One that goes away is no place for the others.
#[test]
fn no_page_goes_beside_one_that_moves_with_it() {
    let page_ids = ids(2);
    for name in ["before_page_id", "after_page_id"] {
        let body = json!({ "page_ids": page_ids, name: page_ids[1] });
        let body: MovePages = serde_json::from_value(body).unwrap();
        assert_eq!(field(PagesMove::try_from(body.clone())), name);
        assert_eq!(field(PagesRestore::try_from(body)), name);
    }
}

/// Whoever wants pages back sends what they were told, as it is.
#[test]
fn what_an_answer_says_about_before_is_a_request() {
    let (parent, beside) = (PageId::generate(), PageId::generate());
    let space_id = SpaceId::generate();
    let top = ParentRef::Space { space_id };
    let within = ParentRef::Page { page_id: parent };
    let after = NewPlace::NextTo {
        page_id: beside,
        side: crate::Side::After,
        within: Some(within),
    };
    for (parent, stood_after, place) in [
        (top, None, NewPlace::first_in(top)),
        (within, Some(beside), after),
    ] {
        let pages = ids(2);
        let old = OldPlace {
            parent,
            after: stood_after,
        };
        let was = serde_json::to_value(PagesWere::new(pages.clone(), old)).unwrap();
        let read: MovePages = serde_json::from_value(was).unwrap();
        let read = PagesMove::try_from(read).unwrap();
        assert_eq!(read.pages().as_slice(), pages);
        assert_eq!(read.to().place, place);
    }
}

/// A hundred pages that went to one place name it once.
#[test]
fn a_place_is_said_once_for_all_pages_in_it() {
    let space_id = Some(SpaceId::generate());
    let parent_id = PageId::generate();
    let node = |place: PlaceNow| PageNode {
        id: PageId::generate(),
        title: PageTitle::try_from("Soup".to_owned()).unwrap(),
        kind: crate::PageKind::Page,
        parent_page_id: place.parent_page_id(),
        space_id: place.space_id(),
        in_space_id: place.in_space_id(),
        detached: place.is_detached(),
        sort_key: None,
        other_names: Vec::new(),
        icon: None,
        level: crate::AccessLevel::Edit,
        updated_at: time::OffsetDateTime::UNIX_EPOCH.into(),
        edited_by: None,
        is_public: false,
    };
    let nodes = [
        Placement::Child { parent_id },
        Placement::Root,
        Placement::Child { parent_id },
        Placement::Detached,
    ]
    .map(|placement| node(PlaceNow::new(placement, space_id)));
    let ids = nodes.clone().map(|node| node.id);
    let now = MovedPages::new(nodes.to_vec(), Vec::new(), Vec::new(), Vec::new()).now;
    let told: Vec<_> = now
        .iter()
        .map(|it| {
            let pages: Vec<_> = it.pages.iter().map(|page| page.id).collect();
            assert_eq!(it.in_space_id, space_id);
            (it.parent_page_id, it.space_id, it.detached, pages)
        })
        .collect();
    let expected = [
        (Some(parent_id), None, false, vec![ids[0], ids[2]]),
        (None, space_id, false, vec![ids[1]]),
        (None, None, true, vec![ids[3]]),
    ];
    assert_eq!(told, expected);
}

#[test]
fn a_change_of_tags_names_one_at_least() {
    let page_ids = ids(1);
    let read = |add: Value, remove: Value| {
        let body = json!({ "page_ids": page_ids, "add": add, "remove": remove });
        serde_json::from_value::<TagPages>(body)
    };
    for (add, remove, is_fine) in [
        (json!(["Garden"]), json!(null), true),
        (json!(null), json!(["Garden"]), true),
        (json!(null), json!([]), false),
    ] {
        let read = PagesTagging::try_from(read(add, remove).unwrap());
        assert_eq!(read.is_ok(), is_fine, "{read:?}");
        if let Err(wrong) = read {
            assert_eq!(wrong.field, "add");
        }
    }
    let many = json!(vec!["Garden"; crate::MOST_TAGS_ON_A_PAGE + 1]);
    assert!(read(many, json!(null)).is_err());
    assert!(read(json!([" "]), json!(null)).is_err());
}
