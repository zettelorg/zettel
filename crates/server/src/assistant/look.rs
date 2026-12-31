//! What a model can look up: it searches pages, reads one, asks a database, and gets the tags.
//!
//! A model calls a page by the number that the server gave it, never by its id, so it can only read what it was
//! shown before. Whatever is said of a page is noted as given to the turn first (`RunningTurn::give`): what
//! the answer rests on is what was read, whatever the model says about it.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::{Value, json};
use zettel_ai::chat::{Call, CallResult, Tool, Went};
use zettel_api::{
    Day, IndexState, LiveOrTrashed, MarkdownBody, PageId, PageKind, PathStep, SearchHit,
    SearchReason, SearchResponse, SearchText, TagList, Timestamp, WorkspaceId,
};
use zettel_db::Db;
use zettel_db::assistant::{Lookup, RunningTurn};

use super::ask::ASK;
use super::ask_tool::tool as asks_a_database;
use super::inside::{ForPerson, NotRead, Piece, Read, ReadPage};
use super::rows::Beside;
use super::titles::Titles;

const SEARCH: &str = "search_pages";
const READ: &str = "read_page";
const TAGS: &str = "list_tags";

/// How many pages one search shows.
const FOUND: usize = 10;

/// The most that a mark such as ` [[s3]]` has, in bytes.
pub(super) const MARK: usize = 20;
/// The least room for the text of a page. With less a reading could end where it began, and is not begun.
pub(super) const LEAST_TEXT: usize = 64;
/// What stands for a link whose words have no room even at the beginning.
const TOO_LONG: &str = "(a link with words that have no room here)";
/// What is kept free for what is said at the end of a result.
const NOTE: usize = 400;

pub(super) fn tools() -> Vec<Tool> {
    let object = |properties: Value, required: Value| {
        json!({
            "type": "object", "properties": properties, "required": required,
            "additionalProperties": false,
        })
    };
    vec![
        Tool {
            name: SEARCH,
            about: "Finds pages by words in their title or text, and shows the mark, the title and a piece of each. \
                    Without words it lists the pages that were edited last.",
            input: object(
                json!({
                    "words": {
                        "type": "string",
                        "description": "A few words that the page would have in it, or a short question.",
                    },
                    "tag": { "type": "string", "description": "Only pages with this tag, from list_tags." },
                    "edited_from": {
                        "type": "string",
                        "description": "Only pages that were edited on this day or later, such as 2026-12-01.",
                    },
                }),
                json!([]),
            ),
        },
        Tool {
            name: READ,
            about: "Reads a page, by the number in its mark: 3 for [[s3]]. It gives its properties and its text as Markdown, and \
                    of a database the columns. A long page has \
                    several parts, and says so. Where one is cut it says how to read on.",
            input: object(
                json!({
                    "page": { "type": "integer", "description": "The number in the mark of the page." },
                    "part": { "type": "integer", "description": "Which part of a long page. The first one if left out." },
                    "from": {
                        "type": "integer",
                        "description": "Where to read on in a part that was cut: the number that stands at the cut.",
                    },
                }),
                json!(["page"]),
            ),
        },
        asks_a_database(),
        Tool {
            name: TAGS,
            about: "Lists the names of all tags.",
            input: object(json!({}), json!([])),
        },
    ]
}

/// Why nothing came of a call, in words for the model.
pub(super) struct Nothing(pub(super) String);

impl Nothing {
    pub(super) fn says(words: &str) -> Self {
        Self(words.to_owned())
    }

    pub(super) fn no_room() -> Self {
        Self::says("There is no room for a page any more. Answer with what you have.")
    }

    pub(super) fn enough() -> Self {
        Self::says("These are enough pages for one question.")
    }
}

impl From<NotRead> for Nothing {
    fn from(why: NotRead) -> Self {
        match why {
            NotRead::NotThere => Self::says("It is not there any more."),
            NotRead::Refused(words) => Self(words),
            NotRead::Failed => Self::says("This did not work. Answer with what you have."),
        }
    }
}

/// What is put down for the model, up to as much as there is room for. A page is noted as given only when what is said of it
/// is down here: nothing is the source of an answer that the model was never shown.
pub(super) struct Sheet {
    pub(super) text: String,
    most: usize,
}

