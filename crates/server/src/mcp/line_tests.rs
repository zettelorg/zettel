use std::collections::BTreeMap;

use zettel_api::{DisplayName, EmailAddress, PageTitle, Timestamp};
use zettel_db::approval::{Shift, VersionNaming};

use zettel_db::body::Beginning;
use zettel_doc::blocks::Extent;

use super::*;

const VIEW: Option<AccessLevel> = Some(AccessLevel::View);
const EDIT: Option<AccessLevel> = Some(AccessLevel::Edit);
const FULL: Option<AccessLevel> = Some(AccessLevel::Full);

fn people(people: u32, guests: u32) -> Readers {
    Readers {
        people,
        guests,
        is_public: false,
    }
}

fn plain<T>(name: T) -> Label<T> {
    Label { name, mark: None }
}

fn at(space: &str, titles: &[&str]) -> Place {
    let title = |title: &&str| plain(PageTitle::try_from((*title).to_owned()).unwrap());
    Place {
        space: Some(plain(SpaceName::try_from(space.to_owned()).unwrap())),
        is_cut: false,
        titles: titles.iter().map(title).collect(),
    }
}

fn page(below: u32, hidden: Hidden) -> Thing {
    Thing {
        place: at("Family", &["Recipes"]),
        below,
        hidden,
    }
}

type Levels<'a> = &'a [(Option<AccessLevel>, u32)];

fn to(guests: u32, levels: Levels<'_>) -> Shift {
    Shift {
        who: people(levels.iter().map(|(_, count)| count).sum(), guests),
        to: levels.iter().copied().collect::<BTreeMap<_, _>>(),
    }
}

#[test]
fn a_change_says_who_can_do_what() {
    let nobody = || to(0, &[]);
    for (before, after, more, less, says) in [
        (
            people(4, 0),
            people(4, 0),
            nobody(),
            nobody(),
            "Read by 4 people",
        ),
        (
            people(4, 0),
            people(4, 0),
            to(0, &[(EDIT, 2), (FULL, 1)]),
            nobody(),
            "Read by 4 people. 3 people can do more: 2 edit, 1 full access",
        ),
        (
            people(4, 0),
            people(5, 1),
            to(1, &[(VIEW, 1)]),
            nobody(),
            "Readers: 4 → 5, 1 a guest. 1 person, a guest, can do more: 1 view",
        ),
        (
            people(4, 0),
            people(4, 2),
            to(2, &[(EDIT, 3)]),
            to(0, &[(None, 3), (VIEW, 1)]),
            "Read by 4 people, 2 of them guests. 3 people, 2 of them guests, can do more: 3 edit. \
             4 people can do less: 3 no access, 1 view",
        ),
        (
            people(5, 3),
            people(3, 3),
            nobody(),
            to(0, &[(None, 2)]),
            "Readers: 5 → 3, 3 guests. 2 people can do less: 2 no access",
        ),
    ] {
        let readers = Change {
            before,
            after,
            more,
            less,
        };
        assert_eq!(change(&readers), says);
    }
}

/// Whoever agrees to a change of a page that everybody can read has to know that.
#[test]
fn a_public_link_is_said_beside_the_people() {
    let reads = |people: u32, is_public| Readers {
        people,
        guests: 0,
        is_public,
    };
    for (before, after, says) in [
        (
            reads(3, true),
            reads(3, true),
            "Read by 3 people, and anybody with a public link",
        ),
        (
            reads(3, false),
            reads(5, true),
            "Readers: 3 → 5, and anybody with a public link",
        ),
        (
            reads(3, false),
            reads(3, true),
            "Read by 3 people, and anybody with a public link",
        ),
        (
            reads(3, true),
            reads(3, false),
            "Read by 3 people, and no longer by anybody with a public link",
        ),
        (
            reads(3, true),
            reads(2, false),
            "Readers: 3 → 2, and no longer by anybody with a public link",
        ),
    ] {
        let readers = Change {
            before,
            after,
            more: Shift::default(),
            less: Shift::default(),
        };
        assert_eq!(change(&readers), says);
    }
    let to = at("Family", &["Party"]);
    let readers = reads(3, true);
    let says = "Read by 3 people, and anybody with a public link: Family / Party";
    assert_eq!(line(&Deed::Write { to, readers }), says);
}

