//! The index finds what a plain look at every page finds, and thinks the same of it.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use proptest::prelude::*;
use zettel_api::{PageId, SpaceId, UserId};
use zettel_find::constants::{BY_PERSON, PLACES};
use zettel_find::{
    Alternative, Authorship, BodyMatch, Days, Evidence, Favourite, Form, Judged, Pattern,
    PhraseWord, Proof, Seen, Share, Stage, Standing, Step, Term, TermSet, Times, Title, TitleIndex,
    TitleRow, Typing, WordEnd, match_title, nearness, strength,
};
use zettel_index::{Asker, Filters, LookIn, People, Tag};
use zettel_text::{
    Block, BlockKind, PageToken, Place, TitleWord, form_tokens, kin_tokens, page_tokens,
    title_words,
};

use crate::support::{Sheet, asker, day, id, index, lists, lists_without_comments, tag_name};

const TODAY: i64 = 1_000;

/// Words with relatives: other forms, compounds, parts, and spellings that are nearly the same.
const WORDS: &str = "run running runs runner Wi-Fi wifi fi getUserName user username names postgres-upgrade \
    postgres upgrade 18,000 18000 18 000 2026-03-14 14 march 2026 v2.4.1 2.4.1 vlan20 VLAN 20 東京都 京都 都 \
    книга книги книгами holzhaus holz haus restore restoring resotre the from a to cafe Café 🎄 mara \
    maratho marathon";

fn words(most: usize) -> impl Strategy<Value = String> {
    let word = prop::sample::select(WORDS.split_whitespace().collect::<Vec<_>>());
    prop::collection::vec(word, 0..=most).prop_map(|words| words.join(" "))
}

fn sheets() -> impl Strategy<Value = Vec<Sheet>> {
    let texts = (
        words(4),
        prop::collection::vec(words(2), 0..3),
        prop::collection::vec(words(7), 0..4),
        prop::collection::vec(words(3), 0..2),
    );
    let facts = (
        (0..4_u32, prop::option::of(any::<prop::sample::Index>())),
        0..3_u32,
        0..3_u32,
        prop::collection::vec(0..3_u32, 0..3),
        0..5_i64,
        0..5_i64,
    );
    let sheet = (texts, facts).prop_map(|((title, names, blocks, comments), facts)| {
        let ((list, parent), space, author, tags, edited, created) = facts;
        let sheet = Sheet {
            list,
            space,
            author,
            tags,
            edited,
            created,
            title,
            names,
            blocks,
            comments,
            ..Sheet::default()
        };
        (sheet, parent)
    });
    prop::collection::vec(sheet, 1..25).prop_map(|sheets| {
        // No page has the id that is all zeros.
        let numbered = (1..).zip(sheets);
        let sheets = numbered.map(|(number, (sheet, parent))| {
            // Under one of the pages before it, so nothing leads back to itself.
            let before = usize::try_from(number - 1).unwrap();
            let parent = parent.filter(|_| before > 0);
            Sheet {
                number,
                parent: parent.map(|at| 1 + u32::try_from(at.index(before)).unwrap()),
                ..sheet
            }
        });
        sheets.collect()
    })
}

/// A query as somebody types it: words, quotes and exclusions, cut off somewhere.
fn query() -> impl Strategy<Value = String> {
    let clause = prop_oneof![
        6 => words(1),
        2 => words(3).prop_map(|words| format!("\"{words}\"")),
        1 => words(1).prop_map(|word| format!("-{word}")),
        1 => words(2).prop_map(|words| format!("-\"{words}\"")),
        1 => "[a-z]{2,4}",
    ];
    let clauses = prop::collection::vec(clause, 1..5).prop_map(|clauses| clauses.join(" "));
    (clauses, any::<prop::sample::Index>()).prop_map(|(text, end)| {
        let count = text.chars().count();
        // Mostly whole, or nearly.
        let cut = end.index(4);
        text.chars().take(count - cut.min(count)).collect()
    })
}

#[derive(Debug, Clone, Default)]
struct Limits {
    among: Option<BTreeSet<u32>>,
    spaces: Vec<u32>,
    authors: Vec<u32>,
    tags: Vec<u32>,
    edited: Vec<Range<i64>>,
    created: Vec<Range<i64>>,
}

