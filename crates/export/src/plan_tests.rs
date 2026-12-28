use proptest::prelude::*;
use uuid::Uuid;
use zettel_api::{ExportFormat, FileName, PageId, PageTitle, Position, SpaceId, SpaceName};

use super::*;
use crate::names::MAX_PATH;

fn page(number: u128) -> PageId {
    PageId(Uuid::from_u128(number))
}

fn space(number: u128) -> SpaceId {
    SpaceId(Uuid::from_u128(number))
}

/// A page: its number, its space, the page above, its position and its title.
type Row = (
    u128,
    Option<u128>,
    Option<u128>,
    Option<&'static str>,
    &'static str,
);

fn leaves(rows: &[Row]) -> Vec<Leaf> {
    let leaf = |(id, in_space, above, position, title): &Row| Leaf {
        id: page(*id),
        space: in_space.map(space),
        above: above.map(page),
        position: position.map(|it| Position::try_from(it.to_owned()).unwrap()),
        title: PageTitle::try_from((*title).to_owned()).unwrap(),
    };
    rows.iter().map(leaf).collect()
}

fn spaces(names: &[(u128, &str)]) -> Vec<(SpaceId, SpaceName)> {
    let name = |name: &str| SpaceName::try_from(name.to_owned()).unwrap();
    names
        .iter()
        .map(|(id, it)| (space(*id), name(it)))
        .collect()
}

/// A workspace as one reader has it: two spaces, a page shared from a third, and a page below one that they
/// may not see.
const TREE: [Row; 10] = [
    (1, Some(1), None, Some("a1"), "Trip"),
    (2, Some(1), Some(1), Some("a2"), "Packing list"),
    (3, Some(1), Some(1), Some("a1"), "Route"),
    (4, Some(1), Some(3), Some("a1"), "Day 1"),
    (5, Some(1), None, Some("a0"), "trip"),
    (6, Some(2), None, Some("a1"), "Plan"),
    // Below a page that is hidden: at the top of its space, after those whose place is known.
    (7, Some(1), None, None, "Loose"),
    // In a space that the reader cannot open.
    (8, None, None, None, "Shared"),
    (9, None, Some(8), None, "Below shared"),
    (10, Some(2), None, Some("a2"), "zettel"),
];

fn paths(plan: &Plan) -> Vec<String> {
    let places = (0..plan.len()).filter_map(|number| plan.at(number));
    let paths = places.filter_map(|(place, _)| plan.path(place));
    paths.map(|path| path.as_str().to_owned()).collect()
}

#[test]
fn a_workspace_has_a_folder_for_each_space() {
    let spaces = spaces(&[(2, "Work"), (1, "General"), (3, "Empty")]);
    let plan = Plan::new(
        Exported::Workspace,
        ExportFormat::Markdown,
        &spaces,
        leaves(&TREE),
    );
    assert_eq!(
        paths(&plan),
        [
            "Work/Plan.md",
            "Work/zettel.md",
            "General/trip.md",
            "General/Trip 2.md",
            "General/Trip 2/Route.md",
            "General/Trip 2/Route/Day 1.md",
            "General/Trip 2/Packing list.md",
            "General/Loose.md",
            "Shared with me/Shared.md",
            "Shared with me/Shared/Below shared.md",
        ]
    );
    assert_eq!(plan.len(), 10);
    assert_eq!(
        plan.space_folder(space(1)).map(Name::as_str),
        Some("General")
    );
    assert_eq!(plan.space_folder(space(3)), None);
    let trip = plan.place(page(1)).unwrap();
    assert_eq!(plan.id(trip), Some(page(1)));
    assert_eq!(plan.title(trip), "Trip");
    assert_eq!(plan.depth(trip), 1);
    assert_eq!(plan.top_folder(trip).map(Name::as_str), Some("General"));
    let below: Vec<_> = plan.below(trip).map(|place| plan.title(place)).collect();
    assert_eq!(below, ["Route", "Packing list"]);
    let day = plan.place(page(4)).unwrap();
    assert_eq!(plan.depth(day), 3);
    assert_eq!(plan.below(day).count(), 0);
    assert_eq!(plan.place(page(99)), None);
}