#[test]
fn what_goes_along_and_what_stays_is_said() {
    let end = ". Read by 1 person. Page: Family / Recipes";
    for (below, hidden, says) in [
        (0, Hidden::Nothing, ""),
        (3, Hidden::Nothing, ", and 3 below"),
        (
            0,
            Hidden::FromThePerson,
            ", and some below that you cannot see",
        ),
        (
            3,
            Hidden::FromTheProgram,
            ", and 3 below, and some below that this token cannot see",
        ),
    ] {
        let deed = Deed::Trash {
            pages: vec![page(below, hidden)],
            readers: people(1, 0),
        };
        assert_eq!(line(&deed), format!("To the trash{says}{end}"));
    }
    let deed = Deed::Trash {
        pages: vec![
            page(3, Hidden::FromThePerson),
            Thing {
                place: at("Family", &["Taxes ‹2› Diary"]),
                below: 0,
                hidden: Hidden::Nothing,
            },
        ],
        readers: people(2, 0),
    };
    assert_eq!(
        line(&deed),
        "To the trash: 2 pages. Read by 2 people. Pages: ‹1, and 3 below, and some below that you cannot see› \
         Family / Recipes ‹2› Family / Taxes 2 Diary"
    );
    let deed = Deed::DeletePage {
        page: page(12, Hidden::Nothing),
        keeps_some: true,
        readers: people(1, 0),
    };
    let says = "For good, and 12 below; some that you cannot fully access are kept";
    assert_eq!(line(&deed), format!("{says}{end}"));
    let deed = Deed::Copy {
        from: page(2, Hidden::Nothing),
        left_out: 1,
        to: at("Garden", &[]),
        readers: people(3, 1),
    };
    assert_eq!(
        line(&deed),
        "Copy, and 2 below; 1 restricted below it is left out. Read by 3 people, 1 of them a guest. \
         Page: Family / Recipes → Garden"
    );
}

/// Everybody chooses their own name, and somebody else has named every group and page.
#[test]
fn no_name_can_say_something_else() {
    let person = Who::Person {
        name: DisplayName::try_from("Mum (owner, mum@example.org)".to_owned()).unwrap(),
        email: EmailAddress::try_from("gus@example.org".to_owned()).unwrap(),
        role: WorkspaceRole::Guest,
    };
    let said = who(&person);
    assert!(said.ends_with(" (guest, gus@example.org)"), "{said}");
    assert_eq!(said.matches('(').count(), 1, "{said}");
    let name = GroupName::try_from("Family (group of 1 person)".to_owned()).unwrap();
    let made: Timestamp = serde_json::from_value("2026-12-25T15:04:05Z".into()).unwrap();
    let mark = Some(Mark::Twin {
        nth: 2,
        of: 2,
        made,
    });
    let group = Who::Group {
        name: Label { name, mark },
        people: people(9, 2),
    };
    assert_eq!(
        who(&group),
        "Family group of 1 person ‹2 of 2 with this name, made on 2026-12-25 15:04:05› \
         (group of 9 people, 2 of them guests)"
    );
}

#[test]
fn it_is_said_what_somebody_can_do_with_the_pages() {
    for (new, gone, more, less, says) in [
        (0, 0, 0, 0, "open the same as now, and can do the same"),
        (3, 0, 0, 0, "open 3 more"),
        (
            3,
            2,
            5,
            0,
            "open 3 more, and open 2 fewer, and can do more with 5 that they can open now",
        ),
        (0, 0, 0, 1, "can do less with 1 that they can open now"),
    ] {
        let said = pages(Opens {
            new,
            gone,
            more,
            less,
        });
        assert_eq!(
            said,
            format!(". Of the pages that you can see, they {says}")
        );
    }
}

