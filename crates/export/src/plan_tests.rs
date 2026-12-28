use uuid::Uuid;
use zettel_api::{ExportFormat, FileName, PageId, PageTitle, Position, SpaceId, SpaceName};

use super::*;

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
fn files_are_beside_the_pages_below_and_links_are_relative() {
    let exported = Exported::Workspace;
    let spaces = spaces(&[(1, "General"), (2, "Work")]);
    let plan = Plan::new(exported, ExportFormat::Markdown, &spaces, leaves(&TREE));
    let trip = plan.place(page(1)).unwrap();
    let names = ["route.md", "Route", "map.png", "MAP.png", "../../up.txt"];
    let names = names.map(|name| FileName::try_from(name.to_owned()).unwrap());
    let files = plan.files(trip, &names.each_ref());
    let paths: Vec<&str> = files.iter().map(EntryPath::as_str).collect();
    let expected = [
        "General/Trip 2/route 2.md",
        "General/Trip 2/Route 2",
        "General/Trip 2/map.png",
        "General/Trip 2/MAP 2.png",
        "General/Trip 2/_.._up.txt",
    ];
    assert_eq!(paths, expected);

    let link = |from: u128, to: &EntryPath| {
        let from = plan.place(page(from)).unwrap();
        plan.link(from, to).as_str().to_owned()
    };
    let path = |of: u128| plan.path(plan.place(page(of)).unwrap()).unwrap();
    assert_eq!(link(1, &files[2]), "Trip%202/map.png");
    assert_eq!(link(1, &path(3)), "Trip%202/Route.md");
    assert_eq!(link(4, &path(1)), "../../Trip%202.md");
    assert_eq!(link(4, &path(6)), "../../../Work/Plan.md");
    assert_eq!(link(4, &path(2)), "../Packing%20list.md");
    assert_eq!(link(6, &EntryPath::index()), "../index.html");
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