fn limits() -> impl Strategy<Value = Limits> {
    let some = || prop_oneof![3 => Just(Vec::new()), 1 => prop::collection::vec(0..4_u32, 1..3)];
    let times = || {
        let range = (0..5_i64, 0..4_i64).prop_map(|(start, days)| start..start + days);
        prop_oneof![3 => Just(Vec::new()), 1 => prop::collection::vec(range, 1..3)]
    };
    let among = prop_oneof![4 => Just(None), 1 => prop::collection::btree_set(0..25_u32, 0..15).prop_map(Some)];
    (among, some(), some(), some(), times(), times()).prop_map(
        |(among, spaces, authors, tags, edited, created)| Limits {
            among,
            spaces,
            authors,
            tags,
            edited,
            created,
        },
    )
}

impl Limits {
    fn filters(&self, look_in: LookIn) -> Filters {
        let ids = |numbers: &[u32]| numbers.iter().map(|number| id(*number)).collect::<Vec<_>>();
        let times = |ranges: &[Range<i64>]| {
            ranges
                .iter()
                .map(|range| day(range.start)..day(range.end))
                .collect()
        };
        Filters {
            among: self
                .among
                .as_ref()
                .map(|pages| pages.iter().map(|page| PageId(id(*page))).collect()),
            spaces: ids(&self.spaces).into_iter().map(SpaceId).collect(),
            authors: ids(&self.authors).into_iter().map(UserId).collect(),
            tags: ids(&self.tags).into_iter().map(Tag).collect(),
            edited: times(&self.edited),
            created: times(&self.created),
            look_in,
        }
    }

    fn lets_through(&self, sheet: &Sheet) -> bool {
        let is_one = |of: &[u32], one: &u32| of.is_empty() || of.contains(one);
        let is_then = |of: &[Range<i64>], time: &i64| {
            of.is_empty() || of.iter().any(|range| range.contains(time))
        };
        self.among
            .as_ref()
            .is_none_or(|pages| pages.contains(&sheet.number))
            && is_one(&self.spaces, &sheet.space)
            && is_one(&self.authors, &sheet.author)
            && (self.tags.is_empty() || self.tags.iter().any(|tag| sheet.tags.contains(tag)))
            && is_then(&self.edited, &sheet.edited)
            && is_then(&self.created, &sheet.created)
    }
}

/// The words of a page, looked at one by one.
struct Scan(Vec<PageToken>);

impl Scan {
    fn new(sheet: &Sheet) -> Self {
        let names = sheet.names.iter().map(String::as_str);
        let block = |kind| move |text| Block { kind, text };
        let tags = sheet.tags.iter().map(|tag| tag_name(*tag));
        let comments = sheet.comments.iter().map(String::as_str);
        let blocks = tags.map(block(BlockKind::Tag)).chain(sheet.body());
        let blocks = blocks.chain(comments.map(block(BlockKind::Comment)));
        Self(page_tokens(&sheet.title, names, blocks).collect())
    }

    /// The same without what is somewhere else.
    fn only(&self, place: Place) -> Self {
        let tokens = self.0.iter().filter(|token| token.place == place);
        Self(tokens.cloned().collect())
    }

    /// Every place of a word. One place can have it twice, as two tokens.
    fn word(&self, word: &Pattern, inside_names: bool) -> Vec<u32> {
        let is_match = |lexeme: &str| match word.end {
            WordEnd::Whole => lexeme == word.text,
            WordEnd::Open => lexeme.starts_with(&word.text),
        };
        let tokens = self.0.iter().filter(|token| {
            let part = token.lexeme.strip_prefix('+').filter(|_| inside_names);
            is_match(&token.lexeme) || part.is_some_and(is_match)
        });
        tokens.map(|token| token.position).collect()
    }

    /// Every place of any of these tokens.
    fn any(&self, tokens: &[String]) -> (Vec<u32>, usize) {
        let found = self.0.iter().filter(|token| tokens.contains(&token.lexeme));
        let places: Vec<u32> = found.map(|token| token.position).collect();
        let count = places.len();
        (places, count)
    }

