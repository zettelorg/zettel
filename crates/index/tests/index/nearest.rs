//! Pages that say what is meant: exact, and as if there were no other pages than the readable ones.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use proptest::prelude::*;
use zettel_api::{PageId, SpaceId};
use zettel_index::{
    Broken, Comments, Coverage, Filters, Kept, LookIn, Near, NearPiece, Nearest, Nearness,
    Passages, People, Tag,
};
use zettel_meaning::{
    MadeBy, OfComments, OfText, PagePassages, PassageVector, Passages as Of, PieceHash,
    QueryVector, Size, cut, cut_comment,
};

use crate::support::{Sheet, day, id, index, lists, lists_without_comments};

/// A direction that few numbers say, so that many are the same.
type Direction = [i8; 3];

fn numbers(direction: Direction) -> Vec<f32> {
    let mut numbers = vec![0.0; Size::BUILT_IN.numbers()];
    numbers[0] = 1.0;
    for (number, part) in numbers.iter_mut().skip(1).zip(direction) {
        *number = f32::from(part);
    }
    numbers
}

/// A page with what a model has made of it.
#[derive(Debug, Clone)]
struct Read {
    sheet: Sheet,
    text: Vec<Direction>,
    said: Vec<Direction>,
    /// The first pages say all the same: they are copies.
    is_copy: bool,
    /// No model has read it yet.
    is_unread: bool,
}

fn made_by() -> MadeBy {
    MadeBy::model(Size::BUILT_IN, &["a model"])
}

fn query(direction: Direction) -> QueryVector {
    QueryVector::of(made_by(), &numbers(direction)).unwrap()
}

fn passages<K>(directions: &[Direction], hash: impl Fn(usize) -> PieceHash<K>) -> Of<K> {
    let mut all = Of::none(made_by());
    for (at, direction) in directions.iter().enumerate() {
        let vector = PassageVector::of(made_by(), &numbers(*direction)).unwrap();
        all.push(hash(at), &vector).unwrap();
    }
    all
}

fn of_text(says: &str) -> PieceHash<OfText> {
    cut(says, []).next().unwrap().hash()
}

fn of_comment(says: &str) -> PieceHash<OfComments> {
    cut_comment("", says).next().unwrap().hash()
}

impl Read {
    fn passages(&self) -> Option<Arc<PagePassages>> {
        let number = if self.is_copy { 0 } else { self.sheet.number };
        (!self.is_unread).then(|| {
            Arc::new(PagePassages {
                text: passages(&self.text, |at| of_text(&format!("text {at} of {number}"))),
                comments: passages(&self.said, |at| {
                    of_comment(&format!("comment {at} of {number}"))
                }),
            })
        })
    }
}

/// Keeps the numbers of every page, whoever can read it, and knows for which it was asked. It has room for a few at a time.
struct Keeper {
    pages: HashMap<PageId, Option<Arc<PagePassages>>>,
    room: usize,
    asked: HashSet<PageId>,
    asked_for_comments: usize,
}

impl Keeper {
    fn of(pages: &[Read], room: usize) -> Self {
        let pages = pages.iter();
        Self {
            pages: pages
                .map(|page| (PageId(id(page.sheet.number)), page.passages()))
                .collect(),
            room,
            asked: HashSet::new(),
            asked_for_comments: 0,
        }
    }

    fn first<K>(&self, pages: &[PageId], of: impl Fn(&PagePassages) -> Of<K>) -> Vec<Kept<K>> {
        let pages = pages.iter().take(self.room);
        let kept = pages.map(|page| self.pages[page].as_deref().map(|it| Arc::new(of(it))));
        kept.collect()
    }
}

impl Passages for Keeper {
    type Stop = Broken;

    fn of_texts(&mut self, pages: &[PageId]) -> Result<Vec<Kept<OfText>>, Broken> {
        self.asked.extend(pages);
        Ok(self.first(pages, |page| page.text.clone()))
    }

