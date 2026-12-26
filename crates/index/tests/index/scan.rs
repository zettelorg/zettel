//! The index finds what a plain look at every page finds, and thinks the same of it.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use proptest::prelude::*;
use zettel_api::{PageId, SpaceId, UserId};
use zettel_find::constants::{BY_PERSON, PLACES};
use zettel_find::{
    Alternative, Authorship, BodyMatch, Days, Favourite, Form, Pattern, PhraseWord, Score, Seen,
    Share, Stage, Standing, Step, Term, Title, TitleIndex, TitleRow, Typing, WordEnd, nearness,
    strength,
};
use zettel_index::{Asker, Filters, LookIn, People, Tag};
use zettel_text::{PageToken, Place, TitleWord, page_tokens, title_words};

use crate::support::{Sheet, asker, day, id, index, lists};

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
    );
    let facts = (
        0..4_u32,
        0..3_u32,
        0..3_u32,
        prop::collection::vec(0..3_u32, 0..3),
        0..5_i64,
        0..5_i64,
    );
    let sheet = (texts, facts).prop_map(|((title, names, blocks), facts)| {
        let (list, space, author, tags, edited, created) = facts;
        Sheet {
            list,
            space,
            author,
            tags,
            edited,
            created,
            title,
            names,
            blocks,
            ..Sheet::default()
        }
    });
    prop::collection::vec(sheet, 1..25).prop_map(|mut sheets| {
        for (number, sheet) in (0..).zip(&mut sheets) {
            sheet.number = number;
        }
        sheets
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
        Self(page_tokens(&sheet.title, names, sheet.body()).collect())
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

    /// Where a form is, and how often.
    fn form(&self, form: &Form, inside_names: bool) -> (Vec<u32>, usize) {
        match form {
            Form::Word(word) => {
                let places = self.word(word, inside_names);
                let count = places.len();
                (places, count)
            }
            Form::Stem(stem) => {
                let token = |token: &&PageToken| {
                    token.lexeme == *stem || token.lexeme.strip_prefix('~') == Some(stem.as_str())
                };
                let places: Vec<u32> = self
                    .0
                    .iter()
                    .filter(token)
                    .map(|token| token.position)
                    .collect();
                let count = places.len();
                (places, count)
            }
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

    fn term(&self, term: &Term, is_by_person: bool) -> (Vec<u32>, Share) {
        let mut best = if is_by_person { BY_PERSON } else { Share::NONE };
        let mut places = Vec::new();
        for Alternative { form, credit } in &term.alternatives {
            let (at, times) = self.form(form, term.typed.is_some());
            best = best.max(strength(times, *credit));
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
            Place::Title | Place::Name => false,
            Place::Heading | Place::Text => true,
        });
        let in_text: BTreeSet<u32> = in_text.map(|token| token.position).collect();
        BodyMatch {
            per_term,
            nearness: nearness(seen, &step.terms),
            verbatim: self.verbatim(step),
            words: u32::try_from(in_text.len()).unwrap(),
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

/// The best score of a page by all it is called.
fn judge(step: &Step, sheet: &Sheet, body: Option<&BodyMatch>, asker: &Asker) -> Option<Score> {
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
        };
        step.judge(name, title, body, standing(sheet, asker))
    });
    scores.max()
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
        parts in 1_usize..4,
    ) {
        let index = index(&sheets, parts);
        let people = [(0, "mara"), (1, "marathon"), (1, "runner")];
        let names = people.map(|(user, name)| (UserId(id(user)), name));
        let view = index.view(&lists(readable.iter().copied()), People::new(names)).unwrap();
        let typing = if finished { Typing::Finished } else { Typing::InProgress };
        let look_in = if titles_only { LookIn::Titles } else { LookIn::Everything };
        let filters = limits.filters(look_in);
        let asker = Asker { user: UserId(id(2)), ..asker(TODAY) };
        let mut search = view.search(&text, typing, &filters, &asker).unwrap();
        while let Some(step) = search.next(0).unwrap() {
            let is_title = match step.stage {
                Stage::Title | Stage::InTitle => true,
                Stage::Typed | Stage::InParts | Stage::Inside | Stage::Respelled | Stage::OneDropped | Stage::TwoDropped | Stage::Rarest => false,
            };
            let mut expected = BTreeMap::new();
            for sheet in &sheets {
                let scan = Scan::new(sheet);
                if !readable.contains(&sheet.list) || !limits.lets_through(sheet) || scan.is_excluded(&step) {
                    continue;
                }
                let body = (!titles_only && !is_title).then(|| scan.body(&step, sheet, &people));
                if let Some(score) = judge(&step, sheet, body.as_ref(), &asker) {
                    expected.insert(id(sheet.number), (score, body));
                }
            }
            let mut found = BTreeMap::new();
            let mut matches = search.find(&step).unwrap();
            for candidate in matches.next_candidates().unwrap() {
                let number = usize::try_from(candidate.page.0.as_u128()).unwrap();
                let score = judge(&step, &sheets[number], candidate.body.as_ref(), &asker);
                if let Some(score) = score {
                    found.insert(candidate.page.0, (score, candidate.body));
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
            sheets.into_iter().map(|sheet| Sheet { blocks: Vec::new(), ..sheet }).collect();
        let mut titles = TitleIndex::default();
        titles.replace(sheets.iter().map(|sheet| TitleRow {
            number: sheet.number,
            title: sheet.title.clone(),
            names: sheet.names.clone(),
            age: Days::new(f64::from(i32::try_from(TODAY - sheet.edited).unwrap())),
            above: None,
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
        while let Some(step) = steps.next(found.len(), &titles) {
            found.begin(step.clone());
            for candidate in search.find(&step).unwrap().next_candidates().unwrap() {
                let number = u32::try_from(candidate.page.0.as_u128()).unwrap();
                let sheet = &sheets[usize::try_from(number).unwrap()];
                if let Some(score) = judge(&step, sheet, None, &asker) {
                    found.add(number, score, zettel_find::FoundBy::Title);
                }
            }
        }
        let on_server: Vec<u32> = found.best(50, |_| true).map(|(hit, _)| hit.key).collect();
        prop_assert_eq!(on_server, in_browser);
    }
}
