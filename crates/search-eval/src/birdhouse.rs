//! The notes of a household and of a small company, with judged queries. Nothing in them is real.
//!
//! `birdhouse-pages.json` and `birdhouse-queries.json` were made for a comparison with the running server, and are kept
//! as they were made. `birdhouse-cases.toml` has what those do not have. `birdhouse-messy.toml` has what makes these pages a
//! workspace that somebody has imported and used for years; its queries are asked there, and the others in the tidy one.

use std::collections::BTreeMap;
use std::fmt;

use anyhow::{Context as _, Result};
use serde::Deserialize;
use time::format_description::well_known::Iso8601;
use time::{Date, Month};
use zettel_doc::blocks::SearchText;
use zettel_doc::markdown::{Names, parse};
use zettel_find::{Days, TitleIndex, TitleRow, Typing};
use zettel_index::{Asker, Filters, Index, ReadableView};
use zettel_text::BlockKind;

use crate::corpus::{Block, LIST_EVERYONE, Page};
use crate::marks::{Entrance, Table};
use crate::switcher::{Hit, shown};
use crate::texts::{Known, More, SHOWN, lists_of_ana};

const PAGES: &str = include_str!("../data/birdhouse-pages.json");
/// Written by somebody who knew neither the code nor the other queries, to see what search by meaning adds. Nothing is fitted
/// to them.
const MEANING: &str = include_str!("../data/birdhouse-meaning.json");
const QUERIES: &str = include_str!("../data/birdhouse-queries.json");
const CASES: &str = include_str!("../data/birdhouse-cases.toml");
const MESSY: &str = include_str!("../data/birdhouse-messy.toml");
const REGRESSED: &str = include_str!("../data/birdhouse-regressions.toml");

/// Who searches.
const ASKER: &str = "Mara Lindqvist";
/// The day on which it is searched.
const TODAY: (i32, Month, u8) = (2026, Month::December, 31);

/// A page as it is written down.
#[derive(Debug, Clone, Deserialize)]
pub struct Note {
    pub id: String,
    /// The pages it is in, from the top down.
    pub above: Vec<String>,
    pub title: String,
    pub by: String,
    pub day: String,
    pub tags: Vec<String>,
    pub other_names: Vec<String>,
    pub body: String,
    /// What people say about it.
    #[serde(default)]
    pub comments: Vec<String>,
    /// So many lines about nothing stand before its text.
    #[serde(default)]
    pub filler_lines: u32,
}

/// Which queries numbers may be fitted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Half {
    #[default]
    Tune,
    /// Only the marks of these may be looked at, and only once a change is made.
    Held,
}

impl fmt::Display for Half {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Tune => "tune",
            Self::Held => "held",
        })
    }
}

/// A judged query.
#[derive(Debug, Clone, Deserialize)]
pub struct Case {
    pub kind: String,
    pub text: String,
    /// The answers. `*` in one of them stands for anything.
    pub want: Vec<String>,
    /// May stand above them. `one of x*`: only the first of those.
    pub also: Vec<String>,
    /// What may stand above them by what is right now, if that is another thing than when the numbers of the floor were taken.
    /// The first judgement stays, and its marks are the ones that are written down.
    pub also_now: Option<Vec<String>>,
    /// Who wrote it: `first` with the pages in sight, `second` as people and AI clients put things, `cases` for what the
    /// others do not have, `messy` for the workspace that is, `regressions` for what was wrong there once.
    #[serde(default)]
    pub set: String,
    #[serde(skip)]
    pub half: Half,
}

const ONE_OF: &str = "one of ";

fn is_called(pattern: &str, id: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(mut rest) = parts.next().and_then(|first| id.strip_prefix(first)) else {
        return false;
    };
    for part in parts {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = rest.get(at + part.len()..).unwrap_or_default();
    }
    rest.is_empty() || pattern.ends_with('*')
}

impl Case {
    #[must_use]
    pub fn wants(&self, id: &str) -> bool {
        self.want.iter().any(|want| is_called(want, id))
    }