impl Sheet {
    pub(super) fn new(most: usize) -> Self {
        Self {
            text: String::new(),
            most: most.saturating_sub(NOTE),
        }
    }

    pub(super) fn left(&self) -> usize {
        self.most.saturating_sub(self.text.len())
    }

    /// A word at the end about what is not here. There is always room for one.
    pub(super) fn note(&mut self, words: &str) {
        self.text += "\n(";
        self.text += words;
        self.text += ")\n";
    }
}

/// What a search does not show of what it found.
enum Rest {
    Nothing,
    More,
    /// The turn rests on as many pages as one may.
    TooMany,
}

impl Rest {
    /// What the model is told of it when so many pages are shown.
    fn words(&self, shown: usize) -> Option<String> {
        Some(match (self, shown) {
            (Self::Nothing, 0) => {
                "No page was found. Try other words, a synonym or fewer words.".to_owned()
            }
            (Self::Nothing, _) => return None,
            (Self::More, 0) => {
                "Pages were found, and there is no room for them. Answer with what you have.".to_owned()
            }
            (Self::More, _) => format!(
                "There are more pages than these {shown}. If the right one is not among them, search with more exact words."
            ),
            (Self::TooMany, _) => {
                "More pages were found, and these are enough for one question: read what you have, and answer."
                    .to_owned()
            }
        })
    }
}

/// Looks things up for one turn.
pub(super) struct Looking<'a> {
    pub(super) db: &'a Db,
    pub(super) person: &'a ForPerson,
    pub(super) workspace: WorkspaceId,
    pub(super) turn: &'a mut RunningTurn,
    /// The pages that the model knows from the earlier answers that it was given, by their numbers.
    pub(super) from_before: &'a [(u32, PageId)],
    /// How many bytes one result may have.
    pub(super) most: usize,
    /// Every page of which something was said, also again.
    pub(super) shown: &'a mut BTreeSet<PageId>,
    /// What they are called.
    pub(super) titles: &'a mut Titles,
    /// Which day it is for whoever asked.
    pub(super) today: Day,
}