    /// Where a form is, and how often.
    fn form(&self, form: &Form, inside_names: bool) -> (Vec<u32>, usize) {
        match form {
            Form::Word(word) => {
                let places = self.word(word, inside_names);
                let count = places.len();
                (places, count)
            }
            Form::Stem(form) => self.any(&form_tokens(form)),
            Form::Akin(word) => self.any(&kin_tokens(word)),
            // Only a title is shortened like that.
            Form::Initials(_) => (Vec::new(), 0),
            Form::Phrase(words) => {
                let has = |start: &u32, PhraseWord { offset, pattern }: &PhraseWord| {
                    let at = start + u32::try_from(*offset).unwrap();
                    self.word(pattern, false).contains(&at)
                };
                let last = self.0.last().map_or(0, |token| token.position);
                let starts = (0..=last).filter(|start| words.iter().all(|word| has(start, word)));
                let starts: Vec<u32> = starts.collect();
                let count = starts.len();
                (starts, count)
            }
            Form::All(words) => {
                let places: Vec<_> = words.iter().map(|word| self.word(word, false)).collect();
                if places.iter().any(Vec::is_empty) {
                    return (Vec::new(), 0);
                }
                (places.concat(), 1)
            }
        }
    }

    fn term(&self, term: &Term, is_by_person: bool) -> (Vec<u32>, Option<Proof>) {
        let by_person = Proof::new(Evidence::Whole, BY_PERSON);
        let mut best = is_by_person.then_some(by_person);
        let mut places = Vec::new();
        let count = |scan: &Self, form| {
            let (_, count) = scan.form(form, term.typed.is_some());
            u32::try_from(count).unwrap()
        };
        let [headings, tags, comments] =
            [Place::Heading, Place::Tag, Place::Comment].map(|place| self.only(place));
        for Alternative { form, proof } in &term.alternatives {
            let (at, _) = self.form(form, term.typed.is_some());
            let times = Times {
                all: count(self, form),
                headings: count(&headings, form),
                tags: count(&tags, form),
                comments: count(&comments, form),
            };
            best = best
                .into_iter()
                .chain(strength(times, *proof))
                .reduce(Proof::or);
            places.extend(at);
        }
        (places, best)
    }

    /// The best run of the typed words, by trying every one at every place.
    fn verbatim(&self, step: &Step) -> Share {
        let Some(wording) = &step.wording else {
            return Share::NONE;
        };
        let words = wording.words();
        let places: Vec<Vec<u32>> = words
            .iter()
            .map(|word| {
                let is_short = word.text.chars().count() < 3;
                let end = if is_short { WordEnd::Whole } else { word.end };
                self.word(
                    &Pattern {
                        end,
                        ..word.clone()
                    },
                    false,
                )
            })
            .collect();
        let mut best = Share::NONE;
        for first in 0..words.len() {
            for start in &places[first] {
                let next = (*start..).zip(&places[first..]);
                let run = next.take_while(|(at, places)| places.contains(at));
                best = best.max(wording.share(first..first + run.count()));
            }
        }
        best
    }

    fn body(&self, step: &Step, sheet: &Sheet, people: &[(u32, &str)]) -> BodyMatch {
        let terms = &step.terms.terms;
        let mut seen = Vec::new();
        let mut per_term = Vec::new();
        for (number, term) in terms.iter().enumerate() {
            let is_named = |name: &str| {
                term.typed.as_ref().is_some_and(|typed| {
                    let may_go_on = typed.end == WordEnd::Open && typed.text.chars().count() >= 3;
                    name == typed.text || (may_go_on && name.starts_with(&typed.text))
                })
            };
            let is_by = people
                .iter()
                .any(|(user, name)| *user == sheet.author && is_named(name));
            let (places, best) = self.term(term, is_by && terms.len() > 1);
            assert!(places.len() < PLACES);
            seen.extend(places.into_iter().map(|at| Seen { at, term: number }));
            per_term.push(best);
        }
        let in_text = self.0.iter().filter(|token| match token.place {
            Place::Title | Place::Name | Place::Tag | Place::Comment => false,
            Place::Heading | Place::Text => true,
        });
        let in_text: BTreeSet<u32> = in_text.map(|token| token.position).collect();
        let words = u32::try_from(in_text.len()).unwrap();
        // No text here is longer than a passage, so it has whatever the text has, and whoever made it.
        let mut passage = TermSet::NONE;
        for (at, proof) in per_term.iter().enumerate() {
            if proof.is_some() {
                passage.insert(at);
            }
        }
        BodyMatch {
            per_term,
            nearness: nearness(seen, &step.terms),
            verbatim: self.verbatim(step),
            words,
            passage: if terms.len() > 1 {
                passage
            } else {
                TermSet::ALL
            },
        }
    }

