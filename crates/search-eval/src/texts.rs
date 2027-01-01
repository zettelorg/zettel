//! The search of the server over an invented workspace, asked as Ana. What the server asks the database is
//! looked up in memory here.

use std::collections::{BTreeMap, HashMap};

use anyhow::Result;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zettel_api::{AccessListId, PageId, SpaceId, UserId};
use zettel_find::constants::FULL;
use zettel_find::{
    Authorship, Content, Days, Favourite, FoundBy, Hit, Judged, Score, Standing, Step, Title,
    Typing, Visits, best_name, copies_last,
};
use zettel_index::{
    Asker, Broken, Candidate, Comments, Filters, Index, Judges, OwnPage, People, ReadableLists,
    ReadableView, Respelling, Tag, Version, Which, Writer, ranked,
};
use zettel_text::{BlockKind, title_words};

use crate::corpus::{LISTS, Page, ana_can_read};

/// How many results a search shows at once.
pub const SHOWN: usize = FULL;
/// Who searches in the invented workspace of any size.
const ANA: &str = "ana";

/// What the database knows of the pages, without their texts.
#[derive(Debug)]
pub struct Known {
    /// The name of whoever searches.
    asker: String,
    pages: BTreeMap<u32, Page>,
    more: BTreeMap<u32, More>,
    authors: BTreeMap<String, UserId>,
}

impl Default for Known {
    fn default() -> Self {
        Self::asked_by(ANA)
    }
}

/// What few of the invented pages have.
#[derive(Debug, Clone, Default)]
pub struct More {
    pub names: Vec<String>,
    /// The number of the page that it is in.
    pub parent: Option<u32>,
    pub tags: Vec<String>,
    pub comments: Vec<String>,
}

/// A result.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub number: u32,
    pub score: Score,
    pub respelled: Vec<Respelling>,
}

fn id(kind: u16, number: u32) -> Uuid {
    Uuid::from_fields(number, kind, 0, &[0; 8])
}

/// The id of a page. They are in the order of the numbers.
#[must_use]
pub fn page_id(number: u32) -> PageId {
    PageId(id(1, number))
}

#[must_use]
pub fn number_of(page: PageId) -> u32 {
    page.0.as_fields().0
}

#[must_use]
pub fn list_id(list: u32) -> AccessListId {
    AccessListId(id(2, list))
}

/// The lists that Ana can read.
#[must_use]
pub fn lists_of_ana(comments: Comments) -> ReadableLists {
    ReadableLists::new(
        (0..LISTS).filter(|list| ana_can_read(*list)).map(list_id),
        comments,
    )
}

/// The day on which all pages have their age.
fn today() -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH + Duration::days(20_000)
}

impl Known {
    /// Nothing yet, for somebody who will search.
    #[must_use]
    pub fn asked_by(asker: &str) -> Self {
        Self {
            asker: asker.to_owned(),
            pages: BTreeMap::new(),
            more: BTreeMap::new(),
            authors: BTreeMap::new(),
        }
    }

    /// Puts a page into an index, and remembers what the database would know.
    pub fn put(&mut self, writer: &mut Writer, mut page: Page, more: More) -> Result<()> {
        let blocks = page.blocks.iter().map(|block| zettel_text::Block {
            kind: if block.is_heading {
                BlockKind::Heading
            } else {
                BlockKind::Text
            },
            text: &block.text,
        });
        let tags = (0..).zip(&more.tags);
        let tags = tags.map(|(number, name)| (Tag(id(6, number)), name.as_str()));
        let edited = today() - Duration::seconds_f64(page.age * 86_400.0);
        writer.put(&zettel_index::Page {
            id: page_id(page.number),
            version: Version(id(3, page.number)),
            list: list_id(page.list),
            space: SpaceId(id(4, page.list % 7)),
            author: Some(self.author(&page.author)),
            parent: more.parent.map(page_id),
            tags: &tags.collect::<Vec<_>>(),
            comments: &more.comments.iter().map(String::as_str).collect::<Vec<_>>(),
            comments_given: zettel_index::Coverage::Whole,
            edited: edited.into(),
            created: edited.into(),
            title: &page.title,
            names: &more.names,
            body: &blocks.collect::<Vec<_>>(),
        })?;
        page.blocks = Vec::new();
        self.more.insert(page.number, more);
        self.pages.insert(page.number, page);
        Ok(())
    }

    fn author(&mut self, name: &str) -> UserId {
        if let Some(author) = self.authors.get(name) {
            return *author;
        }
        let number = self.authors.len();
        let author = UserId(id(5, u32::try_from(number).unwrap_or(u32::MAX)));
        self.authors.insert(name.to_owned(), author);
        author
    }

    /// The members of the workspace.
    #[must_use]
    pub fn people(&self) -> People {
        People::new(
            self.authors
                .iter()
                .map(|(name, user)| (*user, name.as_str())),
        )
    }