    fn of_comments(&mut self, pages: &[PageId]) -> Result<Vec<Kept<OfComments>>, Broken> {
        self.asked.extend(pages);
        self.asked_for_comments += 1;
        // Another number than of the texts.
        self.room = 1 + self.room % 7;
        Ok(self.first(pages, |page| page.comments.clone()))
    }
}

const LISTS: [u32; 2] = [1, 2];

fn direction() -> impl Strategy<Value = Direction> {
    prop::array::uniform3(-2..=2_i8)
}

fn page(number: u32) -> impl Strategy<Value = Read> {
    let place = (0..4_u32, 0..3_u32, 0..3_u32, 0..4_i64);
    let directions = || prop::collection::vec(direction(), 0..4);
    let read = (
        directions(),
        directions(),
        prop::bool::weighted(0.2),
        prop::bool::weighted(0.2),
    );
    (place, read).prop_map(
        move |((list, space, tag, edited), (text, said, is_unread, is_copy))| Read {
            sheet: Sheet {
                list,
                space,
                tags: vec![tag],
                edited,
                blocks: vec![
                    String::new(),
                    "word ".repeat(usize::try_from(number % 4).unwrap()),
                ],
                comments: vec!["Something".to_owned(); said.len()],
                ..Sheet::new(number, "A page")
            },
            text,
            said,
            is_copy,
            is_unread,
        },
    )
}

fn workspace() -> impl Strategy<Value = Vec<Read>> {
    let pages = (0..40_u32).map(page).collect::<Vec<_>>();
    (pages, 0..40_usize).prop_map(|(mut pages, count)| {
        pages.truncate(count);
        pages
    })
}

fn wanted() -> impl Strategy<Value = Nearness> {
    let least = prop_oneof![Just(-1.0_f32), Just(0.4)];
    let room = || prop_oneof![0..15_000_usize, Just(1 << 20)];
    (least, 0..12_usize, room(), room()).prop_map(|(least, pages, texts, comments)| Nearness {
        least,
        pages,
        texts,
        comments,
    })
}

fn filters() -> impl Strategy<Value = Filters> {
    let any = prop::option::weighted(0.3, 0..3_u32);
    (any.clone(), any.clone(), any).prop_map(|(space, tag, edited)| Filters {
        spaces: space.map(|space| SpaceId(id(space))).into_iter().collect(),
        tags: tag.map(|tag| Tag(id(tag))).into_iter().collect(),
        edited: edited
            .map(|from| day(from.into())..day(9))
            .into_iter()
            .collect(),
        ..Filters::default()
    })
}

fn lets_through(filters: &Filters, sheet: &Sheet) -> bool {
    let edited = filters.edited.iter();
    let mut edited = edited.map(|range| range.contains(&day(sheet.edited)));
    let tag = Tag(id(sheet.tags[0]));
    (filters.spaces.is_empty() || filters.spaces.contains(&SpaceId(id(sheet.space))))
        && (filters.tags.is_empty() || filters.tags.contains(&tag))
        && (filters.edited.is_empty() || edited.any(|is_in| is_in))
}