    /// What is found, without what may stand above the answers.
    #[must_use]
    pub fn counted<'f>(&self, found: &[&'f str]) -> Vec<&'f str> {
        self.counted_by(&self.also, found)
    }

    /// The same by what is right now.
    #[must_use]
    pub fn counted_now<'f>(&self, found: &[&'f str]) -> Vec<&'f str> {
        self.counted_by(self.also_now.as_ref().unwrap_or(&self.also), found)
    }

    fn counted_by<'f>(&self, also: &[String], found: &[&'f str]) -> Vec<&'f str> {
        let mut seen: Vec<&str> = Vec::new();
        let mut left = Vec::new();
        for id in found {
            let copies = also.iter().filter_map(|also| also.strip_prefix(ONE_OF));
            let copies = copies.into_iter().find(|copies| is_called(copies, id));
            let is_first = copies.is_some_and(|copies| !seen.contains(&copies));
            seen.extend(copies);
            let may_stand = is_first || also.iter().any(|also| is_called(also, id));
            if self.wants(id) || !may_stand {
                left.push(*id);
            }
        }
        left
    }

    /// The first letters of a word: only while it is typed does it ask for more.
    fn typing(&self) -> Typing {
        match self.kind.as_str() {
            "prefix" | "typing" => Typing::InProgress,
            _ => Typing::Finished,
        }
    }
}

/// A number that depends on a text alone: FNV-1a.
fn number_of(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// What is in a file of pages and queries.
#[derive(Debug, Deserialize)]
struct Written {
    page: Vec<Note>,
    query: Vec<Case>,
}

fn written(file: &str) -> Result<Written> {
    toml::from_str(file).context("a file of pages and queries")
}

/// The same pages after some years: with those of `birdhouse-messy.toml`, and one with all the words of all of them.
pub fn messy_notes() -> Result<Vec<Note>> {
    let mut pages = notes()?;
    pages.extend(written(MESSY)?.page);
    let of_all = pages.iter().filter(|page| page.body.len() < 5_000);
    let lines = of_all.flat_map(|page| page.body.lines().chain([page.title.as_str()]));
    let mut lines: Vec<&str> = lines.filter(|line| !line.trim().is_empty()).collect();
    lines.sort_by_key(|line| number_of(line));
    lines.push(
        "Guide, status, summary, checklist, review, update, overview, report, comparison, manual.",
    );
    let everything = Note {
        id: "everything".to_owned(),
        above: Vec::new(),
        title: "Old notes, all of them".to_owned(),
        by: ASKER.to_owned(),
        day: "2025-01-01".to_owned(),
        tags: Vec::new(),
        other_names: Vec::new(),
        // What was code in one of them is none here.
        body: lines.join("\n\n").replace("```", ""),
        comments: Vec::new(),
        filler_lines: 0,
    };
    pages.push(everything);
    pages.sort_by_key(|note| number_of(&note.id));
    Ok(pages)
}

/// The messy pages with those of `birdhouse-regressions.toml`.
pub fn notes_with_regressions() -> Result<Vec<Note>> {
    let mut pages = messy_notes()?;
    pages.extend(written(REGRESSED)?.page);
    pages.sort_by_key(|note| number_of(&note.id));
    Ok(pages)
}

/// The queries that `tests/meaning/` asks, all of them held out. They are about the pages of [`first_notes`].
pub fn queries_for_meaning() -> Result<Vec<Case>> {
    let all: Vec<Case> = serde_json::from_str(MEANING).context("birdhouse-meaning.json")?;
    let held = |case| Case {
        half: Half::Held,
        ..case
    };
    Ok(all.into_iter().map(held).collect())
}

/// The tidy pages. Where they are in a list says nothing.
pub fn notes() -> Result<Vec<Note>> {
    let mut pages = first_notes()?;
    pages.extend(written(CASES)?.page);
    pages.sort_by_key(|note| number_of(&note.id));
    Ok(pages)
}

/// The pages that were there first, in the same order.
pub fn first_notes() -> Result<Vec<Note>> {
    #[derive(Deserialize)]
    struct Made {
        pages: Vec<Note>,
        /// The page and the name of each file in it.
        files: Vec<(String, String, String)>,
        /// The page and the words of each comment.
        comments: Vec<(String, String)>,
    }
    let Made {
        mut pages,
        files,
        comments,
    } = serde_json::from_str(PAGES).context("birdhouse-pages.json")?;
    for (page, name, _) in files {
        let page = pages.iter_mut().find(|note| note.id == page);
        page.context("a file of no page")?
            .body
            .push_str(&format!("\n\n{name}"));
    }
    for (page, said) in comments {
        let page = pages.iter_mut().find(|note| note.id == page);
        page.context("a comment on no page")?.comments.push(said);
    }
    pages.sort_by_key(|note| number_of(&note.id));
    Ok(pages)
}

/// All queries. Of each kind in each set, every second one by the number of its text is held out, but none that says that
/// something stays fixed: those were made by whoever has fixed it.
pub fn queries() -> Result<Vec<Case>> {
    let mut all: Vec<Case> = serde_json::from_str(QUERIES).context("birdhouse-queries.json")?;
    for (set, file) in [("cases", CASES), (MESS, MESSY), (REGRESSIONS, REGRESSED)] {
        let of_set = written(file)?.query.into_iter();
        all.extend(of_set.map(|case| Case {
            set: set.to_owned(),
            ..case
        }));
    }
    all.sort_by_key(|case| (case.set.clone(), case.kind.clone(), number_of(&case.text)));
    let mut seen: BTreeMap<(String, String), u64> = BTreeMap::new();
    for case in &mut all {
        let group = (case.set.clone(), case.kind.clone());
        // Which half has one more depends on the kind.
        let first = number_of(&group.1) % 2;
        let at = seen.entry(group).or_insert(first);
        case.half = if case.set == REGRESSIONS || at.is_multiple_of(2) {
            Half::Tune
        } else {
            Half::Held
        };
        *at += 1;
    }
    Ok(all)
}

/// Some of the pages in a workspace of their own, for the server and for the browser.
#[derive(Debug)]
pub struct Workspace {
    ids: Vec<String>,
    index: Index,
    known: Known,
    asker: Asker,
    titles: TitleIndex,
    is: Mess,
}

/// How tidy a workspace is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mess {
    Tidy,
    Messy,
    /// The messy one with the pages of `birdhouse-regressions.toml`.
    WithRegressions,
}