#[test]
fn a_space_named_like_something_of_the_archive_gets_another_name() {
    let spaces = spaces(&[(1, "Zettel"), (2, "shared with me"), (3, "index.html")]);
    let rows: [Row; 4] = [
        (1, Some(1), None, Some("a1"), "A"),
        (2, Some(2), None, Some("a1"), "B"),
        (3, Some(3), None, Some("a1"), "C"),
        (4, None, None, None, "D"),
    ];
    let plan = Plan::new(
        Exported::Workspace,
        ExportFormat::Html,
        &spaces,
        leaves(&rows),
    );
    let expected = [
        "Zettel 2/A.html",
        "shared with me/B.html",
        "index.html 2/C.html",
        "Shared with me 2/D.html",
    ];
    assert_eq!(paths(&plan), expected);
}

#[test]
fn a_space_is_exported_without_a_folder_around_it() {
    let exported = Exported::Space { space_id: space(2) };
    let plan = Plan::new(
        exported,
        ExportFormat::Markdown,
        &spaces(&[(2, "Work")]),
        leaves(&TREE),
    );
    // What the archive has for itself is taken at the top.
    assert_eq!(paths(&plan), ["Plan.md", "zettel 2.md"]);
    let plan_page = plan.place(page(6)).unwrap();
    assert_eq!(plan.depth(plan_page), 0);
    assert_eq!(plan.top_folder(plan_page), None);
    assert_eq!(plan.place(page(1)), None);
}

#[test]
fn a_page_is_exported_with_what_is_below_it_for_the_reader() {
    let exported = Exported::Page { page_id: page(1) };
    let plan = Plan::new(exported, ExportFormat::Html, &[], leaves(&TREE));
    let expected = [
        "Trip.html",
        "Trip/Route.html",
        "Trip/Route/Day 1.html",
        "Trip/Packing list.html",
    ];
    assert_eq!(paths(&plan), expected);
    let nothing = Exported::Page { page_id: page(99) };
    let plan = Plan::new(nothing, ExportFormat::Html, &[], leaves(&TREE));
    assert!(plan.is_empty());
}

#[test]
fn files_are_apart_from_the_pages_and_links_are_relative() {
    let exported = Exported::Workspace;
    let spaces = spaces(&[(1, "General"), (2, "Work")]);
    let mut rows = TREE.to_vec();
    rows.push((11, Some(1), Some(1), Some("a3"), "_files"));
    let plan = Plan::new(exported, ExportFormat::Markdown, &spaces, leaves(&rows));
    let trip = plan.place(page(1)).unwrap();
    let names = [
        "route.md",
        "Route",
        "map.png",
        "MAP.png",
        "../../up.txt",
        "Route.html",
        "drawing.SVG",
    ];
    let names = names.map(|name| FileName::try_from(name.to_owned()).unwrap());
    let files = plan.files(trip, &names.each_ref());
    let found: Vec<_> = files
        .iter()
        .map(|file| (file.path.as_str(), file.ending))
        .collect();
    // No file has the name of a page below, since none is where they are, and none is a page for a browser.
    let expected = [
        ("General/Trip 2/_files/route.md", Ending::Own),
        ("General/Trip 2/_files/Route", Ending::Own),
        ("General/Trip 2/_files/map.png", Ending::Own),
        ("General/Trip 2/_files/MAP 2.png", Ending::Own),
        ("General/Trip 2/_files/_.._up.txt", Ending::Own),
        ("General/Trip 2/_files/Route.html.txt", Ending::Inert),
        ("General/Trip 2/_files/drawing.SVG.txt", Ending::Inert),
    ];
    assert_eq!(found, expected);

    let link = |from: u128, to: &EntryPath| {
        let from = plan.place(page(from)).unwrap();
        plan.link(from, to).as_str().to_owned()
    };
    let path = |of: u128| plan.path(plan.place(page(of)).unwrap()).unwrap();
    // A page that is called as the folder of the files is called something else.
    assert_eq!(path(11).as_str(), "General/Trip 2/_files 2.md");
    assert_eq!(link(1, &files[2].path), "Trip%202/_files/map.png");
    assert_eq!(link(1, &path(3)), "Trip%202/Route.md");
    assert_eq!(link(4, &path(1)), "../../Trip%202.md");
    assert_eq!(link(4, &path(6)), "../../../Work/Plan.md");
    assert_eq!(link(4, &path(2)), "../Packing%20list.md");
    assert_eq!(link(6, &EntryPath::index()), "../index.html");
}

