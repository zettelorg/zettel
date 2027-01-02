//! What search by meaning adds to the search by words: 100 queries that nothing was fitted to, and 20 that no page is about.
//!
//! It goes the way of the server (`crates/server/src/search/`): the same words, cut, model and `ReadableView::nearest`, and the
//! same choice of what is shown. It reads no database, so the pages and who reads them are looked up in memory.
//!
//! What is so close that another processor may say otherwise counts for neither side: see `range.rs`. `meaning.tsv` has what was found when it was written. It is a ratchet: see `README.md`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use zettel_api::PageId;
use zettel_embed::{Embed as _, Model, Read};
use zettel_find::Certainty;
use zettel_index::{Broken, Filters, Kept, Nearness, Passages};
use zettel_meaning::{CutPiece, Kind, OfComments, OfText, PagePassages, Said, cut_page, ruler};
use zettel_search_eval::birdhouse::{
    Case, Note, Workspace, first_notes, queries_for_meaning, text_of,
};
use zettel_search_eval::texts::{number_of, page_id};

use super::range::{DRIFT, Near, Range, is_any_shown, is_wanted_shown};

/// The first hits that somebody looks at.
const LOOKED_AT: usize = 10;
/// As the server takes them to choose from.
const NEAREST: usize = 50;
/// A single word of fewer letters that no page has means nothing to the server.
const WORD: usize = 4;
const THREADS: usize = 4;
const NONSENSE: &str = "nonsense";

const SHEET: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/meaning.tsv");
const HEAD: &str = "\
# Never lower a number. Of `nonsense` it is how many found nothing, and of the others how many had their page in view.
# kind, queries, by words alone, with similar pages for sure, and at most: some can be the one or the other on another processor
";

/// What the model has made of every page.
struct Read764(HashMap<PageId, (Kept<OfText>, Kept<OfComments>)>);

impl Passages for Read764 {
    type Stop = Broken;

    fn of_texts(&mut self, pages: &[PageId]) -> Result<Vec<Kept<OfText>>, Broken> {
        Ok(pages.iter().map(|page| self.0[page].0.clone()).collect())
    }

    fn of_comments(&mut self, pages: &[PageId]) -> Result<Vec<Kept<OfComments>>, Broken> {
        Ok(pages.iter().map(|page| self.0[page].1.clone()).collect())
    }
}

/// The numbers of some pieces. One that is too long for the model is divided, as the server does.
fn read_pieces<K: Kind>(model: &Model, pieces: Vec<CutPiece<K>>) -> zettel_meaning::Passages<K> {
    let mut passages = zettel_meaning::Passages::none(model.made_by());
    let mut seen = HashSet::new();
    for CutPiece { hash, said } in pieces {
        if !seen.insert(hash) {
            continue;
        }
        let mut left: Vec<Said> = vec![said];
        while let Some(said) = left.pop() {
            match model.passage(&said).unwrap() {
                Read::Whole(vector) => passages.push(hash, &vector).unwrap(),
                Read::TooLong => left.extend(said.divided().into_iter().flatten().rev()),
            }
        }
    }
    passages
}

fn read_page(model: &Model, note: &Note) -> PagePassages {
    let text = text_of(note).unwrap();
    // The newest first.
    let comments = note.comments.iter().rev().map(String::as_str);
    let pieces = cut_page(&note.title, text.lines(), comments);
    PagePassages {
        text: read_pieces(model, pieces.text),
        comments: read_pieces(model, pieces.comments),
    }
}