/// The sets whose queries are asked in the messy workspaces.
const MESS: &str = "messy";
pub(crate) const REGRESSIONS: &str = "regressions";

impl Mess {
    fn of_set(set: &str) -> Self {
        match set {
            MESS => Self::Messy,
            REGRESSIONS => Self::WithRegressions,
            _ => Self::Tidy,
        }
    }

    fn of_pages(notes: &[Note]) -> Self {
        let has = |id: &str| notes.iter().any(|note| note.id == id);
        match (has("everything"), has("workshop-log")) {
            (false, _) => Self::Tidy,
            (true, false) => Self::Messy,
            (true, true) => Self::WithRegressions,
        }
    }
}

/// What each entrance finds for one query, as places in the ids of its `Workspace`.
#[derive(Debug, Clone)]
pub struct Answers {
    pub route: Vec<Hit>,
    pub titles: Vec<Hit>,
    /// What the server says while the text is typed.
    pub live: Vec<Hit>,
    pub switcher: Vec<u32>,
}

impl Workspace {
    /// `more` are pages of nobody, with numbers after those of `notes`.
    pub fn new(notes: &[Note], more: impl IntoIterator<Item = Page>) -> Result<Self> {
        let places: BTreeMap<&str, u32> = (0..)
            .zip(notes)
            .map(|(number, note)| (note.id.as_str(), number))
            .collect();
        let mut ids: Vec<String> = notes.iter().map(|note| note.id.clone()).collect();
        let index = Index::in_memory()?;
        let mut writer = index.writer()?;
        let mut known = Known::asked_by(ASKER);
        let mut rows = Vec::new();
        for (number, note) in (0..).zip(notes) {
            let page = page(number, note)?;
            let above = note.above.last().and_then(|id| places.get(id.as_str()));
            rows.push(row(&page, note.other_names.clone(), above.copied()));
            let more = More {
                names: note.other_names.clone(),
                parent: above.copied(),
                tags: note.tags.clone(),
                comments: note.comments.clone(),
            };
            known.put(&mut writer, page, more)?;
        }
        for page in more {
            let page = Page {
                number: u32::try_from(ids.len())?,
                visits: None,
                favourite: false,
                ..page
            };
            rows.push(row(&page, Vec::new(), None));
            ids.push(format!("filler {}", page.number));
            known.put(&mut writer, page, More::default())?;
        }
        writer.commit()?;
        writer.close()?;
        let mut titles = TitleIndex::default();
        titles.replace(rows);
        let asker = known.ana();
        Ok(Self {
            ids,
            index,
            known,
            asker,
            titles,
            is: Mess::of_pages(notes),
        })
    }