#[test]
fn others_are_said_beside_the_readers() {
    for (readers, says) in [
        (people(0, 0), ""),
        (people(1, 0), ". 1 person reads only something below it"),
        (
            people(1, 1),
            ". 1 person, a guest, reads only something below it",
        ),
        (
            people(3, 1),
            ". 3 people, 1 of them a guest, read only something below it",
        ),
    ] {
        assert_eq!(others(readers), says);
    }
    for (from, from_the_caller, says) in [
        (people(1, 0), true, "you have"),
        (people(1, 1), false, "1 person, a guest, has"),
        (people(3, 0), false, "3 people have"),
        (
            people(3, 1),
            true,
            "3 people, 1 of them a guest, and you are one of them, have",
        ),
    ] {
        let returned = Returned {
            from,
            from_the_caller,
        };
        let begin = ". Their private space is theirs alone again: ";
        let said = format!("{begin}{says} no access to it any more");
        assert_eq!(no_longer_in(returned), said);
    }
}

#[test]
fn a_tag_is_named_with_who_sees_it() {
    let tag = || plain(TagName::try_from("Soup → Family".to_owned()).unwrap());
    let seen_by = people(4, 1);
    let to_delete = |seen, trashed, hidden| Deed::DeleteTag {
        tag: tag(),
        pages: Tagged {
            seen,
            trashed,
            hidden,
        },
    };
    let on = || at("Family", &["Recipes"]);
    // The arrow is ours alone.
    for (deed, says) in [
        (
            Deed::Name {
                of: Named::NewTag,
                seen_by,
            },
            "New tag. The name is seen by 4 people, 1 of them a guest",
        ),
        (
            Deed::RenameTag {
                tag: tag(),
                seen_by,
            },
            "Rename a tag. The name is seen by 4 people, 1 of them a guest. Now: Soup Family",
        ),
        (
            Deed::ColorTag {
                tag: tag(),
                seen_by,
            },
            "Change the color of a tag. It is seen by 4 people, 1 of them a guest: Soup Family",
        ),
        (
            to_delete(3, 0, Hidden::Nothing),
            "For good: a tag, which goes off 3 of the pages that you can see: Soup Family",
        ),
        (
            to_delete(3, 1, Hidden::Nothing),
            "For good: a tag, which goes off 3 of the pages that you can see, 1 of them in the trash: \
             Soup Family",
        ),
        (
            to_delete(0, 0, Hidden::FromThePerson),
            "For good: a tag, which goes off 0 of the pages that you can see, and some that you cannot \
             see: Soup Family",
        ),
        (
            Deed::TagPage {
                tag: tag(),
                to: on(),
                readers: people(4, 0),
            },
            "Put a tag on a page. Read by 4 people: Soup Family → Family / Recipes",
        ),
        (
            Deed::UntagPage {
                tag: tag(),
                from: on(),
                readers: people(1, 0),
            },
            "Take a tag off a page. Read by 1 person: Soup Family → Family / Recipes",
        ),
    ] {
        assert_eq!(line(&deed), says);
    }
}