impl Looking<'_> {
    pub(super) async fn call(&mut self, call: &Call) -> CallResult {
        let found = match call.name.as_str() {
            SEARCH => self.search(&call.input).await,
            READ => self.read(&call.input).await,
            ASK => self.ask(&call.input).await,
            TAGS => self.tags().await,
            _ => Err(Nothing::says("There is no such tool.")),
        };
        let (text, went) = match found {
            Ok(text) => (text, Went::Well),
            // It can have all columns of a database in it.
            Err(Nothing(why)) => (cut(why, self.most), Went::Wrong),
        };
        CallResult {
            id: call.id.clone(),
            text,
            went,
        }
    }

    async fn search(&mut self, input: &Value) -> Result<String, Nothing> {
        let words = said(input, "words").map(|words| {
            let words = words
                .chars()
                .take(SearchText::MAX_CHARS)
                .collect::<String>();
            SearchText::try_from(words)
        });
        let words = words.transpose();
        let words =
            words.map_err(|_error| Nothing::says("Search with words that show something."))?;
        let mut asked = json!({ "limit": FOUND });
        if let Some(words) = &words {
            asked["text"] = words.as_str().into();
        }
        if let Some(tag) = said(input, "tag") {
            asked["tags"] = json!([tag.trim_start_matches('#')]);
        }
        if let Some(day) = said(input, "edited_from") {
            asked["edited_from"] = day.into();
        }
        self.turn.look_up(match words {
            Some(words) => Lookup::Search { words },
            None => Lookup::Recent,
        });
        let found = self.person.search(self.workspace, "/search", &asked).await;
        let found: Read<SearchResponse> = found?;
        Ok(self.hits(&found))
    }

    /// The pages that were found, the best first, and what is to know of those that are not here.
    fn hits(&mut self, found: &Read<SearchResponse>) -> String {
        let mut sheet = Sheet::new(self.most);
        let mut shown = 0_usize;
        let mut rest = match found.answer().next {
            Some(_) => Rest::More,
            None => Rest::Nothing,
        };
        for (page, hit) in found.hits() {
            let lines = about_hit(hit);
            // The best are first, so whatever comes after one without room is left out as well.
            if lines.len() + MARK > sheet.left() {
                rest = Rest::More;
                break;
            }
            let Some(number) = self.give(page, hit.title.as_str()) else {
                rest = Rest::TooMany;
                break;
            };
            shown += 1;
            let _always_fits = write!(sheet.text, "[[s{number}]] {lines}");
        }
        if let Some(words) = rest.words(shown) {
            sheet.note(&words);
        }
        match found.answer().index {
            IndexState::Ready => {}
            IndexState::Building => sheet.note(
                "The search is still being built, so pages can be missing here. Say so if you do not find what was asked.",
            ),
        }
        sheet.text
    }

    async fn read(&mut self, input: &Value) -> Result<String, Nothing> {
        let page = number(&input["page"]).and_then(|number| self.known(number));
        let page = page.ok_or_else(|| {
            Nothing::says(
                "No page has this number here. Search first, and take a number from what it shows.",
            )
        })?;
        self.turn.look_up(Lookup::Page { page });
        let part = number(&input["part"]).unwrap_or(1).max(1);
        let from = number(&input["from"]).and_then(|from| usize::try_from(from).ok());
        let path = format!("/pages/{}/markdown?part={part}", page.0);
        let read: Read<MarkdownBody> = self.person.get(self.workspace, &path).await?;
        if read.answer().state == LiveOrTrashed::Trashed {
            return Err(NotRead::NotThere.into());
        }
        // The first part says what the page is beside its text.
        let beside = if part == 1 && from.is_none_or(|from| from == 0) {
            Some(self.beside(read.page().id()).await?)
        } else {
            None
        };
        let above = read.above().map(|(page, _)| page.id());
        let mut named = read.linked();
        named.extend(above);
        named.extend(beside.iter().flat_map(Beside::linked));
        let there = self.there(&named).await?;
        let about = about_body(read.answer(), part);
        let mut sheet = Sheet::new(self.most);
        if about.len() + MARK + LEAST_TEXT > sheet.left() {
            return Err(Nothing::no_room());
        }
        let number = self.give(read.page(), read.answer().title.as_str());
        let number = number.ok_or_else(Nothing::enough)?;
        let _always_fits = write!(sheet.text, "[[s{number}]] {about}");
        if let Some(beside) = &beside {
            self.say_beside(&read, beside, &there, &mut sheet);
        }
        sheet.text.push('\n');
        let is_database = beside.as_ref().is_some_and(Beside::is_database);
        let cut = self.with_marks(&read, from.unwrap_or(0), &there, &mut sheet);
        if let Some(at) = cut {
            sheet.note(&format!(
                "Cut here: there is no room for more at once. Read on with page {number}, part {part}, from {at}."
            ));
        } else if part >= u32::from(read.answer().parts.get()) && !is_database {
            self.below(&read, &mut sheet);
        }
        Ok(sheet.text)
    }

    /// Those of these pages that the model may be told of by another one.
    pub(super) async fn there(
        &self,
        named: &BTreeSet<PageId>,
    ) -> Result<BTreeSet<PageId>, Nothing> {
        let there = self.db.pages_for_ai_turn(self.turn, named).await;
        there.map_err(|error| {
            tracing::warn!(%error, "nobody can say which pages the assistant may be told of");
            Nothing::from(NotRead::Failed)
        })
    }

    /// A page that the model was shown.
    pub(super) fn known(&self, number: u32) -> Option<PageId> {
        let mut before = self.from_before.iter();
        self.turn.cited(number).or_else(|| {
            before
                .find(|(known, _)| *known == number)
                .map(|(_, page)| *page)
        })
    }

    /// The text of a page `from` a place in it, with the mark of each page that it links to in the place of its address: the
    /// model learns the title of that page, and can read it by its number. Of a page that is not `there` for the
    /// assistant it gets the words of the link, and nothing that it could ask for. Says where the text is cut, if it is.
    fn with_marks(
        &mut self,
        body: &Read<MarkdownBody>,
        from: usize,
        there: &BTreeSet<PageId>,
        sheet: &mut Sheet,
    ) -> Option<usize> {
        for (nth, piece) in body.pieces(from).into_iter().enumerate() {
            let Piece { text, at, page } = piece;
            match fits(piece, nth == 0, sheet.left()) {
                Fits::Whole => {}
                Fits::UpTo(kept) => {
                    sheet.text += &text[..kept];
                    return Some(at + kept);
                }
                Fits::NotEvenAlone => {
                    sheet.text += TOO_LONG;
                    continue;
                }
            }
            sheet.text += text;
            let Some(page) = page.filter(|page| there.contains(&page.id())) else {
                continue;
            };
            if let Some(number) = self.give_aside(page, None) {
                let _always_fits = write!(sheet.text, " [[s{number}]]");
            } else if let Some(words) = opening(text) {
                // The turn rests on as many pages as others may name, so nothing is said of this one.
                sheet.text.truncate(sheet.text.len() - (text.len() - words));
                sheet.text += "(another page)";
            }
        }
        None
    }

    /// The pages below one, as many as there is room for.
    fn below(&mut self, read: &Read<MarkdownBody>, sheet: &mut Sheet) {
        let mut lines = String::new();
        let mut shown = 0_u16;
        for (page, below) in read.below() {
            let title = titled(below.title.as_str());
            if lines.len() + title.len() + MARK + 1 > sheet.left() {
                break;
            }
            let Some(number) = self.give_aside(page, Some(below.title.as_str())) else {
                break;
            };
            shown += 1;
            let _always_fits = writeln!(lines, "[[s{number}]] {title}");
        }
        let count = read.answer().subpages.count.get();
        if count > 0 {
            sheet.note(&format!("Pages below this one: {shown} of {count}"));
            sheet.text += &lines;
        }
    }

    /// The only way from something that was read to a source of the answer.
    pub(super) fn give(&mut self, page: ReadPage, title: &str) -> Option<u32> {
        self.shown.insert(page.id());
        self.titles.note(page.id(), title);
        self.turn.give(page.id())
    }

    /// The same for a page that another one names, by its title or in words of its own.
    pub(super) fn give_aside(&mut self, page: ReadPage, title: Option<&str>) -> Option<u32> {
        self.shown.insert(page.id());
        if let Some(title) = title {
            self.titles.note(page.id(), title);
        }
        self.turn.give_aside(page.id())
    }

    async fn tags(&mut self) -> Result<String, Nothing> {
        self.turn.look_up(Lookup::Tags);
        let tags: Read<TagList> = self.person.get(self.workspace, "/tags").await?;
        let names: Vec<_> = tags
            .answer()
            .items
            .iter()
            .map(|tag| tag.name.as_str())
            .collect();
        Ok(if names.is_empty() {
            "There are no tags.".to_owned()
        } else {
            cut(names.join("\n"), self.most)
        })
    }
}

