//! What a model can look up: it searches pages, reads one, and gets the tags.
//!
//! A model calls a page by the number that the server gave it, never by its id, so it can only read what it was
//! shown before. Whatever is said of a page is noted as given to the turn first (`RunningTurn::give`): what
//! the answer rests on is what was read, whatever the model says about it.

use std::fmt::Write as _;

use serde_json::{Value, json};
use zettel_ai::chat::{Call, CallResult, Tool, Went};
use zettel_api::{
    LiveOrTrashed, MarkdownBody, PageId, PathStep, SearchHit, SearchResponse, SearchText, TagList,
    Timestamp, WorkspaceId,
};
use zettel_db::assistant::{Lookup, RunningTurn};

use super::inside::{ForPerson, NotRead, Read, ReadPage};

const SEARCH: &str = "search_pages";
const READ: &str = "read_page";
const TAGS: &str = "list_tags";

/// How many pages one search shows.
const FOUND: usize = 10;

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
                        "description": "A few words that the page would have in it, not a whole question.",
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
            about: "Reads the text of a page as Markdown, by the number in its mark: 3 for [[s3]]. A long page has \
                    several parts, and says so.",
            input: object(
                json!({
                    "page": { "type": "integer", "description": "The number in the mark of the page." },
                    "part": { "type": "integer", "description": "Which part of a long page. The first one if left out." },
                }),
                json!(["page"]),
            ),
        },
        Tool {
            name: TAGS,
            about: "Lists the names of all tags.",
            input: object(json!({}), json!([])),
        },
    ]
}

/// Why nothing came of a call, in words for the model.
struct Nothing(String);

impl Nothing {
    fn says(words: &str) -> Self {
        Self(words.to_owned())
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

/// Looks things up for one turn.
pub(super) struct Looking<'a> {
    pub(super) person: &'a ForPerson,
    pub(super) workspace: WorkspaceId,
    pub(super) turn: &'a mut RunningTurn,
    /// The pages that the model knows from the earlier answers that it was given, by their numbers.
    pub(super) from_before: &'a [(u32, PageId)],
    /// How many bytes one result may have.
    pub(super) most: usize,
}

impl Looking<'_> {
    pub(super) async fn call(&mut self, call: &Call) -> CallResult {
        let found = match call.name.as_str() {
            SEARCH => self.search(&call.input).await,
            READ => self.read(&call.input).await,
            TAGS => self.tags().await,
            _ => Err(Nothing::says("There is no such tool.")),
        };
        let (text, went) = match found {
            Ok(text) => (text, Went::Well),
            Err(Nothing(why)) => (why, Went::Wrong),
        };
        CallResult {
            id: call.id.clone(),
            text: cut(text, self.most),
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
        let pages: String = (found.hits())
            .filter_map(|(page, hit)| self.hit(page, hit))
            .collect();
        Ok(if pages.is_empty() {
            "No page was found.".to_owned()
        } else {
            pages
        })
    }

    /// A page that was found: its mark and title, where and how old it is, and the piece that fits.
    fn hit(&mut self, page: ReadPage, hit: &SearchHit) -> Option<String> {
        let number = self.give(page)?;
        let about = about(number, hit.title.as_str(), &hit.path, hit.updated_at);
        let snippet = hit.snippet.iter().flat_map(|snippet| &snippet.parts);
        let snippet: String = snippet.map(|part| part.text.as_str()).collect();
        let snippet = snippet.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(match snippet.is_empty() {
            true => format!("{about}\n"),
            false => format!("{about}… {snippet} …\n\n"),
        })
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
        let path = format!("/pages/{}/markdown?part={part}", page.0);
        let read: Read<MarkdownBody> = self.person.get(self.workspace, &path).await?;
        let body = read.answer();
        if body.state == LiveOrTrashed::Trashed {
            return Err(NotRead::NotThere.into());
        }
        let number = self.give(read.page());
        let number =
            number.ok_or_else(|| Nothing::says("These are enough pages for one question."))?;
        let mut text = about(number, body.title.as_str(), &body.path, body.edited_at);
        if !body.tags.is_empty() {
            let tags: Vec<_> = body.tags.iter().map(|tag| tag.as_str()).collect();
            let _always_fits = writeln!(text, "Tags: {}", tags.join(", "));
        }
        let parts = u32::from(body.parts.get());
        if parts > 1 {
            let _always_fits = writeln!(text, "This is part {part} of {parts}.");
        }
        text.push('\n');
        text += &self.with_marks(&read);
        for (page, below) in read.below() {
            // Beyond what one turn may be given nothing more is said.
            let Some(number) = self.give(page) else {
                break;
            };
            let _always_fits = write!(
                text,
                "\nPage below this one: [[s{number}]] {}",
                below.title.as_str()
            );
        }
        Ok(text)
    }

    /// A page that the model was shown.
    fn known(&self, number: u32) -> Option<PageId> {
        let mut before = self.from_before.iter();
        self.turn.cited(number).or_else(|| {
            before
                .find(|(known, _)| *known == number)
                .map(|(_, page)| *page)
        })
    }

    /// The text of a page with the mark of each page that it links to in the place of its address: the model learns
    /// the title of that page, and can read it by its number. Where a turn may be given no more pages the text
    /// ends.
    fn with_marks(&mut self, body: &Read<MarkdownBody>) -> String {
        let (pieces, rest) = body.pieces();
        let mut text = String::new();
        for (before, page) in pieces {
            let Some(number) = self.give(page) else {
                let line = before.rfind('\n').unwrap_or(0);
                text += &before[..line];
                text += "\n(The rest is not shown: these are enough pages for one question.)";
                return text;
            };
            let _always_fits = write!(text, "{before} [[s{number}]]");
        }
        text + rest
    }

    /// The only way from something that was read to a source of the answer.
    fn give(&mut self, page: ReadPage) -> Option<u32> {
        self.turn.give(page.id())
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
            names.join("\n")
        })
    }
}

/// The lines that a page begins with. Of what is above it only the space is named: a page there is one that the
/// model is told nothing of.
fn about(number: u32, title: &str, path: &[PathStep], edited: Timestamp) -> String {
    let title = Some(title).filter(|title| !title.is_empty());
    let title = title.unwrap_or("(without a title)");
    let mut about = format!("[[s{number}]] {title}\n");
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

/// A text among the arguments that says something.
fn said<'a>(input: &'a Value, name: &str) -> Option<&'a str> {
    let text = input[name].as_str().map(str::trim);
    text.filter(|text| !text.is_empty())
}

/// A number, however a model writes it: `3`, `"3"`, `"s3"` or `"[[s3]]"`.
fn number(value: &Value) -> Option<u32> {
    if let Some(number) = value.as_u64() {
        return u32::try_from(number).ok();
    }
    let digits = value.as_str()?;
    let digits = digits.trim_matches(|c: char| !c.is_ascii_digit());
    digits.parse().ok()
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