    fn is_excluded(&self, step: &Step) -> bool {
        step.terms
            .excluded
            .iter()
            .any(|form| self.form(form, false).1 > 0)
    }
}

fn standing(sheet: &Sheet, asker: &Asker) -> Standing {
    Standing {
        age: Days::new(f64::from(i32::try_from(TODAY - sheet.edited).unwrap())),
        visits: None,
        favourite: Favourite::No,
        author: if UserId(id(sheet.author)) == asker.user {
            Authorship::Own
        } else {
            Authorship::Other
        },
        depth: 0,
    }
}

/// What the browser knows of a page.
fn only_names(sheet: Sheet) -> Sheet {
    Sheet {
        blocks: Vec::new(),
        comments: Vec::new(),
        tags: Vec::new(),
        ..sheet
    }
}

fn sheet_of(sheets: &[Sheet], number: u32) -> &Sheet {
    let found = sheets.iter().find(|sheet| sheet.number == number);
    found.unwrap()
}

/// The terms that a page above has in its title for sure, as far up as every page may be read.
fn above(step: &Step, sheets: &[Sheet], sheet: &Sheet, readable: &BTreeSet<u32>) -> TermSet {
    let mut found = TermSet::NONE;
    let is_whole_title = matches!(step.stage, Stage::Title | Stage::InTitle);
    if is_whole_title || step.terms.required().count() < 2 {
        return found;
    }
    let get = |number: Option<u32>| {
        let sheet = sheet_of(sheets, number?);
        readable.contains(&sheet.list).then_some(sheet)
    };
    let mut next = get(sheet.parent);
    while let Some(sheet) = next {
        for name in std::iter::once(&sheet.title).chain(&sheet.names) {
            let words = title_words(name);
            let texts: Vec<_> = words.words.iter().map(TitleWord::text).collect();
            let joined = words.joined.iter();
            let joined = joined.map(|joined| (joined.text.as_str(), joined.words.clone()));
            let title = Title {
                words: &texts,
                joined: &joined.collect::<Vec<_>>(),
                accented: &words.accented(name),
            };
            let proofs = match_title(&step.terms, title).per_term;
            for (at, (proof, term)) in proofs.iter().zip(&step.terms.terms).enumerate() {
                let is_sure = proof.is_some_and(|proof| proof.evidence().is_sure());
                if term.is_required() && is_sure {
                    found.insert(at);
                }
            }
        }
        next = get(sheet.parent);
    }
    found
}