/// How long a path is, as Windows counts.
fn units(path: &str) -> usize {
    path.encode_utf16().count()
}

/// A page below a page below a page, 340 times, each with a title of 198 bytes: more than a path of a ZIP can
/// have, and far more than any system takes.
#[test]
fn a_tree_that_is_deeper_than_a_path_is_long_goes_on_at_the_top() {
    let title = "語".repeat(66);
    let chain = |levels: u128| -> Vec<Leaf> {
        let leaf = |number: u128| Leaf {
            id: page(number),
            space: Some(space(1)),
            above: (number > 1).then(|| page(number - 1)),
            position: None,
            title: PageTitle::try_from(title.clone()).unwrap(),
        };
        (1..=levels).map(leaf).collect()
    };
    let spaces = spaces(&[(1, "General")]);
    let plan = Plan::new(Exported::Workspace, ExportFormat::Html, &spaces, chain(340));
    assert_eq!(plan.len(), 340);
    let all = paths(&plan);
    let longest = all.iter().map(|path| units(path)).max().unwrap();
    assert!(longest <= MAX_PATH, "{longest}");
    // The first is where it belongs, with its whole title, and the second below it with what there is room for.
    assert_eq!(all[0], format!("General/{title}.html"));
    let second = format!("General/{title}/{}.html", "語".repeat(66));
    assert_eq!(all[1], second);
    let third = format!("Further down/{title}.html");
    assert_eq!(all[2], third, "no room for a name below the second");
    assert_eq!(all[3], format!("Further down/{title}/{title}.html"));
    assert_eq!(all[4], format!("Further down/{title} 2.html"));
    // Each is still below the page above it: the tree and what the plan says of it do not know of the folder.
    let last = plan.place(page(340)).unwrap();
    assert_eq!(plan.depth(last), 340);
    assert_eq!(plan.top_folder(last).map(Name::as_str), Some("General"));
    let third = plan.place(page(3)).unwrap();
    let below: Vec<_> = plan
        .below(third)
        .filter_map(|below| plan.id(below))
        .collect();
    assert_eq!(below, [page(4)]);
    // A link from the page above leads there, and one back.
    let second = plan.place(page(2)).unwrap();
    let down = plan.link(second, &plan.path(third).unwrap());
    assert!(
        down.as_str().starts_with("../../Further%20down/"),
        "{down:?}"
    );
    let up = plan.link(third, &plan.path(second).unwrap());
    assert!(up.as_str().starts_with("../General/"), "{up:?}");
    // The same tree gives the same paths, and a tree that goes on gives the same paths for what was there.
    assert_eq!(
        paths(&Plan::new(
            Exported::Workspace,
            ExportFormat::Html,
            &spaces,
            chain(340)
        )),
        all
    );
    let longer = paths(&Plan::new(
        Exported::Workspace,
        ExportFormat::Html,
        &spaces,
        chain(350),
    ));
    assert_eq!(longer[..340], all[..]);
    // A space that is called "Further down" has another folder than the pages that are too far down.
    let named = spaces_named("Further down");
    let plan = Plan::new(Exported::Workspace, ExportFormat::Html, &named, chain(4));
    assert_eq!(paths(&plan)[0], format!("Further down 2/{title}.html"));
    assert_eq!(paths(&plan)[2], format!("Further down/{title}.html"));
}