    /// Whoever searches, with the pages that they opened and marked.
    #[must_use]
    pub fn ana(&self) -> Asker {
        let own = self.pages.values().filter_map(|page| {
            let own = OwnPage {
                visits: visits(page),
                favourite: favourite(page),
            };
            let is_own = own.visits.is_some() || page.favourite;
            is_own.then(|| (page_id(page.number), own))
        });
        Asker {
            user: self
                .authors
                .get(&self.asker)
                .copied()
                .unwrap_or(UserId(Uuid::nil())),
            now: today().into(),
            own: own.collect(),
        }
    }

    fn judge(&self, step: &Step, candidate: &Candidate) -> Option<(Judged, FoundBy)> {
        let number = number_of(candidate.page);
        let page = self
            .pages
            .get(&number)
            .filter(|page| ana_can_read(page.list))?;
        let standing = Standing {
            age: Days::new(page.age),
            visits: visits(page),
            favourite: favourite(page),
            author: if page.author == self.asker {
                Authorship::Own
            } else {
                Authorship::Other
            },
            depth: u8::try_from(page.depth).unwrap_or(u8::MAX),
        };
        let names = self.more.get(&number).map(|more| &more.names);
        let names = names.into_iter().flatten().enumerate();
        let names = names.map(|(at, name)| (FoundBy::Name(at), name));
        let called = std::iter::once((FoundBy::Title, &page.title)).chain(names);
        best_name(called.filter_map(|(by, name)| {
            let words = title_words(name);
            let texts: Vec<_> = words
                .words
                .iter()
                .map(zettel_text::TitleWord::text)
                .collect();
            let joined = words.joined.iter();
            let joined: Vec<_> = joined
                .map(|one| (one.text.as_str(), one.words.clone()))
                .collect();
            let title = Title {
                words: &texts,
                joined: &joined,
                accented: &words.accented(name),
            };
            let page = (candidate.body.as_ref(), candidate.above);
            Some((step.judge(name, title, page, standing)?, by))
        }))
    }

    /// Searches as the server does, and gives the first `most` results.
    pub fn search(
        &self,
        view: &ReadableView,
        asked: (&Filters, &Asker),
        text: &str,
        most: usize,
    ) -> Result<Vec<Row>> {
        self.search_as(view, asked, (text, Typing::InProgress), most)
    }

    /// The same for a text that is still being typed, or is not.
    pub fn search_as(
        &self,
        view: &ReadableView,
        (filters, asker): (&Filters, &Asker),
        (text, typing): (&str, Typing),
        most: usize,
    ) -> Result<Vec<Row>> {
        let mut search = view.search(text, typing, filters, asker)?;
        let mut judge = Judge {
            known: self,
            found: HashMap::new(),
        };
        let ranked = ranked(&mut search, Which::First, &mut judge)?;
        let hits = ranked.found.best(most, |_| true).map(|(hit, _)| hit);
        let hits: Vec<Hit<PageId>> = hits.collect();
        // As the server does, which gives them in parts.
        let ordered = hits.chunks(FULL).flat_map(|part| {
            let content = |hit: &Hit<PageId>| judge.found.get(&hit.key).and_then(|it| it.1);
            copies_last(part.to_vec(), |hit| (hit.whole, content(hit)))
        });
        let rows = ordered.map(|hit| Row {
            number: number_of(hit.key),
            score: hit.score,
            respelled: judge
                .found
                .get(&hit.key)
                .map(|it| it.0.clone())
                .unwrap_or_default(),
        });
        Ok(rows.collect())
    }
}

/// What stands in for the database, with what is to be remembered of each page: the words that were read for others, and
/// what makes it a copy.
struct Judge<'k> {
    known: &'k Known,
    found: HashMap<PageId, (Vec<Respelling>, Option<Content>)>,
}

impl Judges for Judge<'_> {
    type Stop = Broken;

    fn prepare(&mut self, _: &[PageId]) -> Result<(), Broken> {
        Ok(())
    }

    fn judge(&mut self, step: &Step, candidate: Candidate) -> Option<(Judged, FoundBy)> {
        let judged = self.known.judge(step, &candidate)?;
        let Candidate {
            page,
            respelled,
            content,
            ..
        } = candidate;
        self.found.entry(page).or_insert((respelled, content));
        Some(judged)
    }
}

fn visits(page: &Page) -> Option<Visits> {
    let (visits, since) = page.visits?;
    Some(Visits::new(f64::from(visits), Days::new(since)))
}

fn favourite(page: &Page) -> Favourite {
    if page.favourite {
        Favourite::Yes
    } else {
        Favourite::No
    }
}

/// An index in memory with these pages, and what the database knows of them.
pub fn in_memory(pages: impl IntoIterator<Item = Page>) -> Result<(Index, Known)> {
    let index = Index::in_memory()?;
    let mut writer = index.writer()?;
    let mut known = Known::default();
    for page in pages {
        known.put(&mut writer, page, More::default())?;
    }
    writer.commit()?;
    writer.close()?;
    Ok((index, known))
}