/// How much of a piece of a text has room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fits {
    Whole,
    /// So many bytes. Whoever reads on begins there.
    UpTo(usize),
    /// Nothing is before the words of a link, and they have no room: whoever read on from here would come here again.
    NotEvenAlone,
}

/// A reading that begins with at least [`LEAST_TEXT`] always comes further than where it began.
pub(super) fn fits(piece: Piece<'_>, is_first: bool, left: usize) -> Fits {
    let Piece { text, page, .. } = piece;
    if text.len() + MARK <= left {
        return Fits::Whole;
    }
    // The words of a link are the title of its page: all of them are there, with its mark, or none.
    let whole = page.and_then(|_| opening(text)).unwrap_or(text.len());
    if whole == 0 && is_first {
        return Fits::NotEvenAlone;
    }
    Fits::UpTo(text.floor_char_boundary(whole.min(left)))
}

/// What a page is called for a model.
pub(super) fn titled(title: &str) -> &str {
    Some(title)
        .filter(|title| !title.is_empty())
        .unwrap_or("(without a title)")
}

/// The lines that a page begins with, behind its mark. Of what is above it only the space is named: a page there is one that
/// the model is told nothing of.
fn about(title: &str, path: &[PathStep], edited: Timestamp) -> String {
    let mut about = format!("{}\n", titled(title));
    let space = path.iter().find_map(|step| match step {
        PathStep::Space { name } => Some(name.as_str()),
        PathStep::Page { .. } | PathStep::Hidden => None,
    });
    let day = time::OffsetDateTime::from(edited).date();
    let _always_fits = match space {
        Some(space) => writeln!(about, "Space: {space}. Edited: {day}"),
        None => writeln!(about, "Edited: {day}"),
    };
    about
}