    #[must_use]
    pub fn id(&self, number: u32) -> &str {
        let id = usize::try_from(number).ok().and_then(|at| self.ids.get(at));
        id.map_or("", String::as_str)
    }

    /// What whoever searches can read.
    pub fn readable(&self) -> Result<ReadableView> {
        let lists = lists_of_ana(zettel_index::Comments::Told);
        Ok(self.index.view(&lists, self.known.people())?)
    }

    fn server(&self, text: &str, typing: Typing) -> Result<Vec<Hit>> {
        let view = self.readable()?;
        let asked = (&Filters::default(), &self.asker);
        let rows = self.known.search_as(&view, asked, (text, typing), SHOWN)?;
        let hit = |row: crate::texts::Row| Hit {
            number: row.number,
            certainty: row.score.certainty(),
        };
        Ok(rows.into_iter().map(hit).collect())
    }

    pub fn ask(&self, case: &Case) -> Result<Answers> {
        let titles = self.titles.search(&case.text).into_iter().map(|hit| Hit {
            number: hit.number,
            certainty: hit.certainty,
        });
        let titles: Vec<Hit> = titles.collect();
        let live = self.server(&case.text, Typing::InProgress)?;
        Ok(Answers {
            route: self.server(&case.text, case.typing())?,
            switcher: shown(&titles, &live),
            titles,
            live,
        })
    }

    /// The ids of what an entrance has found.
    #[must_use]
    pub fn found(&self, answers: &Answers, entrance: Entrance) -> Vec<&str> {
        let ids = |hits: &[Hit]| hits.iter().map(|hit| self.id(hit.number)).collect();
        match entrance {
            Entrance::Route => ids(&answers.route),
            Entrance::Titles => ids(&answers.titles),
            Entrance::Switcher => answers.switcher.iter().map(|page| self.id(*page)).collect(),
        }
    }

    fn has_answer(&self, case: &Case) -> bool {
        self.ids.iter().any(|id| case.wants(id))
    }
}

/// What a page says, as the server keeps it for whoever searches.
pub fn text_of(note: &Note) -> Result<SearchText> {
    let filler = (0..note.filler_lines).map(|line| {
        format!("The price of item {line} stands beside the table of the next order.\n\n")
    });
    let body = filler.collect::<String>() + &note.body;
    let parsed = parse(&body, &Names::default())?;
    Ok(SearchText::of(&parsed.blocks))
}

fn page(number: u32, note: &Note) -> Result<Page> {
    let text = text_of(note)?;
    let blocks = text.lines().map(|line| Block {
        is_heading: line.kind == BlockKind::Heading,
        text: line.text.to_owned(),
    });
    let (year, month, day) = TODAY;
    let today = Date::from_calendar_date(year, month, day)?;
    let age = today - Date::parse(&note.day, &Iso8601::DATE)?;
    Ok(Page {
        number,
        workspace: 0,
        list: LIST_EVERYONE,
        title: note.title.clone(),
        blocks: blocks.collect(),
        author: note.by.clone(),
        age: age.as_seconds_f64() / 86_400.0,
        depth: u32::try_from(note.above.len())?,
        visits: None,
        favourite: false,
        written: None,
    })
}

fn row(page: &Page, names: Vec<String>, above: Option<u32>) -> TitleRow {
    TitleRow {
        number: page.number,
        title: page.title.clone(),
        names,
        age: Days::new(page.age),
        above,
    }
}