/// The folder of a page's files is called as no page and as no space, wherever that is: at the top of the
/// archive, in the folder of a space, below a page, and in the folder for what is too far down.
#[test]
fn nothing_is_called_as_the_folder_of_files() {
    // A title of 80 characters, which is 240 bytes.
    let deep = concat!(
        "語語語語語語語語語語",
        "語語語語語語語語語語",
        "語語語語語語語語語語",
        "語語語語語語語語語語",
        "語語語語語語語語語語",
        "語語語語語語語語語語",
        "語語語語語語語語語語",
        "語語語語語語語語語語",
    );
    let rows: [Row; 9] = [
        (1, Some(1), None, Some("a1"), "_files"),
        (2, Some(1), Some(1), Some("a1"), "_FILES"),
        (3, Some(2), None, Some("a1"), "_Files"),
        (4, None, None, None, "_files"),
        // Two pages with titles so long that what is below them has no room where it belongs.
        (5, Some(2), None, Some("a2"), deep),
        (6, Some(2), Some(5), Some("a1"), deep),
        (7, Some(2), Some(6), Some("a1"), deep),
        (8, Some(2), Some(6), Some("a2"), "_files"),
        (9, Some(2), Some(6), Some("a3"), "_FILES"),
    ];
    let spaces = spaces(&[(1, "_files"), (2, "_FILES")]);
    let exports = [
        Exported::Workspace,
        Exported::Space { space_id: space(1) },
        Exported::Space { space_id: space(2) },
        Exported::Page { page_id: page(1) },
    ];
    let mut lifted = 0;
    for (exported, format) in exports.into_iter().zip(
        [ExportFormat::Markdown, ExportFormat::Html]
            .into_iter()
            .cycle(),
    ) {
        let plan = Plan::new(exported, format, &spaces, leaves(&rows));
        assert!(!plan.is_empty());
        for path in paths(&plan) {
            let page = path.strip_suffix(format.ending()).unwrap();
            let named = page
                .split('/')
                .find(|part| part.eq_ignore_ascii_case(names::FILES));
            assert_eq!(named, None, "{path}");
            lifted += usize::from(path == format!("Further down/_FILES 3{}", format.ending()));
        }
    }
    // The folder at the top has such a page too, and there it is not called so either.
    assert!(lifted > 0);
    let plan = Plan::new(
        Exported::Workspace,
        ExportFormat::Markdown,
        &spaces,
        leaves(&rows),
    );
    let found = paths(&plan);
    for expected in [
        "_files 2/_files 2.md",
        "_files 2/_files 2/_FILES 2.md",
        "_FILES 3/_Files 2.md",
        "Shared with me/_files 2.md",
    ] {
        assert!(
            found.iter().any(|path| path == expected),
            "{expected} is not in {found:?}"
        );
    }
}

fn spaces_named(name: &str) -> Vec<(SpaceId, SpaceName)> {
    vec![(space(1), SpaceName::try_from(name.to_owned()).unwrap())]
}

/// What a title can be to make a path long or to be taken for another.
fn any_title() -> impl Strategy<Value = PageTitle> {
    let text = prop_oneof![
        "[語話]{40,90}",
        "[😀🎂]{20,60}",
        "[a-c]{1,3}",
        "(Plan|plan|PLAN|straße|STRASSE|ﬁle|file|_files|Further down|zettel|index|CON|x\\.html)",
        "\\PC{0,120}",
    ];
    text.prop_filter_map("not a title", |text| PageTitle::try_from(text).ok())
}

/// What is above a page: the page before it, which makes the tree deep, any page before it, or nothing.
#[derive(Debug, Clone, Copy)]
enum Parent {
    Last,
    Any(prop::sample::Index),
    None,
}