/// A page that was found: its title, where and how old it is, and the piece that fits. All that a search says of a page is
/// made into words here and nowhere else.
fn about_hit(hit: &SearchHit) -> String {
    let mut lines = about(hit.title.as_str(), &hit.path, hit.updated_at);
    match hit.kind {
        PageKind::Database => {
            let _always_fits = writeln!(lines, "A database: read it for its columns.");
        }
        PageKind::Page => {}
    }
    match &hit.reason {
        SearchReason::Without { words } => {
            let _always_fits = writeln!(lines, "Not on this page: {}", words.join(", "));
        }
        SearchReason::ByMeaning => {
            lines += "Found by meaning: read it before you rely on it.\n";
        }
        SearchReason::AsTyped | SearchReason::Respelled => {}
    }
    if let Some(heading) = hit.snippet.as_ref().and_then(|it| it.heading.as_deref()) {
        let _always_fits = writeln!(lines, "Under the heading: {heading}");
    }
    let snippet = hit.snippet.iter().flat_map(|snippet| &snippet.parts);
    let snippet: String = snippet.map(|part| part.text.as_str()).collect();
    let snippet = snippet.split_whitespace().collect::<Vec<_>>().join(" ");
    if !snippet.is_empty() {
        let _always_fits = writeln!(lines, "… {snippet} …");
    }
    lines.push('\n');
    lines
}

/// What stands before the text of a page.
fn about_body(body: &MarkdownBody, part: u32) -> String {
    let mut lines = about(body.title.as_str(), &body.path, body.edited_at);
    if !body.tags.is_empty() {
        let tags: Vec<_> = body.tags.iter().map(|tag| tag.as_str()).collect();
        let _always_fits = writeln!(lines, "Tags: {}", tags.join(", "));
    }
    let parts = u32::from(body.parts.get());
    if parts > 1 {
        let _always_fits = writeln!(lines, "This is part {part} of {parts}.");
    }
    lines
}

/// Where the words of a link begin at whose end `text` stops: `[Rent]` in `See [Rent]`.
fn opening(text: &str) -> Option<usize> {
    let is_written_out = |at: usize| {
        let before = text[..at].bytes().rev();
        before.take_while(|byte| *byte == b'\\').count() % 2 == 1
    };
    let mut places = text.rmatch_indices('[').map(|(at, _)| at);
    places.find(|at| !is_written_out(*at))
}

/// A text among the arguments that says something.
fn said<'a>(input: &'a Value, name: &str) -> Option<&'a str> {
    let text = input[name].as_str().map(str::trim);
    text.filter(|text| !text.is_empty())
}

/// A number, however a model writes it: `3`, `"3"`, `"s3"` or `"[[s3]]"`, and nothing else that has a digit in it.
pub(super) fn number(value: &Value) -> Option<u32> {
    if let Some(number) = value.as_u64() {
        return u32::try_from(number).ok();
    }
    let mark = value.as_str()?.trim();
    let mark = mark
        .strip_prefix("[[")
        .and_then(|mark| mark.strip_suffix("]]"))
        .unwrap_or(mark);
    let digits = mark.strip_prefix('s').unwrap_or(mark);
    let is_number = digits.bytes().all(|byte| byte.is_ascii_digit());
    digits.parse().ok().filter(|_| is_number)
}

/// `text` with at most so many bytes, and a word about it if that is not all.
fn cut(text: String, most: usize) -> String {
    if text.len() <= most {
        return text;
    }
    let end = text.floor_char_boundary(most);
    format!("{}\n(Cut here: there is no room for more.)", &text[..end])
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