/// The same by hand, over the pages that somebody can read and no others.
fn by_hand(
    readable: &[Read],
    query: &QueryVector,
    (filters, wanted, comments): (&Filters, Nearness, Comments),
) -> Nearest {
    let mut pages: Vec<&Read> = readable
        .iter()
        .filter(|page| lets_through(filters, &page.sheet))
        .collect();
    pages.sort_by_key(|page| (-page.sheet.edited, page.sheet.number));
    let mut nearest = Nearest {
        pages: Vec::new(),
        coverage: Coverage::Whole,
        unread: 0,
    };
    let (mut texts, mut said) = (wanted.texts, Some(wanted.comments));
    for page in pages {
        let read = page.passages();
        let size = read.as_ref().map_or(192, |read| read.text.memory());
        let Some(left) = texts.checked_sub(size) else {
            nearest.coverage = Coverage::InPart;
            break;
        };
        texts = left;
        if comments == Comments::Told {
            let size = read.as_ref().map_or(192, |read| read.comments.memory());
            said = said.and_then(|left| left.checked_sub(size));
            if said.is_none() {
                nearest.coverage = Coverage::InPart;
            }
        }
        let Some(read) = read else {
            nearest.unread += 1;
            continue;
        };
        let vectors = |directions: &[Direction]| -> Vec<PassageVector> {
            let vectors = directions
                .iter()
                .map(|direction| PassageVector::of(made_by(), &numbers(*direction)).unwrap());
            vectors.collect()
        };
        let text = read.text.hashes().map(NearPiece::Text);
        let mut all: Vec<(NearPiece, PassageVector)> = text.zip(vectors(&page.text)).collect();
        if comments == Comments::Told && said.is_some() {
            let said = read.comments.hashes().map(NearPiece::Comment);
            all.extend(said.zip(vectors(&page.said)));
        }
        let mut best: Option<Near> = None;
        for (piece, vector) in all {
            let cosine = query.cosine(&vector).unwrap();
            if cosine >= wanted.least && best.is_none_or(|best| cosine > best.cosine) {
                best = Some(Near {
                    page: PageId(id(page.sheet.number)),
                    cosine,
                    piece,
                    words: page.sheet.number % 4,
                });
            }
        }
        nearest.pages.extend(best);
    }
    nearest.pages.sort_by(|a, b| {
        b.cosine
            .partial_cmp(&a.cosine)
            .unwrap()
            .then(a.page.0.cmp(&b.page.0))
    });
    let mut only: Vec<Near> = Vec::new();
    for near in nearest.pages {
        if only.iter().all(|other| other.piece != near.piece) {
            only.push(near);
        }
    }
    only.truncate(wanted.pages);
    nearest.pages = only;
    nearest
}

/// What somebody finds, for how much work, and which pages were asked for on the way.
fn find(
    pages: &[Read],
    parts: usize,
    query: &QueryVector,
    (filters, wanted, comments): (&Filters, Nearness, Comments),
    (without, left_out): (&HashSet<PageId>, &[SpaceId]),
) -> (Nearest, u64, HashSet<PageId>) {
    let sheets: Vec<Sheet> = pages.iter().map(|page| page.sheet.clone()).collect();
    let index = index(&sheets, parts);
    let lists = match comments {
        Comments::Told => lists(LISTS),
        Comments::Withheld => lists_without_comments(LISTS),
    };
    let view = index
        .view_without(&lists, without, People::new([]))
        .unwrap();
    let mut keeper = Keeper::of(pages, 1 + parts * 5);
    let nearest = view
        .nearest(query, &mut keeper, (filters, left_out), wanted)
        .unwrap();
    if comments == Comments::Withheld {
        assert_eq!(keeper.asked_for_comments, 0, "the time would tell of them");
    }
    (nearest, view.effort(), keeper.asked)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(150))]

    /// Hidden pages, moved ones and deleted ones, each of them with the very numbers of the question, change neither what
    /// is found nor how much work it is, and nobody is asked for one.
    #[test]
    fn it_is_as_if_there_were_only_readable_pages(
        pages in workspace(),
        asked in direction(),
        (filters, wanted) in (filters(), wanted()),
        parts in 1..5_usize,
        told: bool,
        moved in prop::collection::hash_set(0..40_u32, 0..6),
        left_out in prop::collection::vec(0..3_u32, 0..2),
    ) {
        let query = query(asked);
        let comments = if told { Comments::Told } else { Comments::Withheld };
        let asks = (&filters, wanted, comments);
        let is_readable = |page: &Read| {
            LISTS.contains(&page.sheet.list)
                && !moved.contains(&page.sheet.number)
                && !left_out.contains(&page.sheet.space)
        };
        let mut all = pages;
        for page in &mut all {
            if !is_readable(page) {
                (page.text, page.said, page.is_unread) = (vec![asked; 3], vec![asked; 3], false);
            }
        }
        let readable: Vec<Read> = all.iter().filter(|page| is_readable(page)).cloned().collect();
        let left_out: Vec<SpaceId> = left_out.iter().map(|space| SpaceId(id(*space))).collect();
        let without = moved.iter().map(|number| PageId(id(*number))).collect();
        let (found, effort, touched) = find(&all, parts, &query, asks, (&without, &left_out));
        prop_assert_eq!(&found, &by_hand(&readable, &query, asks));
        let alone = find(&readable, 1, &query, asks, (&HashSet::new(), &[]));
        prop_assert_eq!((found, effort), (alone.0, alone.1));
        let may = readable.iter().map(|page| PageId(id(page.sheet.number))).collect();
        prop_assert!(touched.is_subset(&may));
    }

    /// Whoever is not told what people say has the same as where nobody has said anything.
    #[test]
    fn what_people_say_changes_nothing_for_whoever_is_not_told(
        pages in workspace(),
        asked in direction(),
        (filters, wanted) in (filters(), wanted()),
    ) {
        let query = query(asked);
        let asks = (&filters, wanted, Comments::Withheld);
        let silent: Vec<Read> = pages.iter().cloned().map(|mut page| {
            page.sheet.comments.clear();
            page.said.clear();
            page
        }).collect();
        let nobody = HashSet::new();
        let (found, effort, _) = find(&pages, 1, &query, asks, (&nobody, &[]));
        let (expected, as_much, _) = find(&silent, 1, &query, asks, (&nobody, &[]));
        prop_assert_eq!((found, effort), (expected, as_much));
    }
}