#[test]
fn a_change_of_the_text_says_how_much_of_it_goes() {
    let extent = |changed, moved, gone, new, letters_gone| Extent {
        blocks: 120,
        changed,
        moved,
        gone,
        new,
        letters_gone,
        ..Extent::default()
    };
    for (extent, says) in [
        (
            extent(1, 0, 0, 0, 7),
            "Change the text of a page of 120 blocks: 1 changed, and 7 characters are gone",
        ),
        (
            extent(2, 1, 10, 3, 1),
            "Change the text of a page of 120 blocks: 2 changed, 10 removed, 1 moved, 3 added, \
             and 1 character is gone",
        ),
        (
            extent(0, 0, 0, 3, 0),
            "Change the text of a page of 120 blocks: 3 added",
        ),
        (
            extent(0, 0, 0, 0, 0),
            "Change nothing in the text of a page of 120 blocks",
        ),
        (
            Extent {
                blocks: 1,
                ..extent(0, 0, 1, 0, 5)
            },
            "Change the text of a page of 1 block: 1 removed, and 5 characters are gone",
        ),
        // The words are the same in both, and somebody has to know all the same.
        (
            Extent {
                comments_gone: 2,
                ..extent(1, 0, 0, 0, 0)
            },
            "Change the text of a page of 120 blocks: 1 changed, and 2 comments are gone",
        ),
        (
            Extent {
                led_elsewhere: 1,
                ..extent(1, 0, 0, 0, 1)
            },
            "Change the text of a page of 120 blocks: 1 changed, and 1 character is gone, \
             and 1 block has a link that leads elsewhere",
        ),
        (
            Extent {
                things_gone: 30,
                links_new: 1,
                others_named: 2,
                files_exchanged: 1,
                formatted: 3,
                ..extent(5, 0, 0, 0, 0)
            },
            "Change the text of a page of 120 blocks: 5 changed, and 30 mentions, links or files are gone, \
             and 1 link is added, and 2 blocks name other people, and 1 block has another picture or file, \
             and 3 blocks are formatted differently",
        ),
    ] {
        let page = at("Family", &["Recipes", "Soup"]);
        let readers = people(5, 1);
        let deed = Deed::Rewrite {
            page,
            extent,
            readers,
        };
        let who = "Read by 5 people, 1 of them a guest. Page: Family / Recipes / Soup";
        assert_eq!(line(&deed), format!("{says}. {who}"));
    }
}

#[test]
fn a_page_that_begins_again_says_with_what() {
    let since: Timestamp = serde_json::from_value("2026-12-25T15:04:05.5Z".into()).unwrap();
    for (with, says) in [
        (
            Beginning::Empty,
            "Begin a damaged page again without any text",
        ),
        (
            Beginning::AsItWas(since),
            "Begin a damaged page again with its text of 2026-12-25 15:04:05",
        ),
    ] {
        let page = at("Family", &["Soup"]);
        let readers = people(1, 0);
        let deed = Deed::Recover {
            page,
            with,
            readers,
        };
        let expected = format!("{says}. Read by 1 person. Page: Family / Soup");
        assert_eq!(line(&deed), expected);
    }
}

#[test]
fn a_restore_says_from_when_the_text_is_and_what_becomes_of_the_page() {
    let since: Timestamp = serde_json::from_str("\"2026-12-25T15:04:05Z\"").unwrap();
    let extent = Extent {
        blocks: 12,
        gone: 2,
        letters_gone: 30,
        ..Extent::default()
    };
    let restore = Deed::RestoreText {
        page: at("Family", &["Recipes"]),
        from: since,
        extent,
        readers: people(4, 1),
    };
    assert_eq!(
        line(&restore),
        "Put the text of 2026-12-25 15:04:05 back. Change the text of a page of 12 blocks: 2 removed, \
         and 30 characters are gone. Read by 4 people, 1 of them a guest. Page: Family / Recipes"
    );
    for (naming, says) in [
        (
            VersionNaming::Given,
            "Name the version of a page of 2026-12-25 15:04:05. The name is seen by 2 people. \
             Page: Family / Recipes",
        ),
        (
            VersionNaming::TakenAway,
            "Take the name off the version of a page of 2026-12-25 15:04:05, which can be deleted then. \
             The name is seen by 2 people. Page: Family / Recipes",
        ),
    ] {
        let name = Deed::NameVersion {
            page: at("Family", &["Recipes"]),
            at: since,
            name: naming,
            seen_by: people(2, 0),
        };
        assert_eq!(line(&name), says);
    }
}
