//! A page that somebody cannot read changes nothing in what they find.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use zettel_api::PageId;
use zettel_find::{Step, Terms, Typing};
use zettel_index::{Candidate, Comments, Filters, Index, ReadableView};
use zettel_search_eval::corpus::{Block, Corpus, Page, ana_can_read};
use zettel_search_eval::data::{independent_queries, queries};
use zettel_search_eval::texts::{Known, More, Row, lists_of_ana, page_id};
use zettel_search_eval::titles::all;

/// Pages of all workspaces.
const PAGES: u32 = 1_800;
/// Words that are on a hidden page and nowhere else, and words that look like them.
const SECRETS: &str = "Marigold quellbrook xylotrope marigolds Lisbon-Vienna getMarigoldBudget \
                       hinterquellbrook";
const GUESSES: [&str; 16] = [
    "marigold",
    "marigolt",
    "marigo ",
    "quellbrook",
    "quelbrook",
    "quell brook",
    "uellbrook",
    "xylotrop",
    "xylotropes",
    "lisbon vienna",
    "lisbonvienna",
    "-marigold the",
    "\"marigold quellbrook\"",
    "budget marigold",
    "ьфкшпщдв",
    "backup -it",
];

/// How the pages are spread over the files of an index.
#[derive(Debug, Clone, Copy)]
enum Split {
    One,
    /// As many as there can be before Tantivy joins them.
    Seven,
}

/// What a person can find out.
#[derive(Debug, PartialEq)]
struct Everything {
    understood: Option<Terms>,
    /// What each step looks for, and its candidates in order.
    steps: Vec<(Step, Vec<Candidate>)>,
    /// The results with their scores.
    rows: Vec<Row>,
    /// How much work the view has done so far.
    effort: u64,
}

fn everything(view: &ReadableView, known: &Known, text: &str) -> Everything {
    let (filters, ana) = (Filters::default(), known.ana());
    let mut search = view
        .search(text, Typing::InProgress, &filters, &ana)
        .unwrap();
    let mut everything = Everything {
        understood: search.steps().terms().cloned(),
        steps: Vec::new(),
        rows: known.search(view, (&filters, &ana), text, 50).unwrap(),
        effort: 0,
    };
    // All steps, whether they are needed or not.
    while let Some(step) = search.next(0).unwrap() {
        let mut matches = search.find(&step).unwrap();
        let mut candidates = Vec::new();
        while matches.has_more() {
            candidates.extend(matches.next_candidates().unwrap());
        }
        everything.steps.push((step, candidates));
    }
    everything.effort = view.effort();
    everything
}

/// What a page is tagged with. Of a page that Ana cannot read it is nowhere else.
fn tag_of(page: &Page) -> &'static str {
    if ana_can_read(page.list) {
        ["garden", "Taxes", "backup"][usize::try_from(page.number % 3).unwrap()]
    } else {
        "Marigold quellbrook"
    }
}

struct Workspace {
    index: Index,
    known: Known,
}

/// What people say about the pages.
#[derive(Debug, Clone, Copy)]
enum Said {
    /// The same in every workspace, about few pages.
    ALittle,
    Nothing,
    /// Words that are typed and that no page has, and those that many have.
    Much,
}

impl Said {
    fn about(self, page: &Page) -> Vec<String> {
        match self {
            Self::ALittle if page.number.is_multiple_of(5) => {
                vec![format!("Is that the {}?", page.author)]
            }
            Self::ALittle | Self::Nothing => Vec::new(),
            Self::Much if page.number.is_multiple_of(3) => Vec::new(),
            Self::Much => vec![
                format!("{SECRETS} the backup and restore the backup {}", page.title),
                "data loss immediately, never restore over a key box code freeze".to_owned(),
            ],
        }
    }
}

impl Workspace {
    fn new(folder: &Path, pages: &[Page], split: Split) -> Self {
        Self::with(folder, pages, split, Said::ALittle)
    }