fn read_all(folder: &Path, notes: &[Note]) -> Read764 {
    let numbered: Vec<(u32, &Note)> = (0..).zip(notes).collect();
    let read = std::thread::scope(|scope| {
        let parts = (0..THREADS).map(|part| {
            let mine = numbered.iter().skip(part).step_by(THREADS);
            // One model does one thing at a time.
            scope.spawn(move || {
                let model = Model::open(folder).unwrap();
                let read = mine.map(|(number, note)| {
                    let PagePassages { text, comments } = read_page(&model, note);
                    let kept = (Some(Arc::new(text)), Some(Arc::new(comments)));
                    (page_id(*number), kept)
                });
                read.collect::<Vec<_>>()
            })
        });
        let parts: Vec<_> = parts.collect();
        let parts = parts.into_iter().flat_map(|part| part.join().unwrap());
        parts.collect()
    });
    Read764(read)
}

/// What one query has found.
struct Found {
    by_words: bool,
    with_similar: Range,
}

struct Asked<'a> {
    workspace: &'a Workspace,
    model: &'a Model,
    read: Read764,
}

impl Asked<'_> {
    fn ask(&mut self, case: &Case) -> Found {
        let answers = self.workspace.ask(case).unwrap();
        let ids = answers
            .route
            .iter()
            .map(|hit| self.workspace.id(hit.number));
        let ids: Vec<&str> = ids.collect();
        // A page with all of the words is found already.
        let sure = answers.route.iter();
        let sure = sure.filter(|hit| hit.certainty == Certainty::Complete);
        let sure: HashSet<u32> = sure.map(|hit| hit.number).collect();
        let is_scrap = !case.text.contains(' ') && case.text.chars().count() < WORD;
        let similar = if is_scrap && ids.is_empty() {
            Vec::new()
        } else {
            self.similar(case, &sure)
        };
        if case.kind == NONSENSE {
            return Found {
                by_words: sure.is_empty(),
                with_similar: if sure.is_empty() {
                    !is_any_shown(&similar)
                } else {
                    Range::NO
                },
            };
        }
        let counted = case.counted(&ids);
        let by_words = counted.iter().take(LOOKED_AT).any(|id| case.wants(id));
        Found {
            by_words,
            with_similar: if by_words {
                Range::YES
            } else {
                is_wanted_shown(&similar)
            },
        }
    }

    /// All that are near or nearly so, the nearest first.
    fn similar(&mut self, case: &Case, sure: &HashSet<u32>) -> Vec<Near> {
        let query = self.model.query(&case.text).unwrap();
        let wanted = Nearness {
            least: ruler::BUILT_IN - DRIFT,
            pages: NEAREST,
            texts: usize::MAX,
            comments: usize::MAX,
        };
        let view = self.workspace.readable().unwrap();
        let pages = (&Filters::default(), [].as_slice());
        let nearest = view.nearest(&query, &mut self.read, pages, wanted).unwrap();
        assert_eq!(nearest.unread, 0);
        let near = nearest.pages.into_iter();
        let near = near.filter(|near| !sure.contains(&number_of(near.page)));
        let near = near.map(|near| Near {
            cosine: near.cosine,
            is_wanted: case.wants(self.workspace.id(number_of(near.page))),
        });
        near.collect()
    }
}

/// Of each kind how many queries there are, and how many did well.
pub(super) type Marks = BTreeMap<String, Mark>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Mark {
    pub(super) queries: u32,
    pub(super) by_words: u32,
    /// With similar pages: for sure, and at most.
    pub(super) surely: u32,
    pub(super) at_most: u32,
}

impl Mark {
    fn add(&mut self, found: &Found) {
        self.queries += 1;
        self.by_words += u32::from(found.by_words);
        self.surely += u32::from(found.with_similar.surely);
        self.at_most += u32::from(found.with_similar.perhaps);
    }

    /// Something that was sure is not even possible now.
    pub(super) fn is_worse_than(&self, before: &Self) -> bool {
        self.by_words < before.by_words || self.at_most < before.surely
    }

    /// What was there, with whatever is better now. Each of the two is judged for itself: more that is found by words says
    /// nothing about the range, which is another one only if more is sure now than was possible.
    pub(super) fn or_better(self, now: &Self) -> Self {
        let (surely, at_most) = if now.surely > self.at_most {
            (now.surely, now.at_most)
        } else {
            (self.surely, self.at_most)
        };
        Self {
            queries: self.queries,
            by_words: self.by_words.max(now.by_words),
            surely,
            at_most,
        }
    }
}