/// The pages in workspaces of about `size` each, with the pages above them.
fn parts(notes: &[Note], size: usize) -> Vec<Vec<Note>> {
    let part = |some: &[Note]| {
        let is_above = |note: &&Note| some.iter().any(|other| other.above.contains(&note.id));
        let is_in = |note: &&Note| some.iter().any(|other| other.id == note.id);
        let above = notes.iter().filter(|note| !is_in(note)).filter(is_above);
        some.iter().chain(above).cloned().collect()
    };
    notes.chunks(size).map(part).collect()
}

/// The first workspace that has an answer to a query, a messy one for those that are asked there.
pub fn workspace_for<'w>(workspaces: &'w [Workspace], case: &Case) -> Result<&'w Workspace> {
    let with_answer = |workspace: &&Workspace| {
        workspace.is == Mess::of_set(&case.set) && workspace.has_answer(case)
    };
    let workspace = workspaces.iter().find(with_answer);
    workspace.with_context(|| format!("nothing answers {:?}", case.text))
}

/// Asks every query in the first workspace that has an answer to it, and passes on what each entrance finds.
pub fn ask_all(
    workspaces: &[Workspace],
    mut visit: impl FnMut(&Workspace, &Case, &Answers),
) -> Result<Table> {
    let mut table = Table::default();
    for case in &queries()? {
        let workspace = workspace_for(workspaces, case)?;
        let answers = workspace.ask(case)?;
        for entrance in Entrance::ALL {
            table.add(case, entrance, &workspace.found(&answers, entrance));
        }
        visit(workspace, case, &answers);
    }
    Ok(table)
}

/// All pages, tidy and messy, each in one workspace, with `more` pages of nobody.
pub fn whole(more: &[Page]) -> Result<Vec<Workspace>> {
    let of = |notes: &[Note]| Workspace::new(notes, more.iter().cloned());
    Ok(vec![
        of(&notes()?)?,
        of(&messy_notes()?)?,
        of(&notes_with_regressions()?)?,
    ])
}

/// The same pages in workspaces of about `size` pages each.
pub fn small(size: usize) -> Result<Vec<Workspace>> {
    let mut parts = parts(&notes()?, size);
    // The mess is one of its size.
    parts.push(messy_notes()?);
    parts.push(notes_with_regressions()?);
    let of = |notes: &Vec<Note>| Workspace::new(notes, []);
    parts.iter().map(of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_query_has_an_answer_and_half_of_them_are_held_out() {
        let notes = notes_with_regressions().unwrap();
        let queries = queries().unwrap();
        for case in &queries {
            let also = case
                .also
                .iter()
                .map(|id| id.strip_prefix(ONE_OF).unwrap_or(id));
            for id in case.want.iter().map(String::as_str).chain(also) {
                let is_there = notes.iter().any(|note| is_called(id, &note.id));
                assert!(is_there, "{}: {id}", case.text);
            }
        }
        let judged = queries.iter().filter(|case| case.set != REGRESSIONS);
        let held = judged.clone().filter(|case| case.half == Half::Held);
        let (held, all) = (held.count(), judged.count());
        assert!(held.abs_diff(all - held) < 12, "{held} of {all}");
    }

    /// Another judgement after the ranking has changed is the easiest way to a good number. Each one stands here, and why in
    /// `README.md`.
    #[test]
    fn few_queries_are_judged_otherwise_than_at_first() {
        let queries = queries().unwrap();
        let otherwise = queries.iter().filter(|case| case.also_now.is_some());
        let otherwise: Vec<_> = otherwise.map(|case| case.text.as_str()).collect();
        assert_eq!(otherwise, ["opening checklist", "restart order"]);
    }

    #[test]
    fn a_star_stands_for_anything() {
        for (pattern, id, is_it) in [
            ("tm-2026-06-*", "tm-2026-06-08", true),
            ("j-*-2025-03-*", "j-m-2025-03-14", true),
            ("j-*-2025-03-*", "j-m-2025-04-03", false),
            ("ups", "ups", true),
            ("ups", "upset", false),
        ] {
            assert_eq!(is_called(pattern, id), is_it, "{pattern} {id}");
        }
    }
}