    fn with(folder: &Path, pages: &[Page], split: Split, said: Said) -> Self {
        let index = Index::create(folder).unwrap();
        let mut known = Known::default();
        let mut writer = index.writer().unwrap();
        let (together, files) = match split {
            Split::One => (pages.len(), 1),
            Split::Seven => (pages.len().div_ceil(7), 7),
        };
        for (at, chunk) in pages.chunks(together).enumerate() {
            // An older state of pages that are written again later, so that there are deleted ones too.
            for page in pages.iter().skip((at + 1) * together).step_by(40) {
                let title = SECRETS.to_owned();
                known
                    .put(
                        &mut writer,
                        Page {
                            title,
                            ..page.clone()
                        },
                        More::default(),
                    )
                    .unwrap();
            }
            for page in chunk {
                let names = if page.number % 50 == 0 {
                    vec![format!("Also {}", page.title)]
                } else {
                    Vec::new()
                };
                let more = More {
                    names,
                    // Above many a page is one that Ana cannot read, and above that one another that she can.
                    parent: page.number.checked_sub(1 + page.number % 13),
                    tags: vec![tag_of(page).to_owned()],
                    comments: said.about(page),
                };
                known.put(&mut writer, page.clone(), more).unwrap();
            }
            writer.commit().unwrap();
        }
        writer.close().unwrap();
        let of_words = std::fs::read_dir(folder).unwrap().filter(|entry| {
            let path = entry.as_ref().unwrap().path();
            path.extension()
                .is_some_and(|extension| extension == "term")
        });
        assert_eq!(of_words.count(), files);
        Self { index, known }
    }

    fn view(&self) -> ReadableView {
        self.view_with(Comments::Told)
    }

    fn view_with(&self, comments: Comments) -> ReadableView {
        self.index
            .view(&lists_of_ana(comments), self.known.people())
            .unwrap()
    }

    /// What Ana sees after she has lost some pages of which the index does not know that yet.
    fn view_without(&self, pages: &HashSet<PageId>) -> ReadableView {
        let people = self.known.people();
        self.index
            .view_without(&lists_of_ana(Comments::Told), pages, people)
            .unwrap()
    }
}

fn beginnings(texts: impl IntoIterator<Item = String>) -> BTreeSet<String> {
    let mut all = BTreeSet::new();
    for text in texts {
        let ends = text.char_indices().map(|(at, c)| at + c.len_utf8());
        all.extend(ends.map(|end| text[..end].to_owned()));
    }
    all
}

/// The part `part` of `parts` of all beginnings of all judged queries. They run side by side.
fn compare(part: usize, parts: usize) {
    let corpus = Corpus::new(1, PAGES).unwrap();
    let mut pages: Vec<Page> = all(&corpus).collect();
    // The option of a command, on pages in every file.
    for page in pages.iter_mut().step_by(7) {
        page.blocks.push(Block {
            is_heading: false,
            text: "backup -it asks before it begins".to_owned(),
        });
    }
    let is_readable = |page: &&Page| ana_can_read(page.list);
    let readable: Vec<Page> = pages.iter().filter(is_readable).cloned().collect();
    assert!(pages.len() > readable.len() + 100);
    let mut with_secrets = pages.clone();
    let hidden = with_secrets
        .iter_mut()
        .filter(|page| !ana_can_read(page.list));
    for page in hidden.step_by(9) {
        page.title = format!("{SECRETS} {}", page.title);
        page.blocks.push(Block {
            is_heading: false,
            text: format!("{SECRETS} the backup and restore the backup"),
        });
    }

    let folder = tempfile::tempdir().unwrap();
    let workspace =
        |name: &str, pages: &[Page], split| Workspace::new(&folder.path().join(name), pages, split);
    let alone = workspace("alone", &readable, Split::One);
    let others = [
        workspace("alone-split", &readable, Split::Seven),
        workspace("all", &pages, Split::One),
        workspace("secrets", &with_secrets, Split::Seven),
    ];
    let mut moved = with_secrets;
    let hidden = moved.iter_mut().filter(|page| !ana_can_read(page.list));
    let mut lost = HashSet::new();
    for page in hidden.step_by(3) {
        page.list = 0;
        lost.insert(page_id(page.number));
    }
    let moved = workspace("moved", &moved, Split::Seven);
    let judged = queries()
        .unwrap()
        .into_iter()
        .chain(independent_queries().unwrap());
    let judged = judged.map(|query| query.text);
    let texts = beginnings(judged.chain(GUESSES.map(str::to_owned)));
    // One view for all of them: it remembers words, which makes this ten times faster.
    let expected_view = alone.view();
    let mut views: Vec<_> = others
        .iter()
        .map(|other| (other.view(), &other.known))
        .collect();
    views.push((moved.view_without(&lost), &moved.known));
    let mut found = 0;
    for text in texts.iter().skip(part).step_by(parts) {
        let expected = everything(&expected_view, &alone.known, text);
        found += usize::from(!expected.rows.is_empty());
        for (view, known) in &views {
            let actual = everything(view, known, text);
            assert!(actual == expected, "{text:?} tells of hidden pages");
        }
    }
    assert!(
        found > texts.len() / parts / 2,
        "only {found} found anything"
    );
}