/// A question about titles is about words.
#[test]
fn titles_have_no_meaning_of_their_own() {
    let page = Read {
        sheet: Sheet {
            list: 1,
            ..Sheet::new(1, "A page")
        },
        text: vec![[1, 0, 0]],
        said: Vec::new(),
        is_copy: false,
        is_unread: false,
    };
    let query = query([1, 0, 0]);
    let wanted = Nearness {
        least: 0.5,
        pages: 5,
        texts: 1 << 20,
        comments: 1 << 20,
    };
    for (look_in, count) in [(LookIn::Everything, 1), (LookIn::Titles, 0)] {
        let filters = Filters {
            look_in,
            ..Filters::default()
        };
        let asks = (&filters, wanted, Comments::Told);
        let found = find(
            std::slice::from_ref(&page),
            1,
            &query,
            asks,
            (&HashSet::new(), &[]),
        );
        assert_eq!(found.0.pages.len(), count);
    }
}

/// The sources of all crates without their tests, by their path in `crates/`.
fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut open: Vec<PathBuf> = std::fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path().join("src"))
        .filter(|path| path.is_dir())
        .collect();
    let mut found = Vec::new();
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(root).unwrap().display().to_string();
            if path.is_dir() {
                open.push(path);
            } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let code = text.split("\nmod tests {").next().unwrap_or_default();
                found.push((name, code.to_owned()));
            }
        }
    }
    assert!(found.len() > 600, "too few files: {}", found.len());
    found
}

/// Whoever compares a question with a passage has to know who may read it, and this is the one place that does.
#[test]
fn passages_are_compared_in_one_place() {
    let sources = sources();
    let files = |what: &str| -> BTreeSet<&str> {
        let found = sources.iter().filter(|(_, code)| {
            let mut code = code
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"));
            code.any(|line| line.contains(what))
        });
        found.map(|(name, _)| name.as_str()).collect()
    };
    assert_eq!(files(".cosines("), BTreeSet::from(["index/src/nearest.rs"]));
    // One passage at a time: only for made-up texts, which everybody may read, and where the cosine itself is made.
    let made_up = BTreeSet::from([
        "meaning/src/ruler/mod.rs",
        "meaning/src/vector.rs",
        "server/src/meaning/sample.rs",
        "server/src/meaning/trying.rs",
    ]);
    assert_eq!(files(".cosine("), made_up);
    // Whoever asks says how near is near, and whom it shows what is near.
    let asks = BTreeSet::from([
        "index/src/lib.rs",
        "index/src/nearest.rs",
        "server/src/search/similar.rs",
    ]);
    assert_eq!(files("Nearness"), asks);
}