fn sheet(marks: &Marks) -> String {
    let mut sheet = HEAD.to_owned();
    for (kind, mark) in marks {
        let Mark {
            queries,
            by_words,
            surely,
            at_most,
        } = mark;
        writeln!(sheet, "{kind}\t{queries}\t{by_words}\t{surely}\t{at_most}").unwrap();
    }
    sheet
}

fn written(sheet: &str) -> Marks {
    let lines = sheet.lines().filter(|line| !line.starts_with('#'));
    let lines = lines.map(|line| {
        let mut fields = line.split('\t');
        let kind = fields.next().unwrap().to_owned();
        let numbers: Vec<u32> = fields.map(|field| field.parse().unwrap()).collect();
        let [queries, by_words, surely, at_most] = numbers.try_into().unwrap();
        let mark = Mark {
            queries,
            by_words,
            surely,
            at_most,
        };
        (kind, mark)
    });
    lines.collect()
}

/// What is to be written down: what is better now, and otherwise what was there. So nothing gets lower because it is nearly the
/// same. Of a kind with other queries than before, and of a new one, it is what there is now.
pub(super) fn best(now: &Marks, before: &Marks) -> Marks {
    let marks = now.iter().map(|(kind, now)| {
        let before = before.get(kind);
        let kept = before.filter(|before| now.queries == before.queries);
        (
            kind.clone(),
            kept.map_or(*now, |before| before.or_better(now)),
        )
    });
    marks.collect()
}

/// The kinds of which less is found than before, or that are gone. With other queries a kind is another measure, which has to be
/// written down and is not worse.
pub(super) fn worse<'a>(now: &Marks, before: &'a Marks) -> Vec<&'a str> {
    let worse = before.iter().filter(|(kind, before)| {
        now.get(*kind)
            .is_none_or(|now| now.queries == before.queries && now.is_worse_than(before))
    });
    worse.map(|(kind, _)| kind.as_str()).collect()
}

#[test]
fn what_is_shown_is_chosen_as_the_server_does() {
    let similar = include_str!("../../../server/src/search/similar.rs");
    assert!(similar.contains(&format!("\nconst NEAREST: usize = {NEAREST};\n")));
    let wanted = include_str!("../../../server/src/search/wanted.rs");
    assert!(wanted.contains(&format!("\nconst WORD: usize = {WORD};\n")));
}

#[test]
fn no_kind_of_search_finds_less_than_before() {
    // As in crates/embed: whoever names a folder means it.
    let Some(folder) = std::env::var_os("ZETTEL_MEANING_MODEL") else {
        eprintln!("SKIPPED: there is no model. `mise run fetch:model` gets it.");
        return;
    };
    let folder = Path::new(&folder);
    let notes = first_notes().unwrap();
    let workspace = Workspace::new(&notes, []).unwrap();
    let mut asked = Asked {
        workspace: &workspace,
        model: &Model::open(folder).unwrap(),
        read: read_all(folder, &notes),
    };
    let mut marks = Marks::new();
    for case in &queries_for_meaning().unwrap() {
        let found = asked.ask(case);
        marks.entry(case.kind.clone()).or_default().add(&found);
    }
    let before = written(&std::fs::read_to_string(SHEET).unwrap_or_default());
    let now = sheet(&marks);
    let worse = worse(&marks, &before);
    assert!(
        worse.is_empty(),
        "less is found than before: {worse:?}. Now:\n{now}"
    );
    let best = best(&marks, &before);
    if std::env::var_os("ZETTEL_ACCEPT").is_some() {
        std::fs::write(SHEET, sheet(&best)).unwrap();
        return;
    }
    assert_eq!(
        before, best,
        "more is found than before: write it down with ZETTEL_ACCEPT=1. Now:\n{now}"
    );
}