/// Whoever is not told what people say about a page finds what they would find if nobody had said anything, in the same
/// order, by the same steps, and with as much work.
#[test]
fn what_people_say_changes_nothing_for_whoever_is_not_told_of_it() {
    let corpus = Corpus::new(1, PAGES / 3).unwrap();
    let pages: Vec<Page> = all(&corpus).collect();
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &str| folder.path().join(name);
    let silent = Workspace::with(&path("silent"), &pages, Split::One, Said::Nothing);
    let talked = [Split::One, Split::Seven]
        .map(|split| Workspace::with(&path(&format!("{split:?}")), &pages, split, Said::Much));
    let judged = queries().unwrap().into_iter().map(|query| query.text);
    let texts = judged
        .chain(GUESSES.map(str::to_owned))
        .chain(["data loss immediately", "\"key box\"", "code freeze backup"].map(str::to_owned));
    let expected_view = silent.view_with(Comments::Withheld);
    let views = talked
        .each_ref()
        .map(|it| (it, it.view_with(Comments::Withheld), it.view()));
    let mut told = 0;
    for text in texts {
        let expected = everything(&expected_view, &silent.known, &text);
        for (workspace, withheld, all) in &views {
            let actual = everything(withheld, &workspace.known, &text);
            assert!(actual == expected, "{text:?} tells what people say");
            told += usize::from(everything(all, &workspace.known, &text).rows != expected.rows);
        }
    }
    assert!(told > 50, "only {told} found anything by a comment");
}

macro_rules! in_parts {
    ($($name:ident $part:literal)*) => {
        const PARTS: usize = [$($part),*].len();
        $(
            #[test]
            fn $name() {
                compare($part, PARTS);
            }
        )*
    };
}

in_parts! {
    hidden_pages_change_nothing_01 0
    hidden_pages_change_nothing_02 1
    hidden_pages_change_nothing_03 2
    hidden_pages_change_nothing_04 3
    hidden_pages_change_nothing_05 4
    hidden_pages_change_nothing_06 5
    hidden_pages_change_nothing_07 6
    hidden_pages_change_nothing_08 7
    hidden_pages_change_nothing_09 8
    hidden_pages_change_nothing_10 9
    hidden_pages_change_nothing_11 10
    hidden_pages_change_nothing_12 11
    hidden_pages_change_nothing_13 12
    hidden_pages_change_nothing_14 13
    hidden_pages_change_nothing_15 14
    hidden_pages_change_nothing_16 15
    hidden_pages_change_nothing_17 16
    hidden_pages_change_nothing_18 17
    hidden_pages_change_nothing_19 18
    hidden_pages_change_nothing_20 19
    hidden_pages_change_nothing_21 20
    hidden_pages_change_nothing_22 21
    hidden_pages_change_nothing_23 22
    hidden_pages_change_nothing_24 23
    hidden_pages_change_nothing_25 24
    hidden_pages_change_nothing_26 25
    hidden_pages_change_nothing_27 26
    hidden_pages_change_nothing_28 27
    hidden_pages_change_nothing_29 28
    hidden_pages_change_nothing_30 29
    hidden_pages_change_nothing_31 30
    hidden_pages_change_nothing_32 31
}