/// The best score of a page by all it is called.
fn judge(
    step: &Step,
    sheet: &Sheet,
    page: (Option<&BodyMatch>, TermSet),
    asker: &Asker,
) -> Option<Judged> {
    let called = std::iter::once(&sheet.title).chain(&sheet.names);
    let scores = called.filter_map(|name| {
        let words = title_words(name);
        let texts: Vec<_> = words.words.iter().map(TitleWord::text).collect();
        let joined = words
            .joined
            .iter()
            .map(|joined| (joined.text.as_str(), joined.words.clone()));
        let title = Title {
            words: &texts,
            joined: &joined.collect::<Vec<_>>(),
            accented: &words.accented(name),
        };
        step.judge(name, title, page, standing(sheet, asker))
    });
    scores.max_by_key(|judged| judged.score)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    #[test]
    fn every_step_finds_what_a_look_at_every_page_finds(
        sheets in sheets(),
        text in query(),
        finished in any::<bool>(),
        readable in prop::collection::btree_set(0..4_u32, 1..5),
        limits in limits(),
        titles_only in prop::bool::weighted(0.25),
        is_told in prop::bool::weighted(0.75),
        parts in 1_usize..4,
    ) {
        let index = index(&sheets, parts);
        let people = [(0, "mara"), (1, "marathon"), (1, "runner")];
        let names = people.map(|(user, name)| (UserId(id(user)), name));
        let readable_lists = readable.iter().copied();
        let (lists, sheets) = if is_told {
            (lists(readable_lists), sheets)
        } else {
            // As if nobody had said anything.
            let silent = sheets.into_iter().map(|sheet| Sheet { comments: Vec::new(), ..sheet });
            (lists_without_comments(readable_lists), silent.collect())
        };
        let view = index.view(&lists, People::new(names)).unwrap();
        let typing = if finished { Typing::Finished } else { Typing::InProgress };
        let look_in = if titles_only { LookIn::Titles } else { LookIn::Everything };
        let filters = limits.filters(look_in);
        let asker = Asker { user: UserId(id(2)), ..asker(TODAY) };
        let mut search = view.search(&text, typing, &filters, &asker).unwrap();
        while let Some(step) = search.next(0).unwrap() {
            let is_title = match step.stage {
                Stage::Title | Stage::InTitle => true,
                Stage::Typed | Stage::InParts | Stage::Inside | Stage::Respelled | Stage::SomeMissing => false,
            };
            let mut expected = BTreeMap::new();
            for sheet in &sheets {
                let scan = Scan::new(sheet);
                if !readable.contains(&sheet.list) || !limits.lets_through(sheet) || scan.is_excluded(&step) {
                    continue;
                }
                let body = (!titles_only && !is_title).then(|| scan.body(&step, sheet, &people));
                let above = above(&step, &sheets, sheet, &readable);
                if let Some(judged) = judge(&step, sheet, (body.as_ref(), above), &asker) {
                    expected.insert(id(sheet.number), (judged, body, above));
                }
            }
            let mut found = BTreeMap::new();
            let mut matches = search.find(&step).unwrap();
            for candidate in matches.next_candidates().unwrap() {
                let number = u32::try_from(candidate.page.0.as_u128()).unwrap();
                let page = (candidate.body.as_ref(), candidate.above);
                if let Some(judged) = judge(&step, sheet_of(&sheets, number), page, &asker) {
                    found.insert(candidate.page.0, (judged, candidate.body, candidate.above));
                }
            }
            prop_assert!(!matches.has_more());
            prop_assert_eq!(found, expected, "{:?} of {:?}", step, text);
        }
    }

    /// The browser and the server agree on titles: the same pages in the same order.
    #[test]
    fn titles_are_found_as_in_the_browser(sheets in sheets(), text in query(), parts in 1_usize..4) {
        let sheets: Vec<Sheet> =
            sheets.into_iter().map(only_names).collect();
        let mut titles = TitleIndex::default();
        titles.replace(sheets.iter().map(|sheet| TitleRow {
            number: sheet.number,
            title: sheet.title.clone(),
            names: sheet.names.clone(),
            age: Days::new(f64::from(i32::try_from(TODAY - sheet.edited).unwrap())),
            above: sheet.parent,
        }));
        let in_browser: Vec<u32> = titles.search(&text).iter().map(|hit| hit.number).collect();

        let index = index(&sheets, parts);
        let view = index.view(&lists(0..4), People::default()).unwrap();
        let asker = asker(TODAY);
        let filters = Filters { look_in: LookIn::Titles, ..Filters::default() };
        let search = view.search(&text, Typing::InProgress, &filters, &asker).unwrap();
        // The words are counted a little differently: the browser counts a title once for each form of a
        // word. So both get the counts of the browser.
        let mut steps = zettel_find::Steps::new(&text, Typing::InProgress, &titles);
        let mut found = zettel_find::Found::<u32>::default();
        while let Some(step) = steps.next(found.sure(), &titles) {
            found.begin(step.clone());
            for candidate in search.find(&step).unwrap().next_candidates().unwrap() {
                let number = u32::try_from(candidate.page.0.as_u128()).unwrap();
                let sheet = sheet_of(&sheets, number);
                if let Some(judged) = judge(&step, sheet, (None, candidate.above), &asker) {
                    found.add(number, judged, zettel_find::FoundBy::Title);
                }
            }
        }
        let on_server: Vec<u32> = found.best(50, |_| true).map(|(hit, _)| hit.key).collect();
        prop_assert_eq!(on_server, in_browser);
    }
}