fn any_parent() -> impl Strategy<Value = Parent> {
    prop_oneof![
        6 => Just(Parent::Last),
        3 => any::<prop::sample::Index>().prop_map(Parent::Any),
        1 => Just(Parent::None),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// Whatever the tree is, every path of the archive is one that every system takes, and no two of them are
    /// one for a system without case.
    #[test]
    fn every_path_of_any_tree_is_short_and_alone(
        rows in prop::collection::vec((any_parent(), any_title(), any::<bool>()), 1..90),
        long_space in "[語a]{1,80}",
        format in prop::sample::select(vec![ExportFormat::Markdown, ExportFormat::Html]),
        what in 0..3_u8,
    ) {
        let spaces = [(space(1), spaces_named(&long_space)[0].1.clone()), spaces(&[(2, "General")])[0].clone()];
        let mut leaves: Vec<Leaf> = Vec::new();
        for (number, (parent, title, is_shared)) in (1_u128..).zip(&rows) {
            let above = match parent {
                Parent::Last => leaves.last(),
                Parent::Any(index) => (!leaves.is_empty()).then(|| index.get(&leaves)),
                Parent::None => None,
            };
            let own = if *is_shared { None } else { Some(space(1 + number % 2)) };
            leaves.push(Leaf {
                id: page(number),
                space: above.map_or(own, |above| above.space),
                above: above.map(|above| above.id),
                position: None,
                title: title.clone(),
            });
        }
        let exported = match what {
            0 => Exported::Workspace,
            1 => Exported::Space { space_id: space(1) },
            _ => Exported::Page { page_id: page(1) },
        };
        let plan = Plan::new(exported, format, &spaces, leaves.clone());
        let names = ["a.png", "A.PNG", "x.html", "_files", "index.html"].map(str::to_owned);
        let long = format!("{}.sqlite3.svg", "語".repeat(80));
        let names: Vec<FileName> = names.into_iter().chain([long]).map(|name| FileName::try_from(name).unwrap()).collect();
        let names: Vec<&FileName> = names.iter().collect();
        let ours = [EntryPath::manifest(), EntryPath::index(), EntryPath::left_out()];
        let mut all: Vec<String> = ours.iter().map(|path| path.as_str().to_owned()).collect();
        for (place, id) in (0..plan.len()).filter_map(|number| plan.at(number)) {
            let path = plan.path(place).unwrap();
            // The page, the folder that has its name, and the files in it.
            all.push(path.as_str().to_owned());
            all.push(path.as_str().strip_suffix(format.ending()).unwrap().to_owned());
            all.extend(plan.files(place, &names).iter().map(|file| file.path.as_str().to_owned()));
            all.push(EntryPath::record(id).as_str().to_owned());
        }
        let mut seen = std::collections::BTreeSet::new();
        for path in &all {
            prop_assert!(units(path) <= MAX_PATH, "{} units: {path}", units(path));
            prop_assert!(path.len() <= 3 * MAX_PATH, "{} bytes: {path}", path.len());
            let alike = zettel_text::FoldedName::of(&path.to_uppercase());
            prop_assert!(seen.insert(alike), "{path} twice");
        }
        // Nothing is left out for being deep.
        let wanted = match exported {
            Exported::Workspace => leaves.len(),
            Exported::Space { space_id } => leaves.iter().filter(|leaf| leaf.space == Some(space_id)).count(),
            Exported::Page { .. } => plan.len(),
        };
        prop_assert_eq!(plan.len(), wanted);
    }
}

#[test]
fn the_weight_grows_with_the_pages_and_their_titles() {
    let rows: Vec<Row> = (1..=1000)
        .map(|id| (id, Some(1), None, None, "A page of notes"))
        .collect();
    let spaces = spaces(&[(1, "General")]);
    let plan = Plan::new(
        Exported::Workspace,
        ExportFormat::Markdown,
        &spaces,
        leaves(&rows),
    );
    let each = plan.weight() / plan.len();
    assert!((60..=120).contains(&each), "{each}");
    let each = plan.directory_weight() / plan.len();
    // Two entries: `General/A page of notes 1000.md` and its file for Zettel.
    assert!((170..=200).contains(&each), "{each}");
}

/// A tree that could not be: the plan has each page once, or not at all, and ends.
#[test]
fn a_tree_with_a_circle_ends() {
    let rows: [Row; 3] = [
        (1, Some(1), Some(2), Some("a1"), "A"),
        (2, Some(1), Some(1), Some("a1"), "B"),
        (3, Some(1), None, Some("a1"), "C"),
    ];
    let spaces = spaces(&[(1, "General")]);
    let plan = Plan::new(
        Exported::Workspace,
        ExportFormat::Markdown,
        &spaces,
        leaves(&rows),
    );
    assert_eq!(paths(&plan), ["General/C.md"]);
}
