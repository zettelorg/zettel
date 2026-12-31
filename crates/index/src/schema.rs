//! What is written down for a page, field by field: words, numbers and ids. Titles and texts for display come
//! from the database.

use std::collections::BTreeSet;

use tantivy::Term;
use tantivy::schema::{
    BytesOptions, FAST, Field, IndexRecordOption, Schema, TantivyDocument, TextFieldIndexing,
    TextOptions,
};
use uuid::Uuid;
use zettel_find::constants::COMPOUND_WORD;
use zettel_text::{
    Block, BlockKind, Place, TitleWord, initials, initials_token, is_word_token, page_tokens,
    title_words,
};

use crate::bounds::{Counted, Coverage, within};
use crate::columns::{NOWHERE, key_of};
use crate::content::content_of;
use crate::edition::Edition;
use crate::listed::ListCode;
use crate::page::Page;
use crate::starts::starts;
use crate::tokens::{BY_LIST, Encoder, NAME, by_list};

/// The version of what this module writes. Bump it with every change to that; all indexes are then built
/// again. A new version of Tantivy or of the analyzer does the same by itself.
pub const INDEX_FORMAT: u32 = 5;

/// The longest name that is stored in one piece, in bytes. It is far longer than a title can be.
const LONGEST_NAME: usize = 4_096;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Fields {
    /// The page's id, to replace it.
    pub(crate) page: Field,
    pub(crate) list: Field,
    pub(crate) space: Field,
    pub(crate) author: Field,
    pub(crate) tag: Field,
    /// Whether this is a page with its comments or without them, if it has any: see [`Edition`].
    pub(crate) edition: Field,
    /// Each name of the page, its words in one piece.
    pub(crate) called: Field,
    /// The words of the title and of the other names.
    pub(crate) title: Field,
    /// All words: title, names, tags, headings, text and comments. So a query can have some here and some there.
    pub(crate) text: Field,
    /// The words of the headings once more, and those of the names of tags and of the comments: where a word is says how
    /// much the page is about it.
    pub(crate) headings: Field,
    pub(crate) tagged: Field,
    pub(crate) comments: Field,
    /// The first letters of these words, see [`crate::starts`].
    pub(crate) starts: Field,
    /// The words of the text, and those inside names, by list, see [`crate::listed`].
    pub(crate) vocabulary: Field,
    /// Its long words, each from its last letter to its first, by list. In a language such as German most long
    /// words end with the one that says what they are.
    pub(crate) endings: Field,
    /// The words of the titles, likewise.
    pub(crate) title_vocabulary: Field,
    numbers: Numbers<Field>,
}

/// The numbers that a page has. An id is two of them, so that two pages are compared without looking
/// anything up.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Numbers<T> {
    pub(crate) page: [T; 2],
    /// The page that it is in, or [`NOWHERE`].
    pub(crate) parent: [T; 2],
    pub(crate) version: [T; 2],
    pub(crate) edited: T,
    pub(crate) created: T,
    /// The length of the text, without the title.
    pub(crate) words: T,
    /// The place of the last word before it, which is one of the title, of another name or of a tag.
    pub(crate) before_text: T,
    /// The length of the shortest of the page's names.
    pub(crate) named: T,
    /// 1 if only a part of the page is indexed.
    pub(crate) in_part: T,
    /// See [`content_of`].
    pub(crate) content: T,
}

/// What the numbers are called.
pub(crate) const NUMBERS: Numbers<&str> = Numbers {
    page: ["page_high", "page_low"],
    parent: ["parent_high", "parent_low"],
    version: ["version_high", "version_low"],
    edited: "edited",
    created: "created",
    words: "words",
    before_text: "before_text",
    named: "named",
    in_part: "in_part",
    content: "content",
};

pub(crate) fn schema() -> (Schema, Fields) {
    let mut schema = Schema::builder();
    let words_with = |tokenizer, option| {
        let indexing = TextFieldIndexing::default()
            .set_tokenizer(tokenizer)
            .set_fieldnorms(false)
            .set_index_option(option);
        TextOptions::default().set_indexing_options(indexing)
    };
    let words = |option| words_with(NAME, option);
    let placed = IndexRecordOption::WithFreqsAndPositions;
    let id = || BytesOptions::default().set_indexed();
    let fields = Fields {
        page: schema.add_bytes_field("page", id()),
        list: schema.add_bytes_field("list", id()),
        space: schema.add_bytes_field("space", id()),
        author: schema.add_bytes_field("author", id()),
        tag: schema.add_bytes_field("tag", id()),
        edition: schema.add_bytes_field("edition", id()),
        called: schema.add_bytes_field("called", id()),
        title: schema.add_text_field("title", words(placed)),
        text: schema.add_text_field("text", words(placed)),
        headings: schema.add_text_field("headings", words(placed)),
        tagged: schema.add_text_field("tagged", words(placed)),
        comments: schema.add_text_field("comments", words(placed)),
        starts: schema.add_text_field("starts", words(IndexRecordOption::WithFreqs)),
        vocabulary: schema.add_text_field(
            "vocabulary",
            words_with(BY_LIST, IndexRecordOption::WithFreqs),
        ),
        endings: schema
            .add_text_field("endings", words_with(BY_LIST, IndexRecordOption::WithFreqs)),
        title_vocabulary: schema.add_text_field(
            "title_vocabulary",
            words_with(BY_LIST, IndexRecordOption::Basic),
        ),
        numbers: Numbers {
            page: NUMBERS.page.map(|name| schema.add_u64_field(name, FAST)),
            parent: NUMBERS.parent.map(|name| schema.add_u64_field(name, FAST)),
            version: NUMBERS.version.map(|name| schema.add_u64_field(name, FAST)),
            edited: schema.add_i64_field(NUMBERS.edited, FAST),
            created: schema.add_i64_field(NUMBERS.created, FAST),
            words: schema.add_u64_field(NUMBERS.words, FAST),
            before_text: schema.add_u64_field(NUMBERS.before_text, FAST),
            named: schema.add_u64_field(NUMBERS.named, FAST),
            in_part: schema.add_u64_field(NUMBERS.in_part, FAST),
            content: schema.add_u64_field(NUMBERS.content, FAST),
        },
    };
    (schema.build(), fields)
}

pub(crate) fn id_term(field: Field, id: Uuid) -> Term {
    Term::from_field_bytes(field, id.as_bytes())
}

impl Fields {
    /// What is stored of a page, in one or two pieces, and whether that is all of it. It is not if `most` says so.
    pub(crate) fn documents(
        &self,
        page: &Page<'_>,
        most: Coverage,
    ) -> (Vec<TantivyDocument>, Coverage) {
        let mut coverage = most;
        let documents = Edition::pages(page).map(|(edition, page)| {
            let (mut document, found) = self.document(&page, most);
            if let Some(edition) = edition {
                document.add_bytes(self.edition, edition.as_bytes());
            }
            if found == Coverage::InPart {
                coverage = found;
            }
            document
        });
        let documents = documents.collect();
        (documents, coverage)
    }

    fn document(&self, page: &Page<'_>, most: Coverage) -> (TantivyDocument, Coverage) {
        let mut document = TantivyDocument::new();
        let mut ids = vec![
            (self.page, page.id.0),
            (self.list, page.list.0),
            (self.space, page.space.0),
        ];
        ids.extend(page.author.map(|author| (self.author, author.0)));
        ids.extend(page.tags.iter().map(|(tag, _)| (self.tag, tag.0)));
        for (field, id) in ids {
            document.add_bytes(field, id.as_bytes());
        }
        let (words, before_text, found) = self.add_words(page, &mut document);
        let coverage = if most == Coverage::Whole {
            found
        } else {
            Coverage::InPart
        };

        let mut shortest = u64::MAX;
        for name in names(page) {
            let words = title_words(name).words;
            shortest = shortest.min(number(words.len()));
            if !words.is_empty() {
                document.add_bytes(self.called, &whole_name(words.iter().map(TitleWord::text)));
            }
        }

        let numbers = &self.numbers;
        let halves = |id: Uuid| <[u64; 2]>::from(id.as_u64_pair());
        let parent = page.parent.map_or(NOWHERE, key_of);
        let ids = [
            (numbers.page, halves(page.id.0)),
            (numbers.parent, parent),
            (numbers.version, halves(page.version.0)),
        ];
        for (fields, id) in ids {
            for (field, half) in fields.into_iter().zip(id) {
                document.add_u64(field, half);
            }
        }
        document.add_i64(numbers.edited, page.edited.0);
        document.add_i64(numbers.created, page.created.0);
        document.add_u64(numbers.words, words);
        document.add_u64(numbers.before_text, before_text);
        document.add_u64(numbers.named, shortest);
        document.add_u64(numbers.in_part, u64::from(coverage == Coverage::InPart));
        document.add_u64(numbers.content, content_of(page.title, page.body));
        (document, coverage)
    }

    /// Adds all words. Returns the length of the text, without the title, and the place of the last word before it.
    fn add_words(&self, page: &Page<'_>, document: &mut TantivyDocument) -> (u64, u64, Coverage) {
        let (body, coverage) = within(page.body);
        let mut counted = Counted::new(coverage);
        let mut title = Encoder::default();
        let mut text = Encoder::default();
        let mut beginnings = Encoder::default();
        let mut headings = Encoder::default();
        let mut tagged = Encoder::default();
        let mut comments = Encoder::default();
        let mut in_title = BTreeSet::new();
        let (mut last, mut words, mut before_text) = (0, 0, 0);
        let other_names = page.names.iter().map(String::as_str);
        let tags = page.tags.iter().map(|(_, name)| *name);
        let tags = tags.map(|text| Block {
            kind: BlockKind::Tag,
            text,
        });
        let said = page.comments.iter();
        let said = said.map(|text| Block {
            kind: BlockKind::Comment,
            text,
        });
        let blocks = tags.chain(body).chain(said);
        for token in page_tokens(page.title, other_names, blocks) {
            if !counted.takes(&token) {
                continue;
            }
            text.add(&token);
            if matches!(token.place, Place::Title | Place::Name | Place::Tag) {
                before_text = token.position;
            }
            starts(&token.lexeme).for_each(|start| beginnings.add_anywhere(start));
            match token.place {
                Place::Title | Place::Name => {
                    title.add(&token);
                    if is_word_token(&token.lexeme) {
                        in_title.insert(token.lexeme);
                    }
                }
                Place::Tag => tagged.add(&token),
                Place::Comment => comments.add(&token),
                Place::Heading | Place::Text => {
                    if token.place == Place::Heading {
                        headings.add(&token);
                    }
                    words += u64::from(token.position != last);
                    last = token.position;
                }
            }
        }
        for name in names(page) {
            let words = title_words(name).words;
            let words: Vec<&str> = words.iter().map(TitleWord::text).collect();
            let shortened = initials(&words).into_iter();
            shortened.for_each(|(text, _)| title.add_anywhere(&initials_token(&text)));
        }
        document.add_text(self.title, title.text());
        document.add_text(self.text, text.text());
        for (field, words) in [
            (self.headings, headings),
            (self.tagged, tagged),
            (self.comments, comments),
        ] {
            document.add_text(field, words.text());
        }
        document.add_text(self.starts, beginnings.text());
        let list = ListCode::new(page.list);
        // Nobody looks for a beginning of a stem.
        let words_and_parts = counted
            .times()
            .filter(|(token, _)| starts(token).next().is_some());
        document.add_text(self.vocabulary, by_list(list, words_and_parts));
        let long = counted.times().filter(|(token, _)| is_long(token));
        let long: Vec<String> = long.map(|(word, _)| reversed(word)).collect();
        let long = long.iter().map(|word| (word.as_str(), 1));
        document.add_text(self.endings, by_list(list, long));
        let in_title = in_title.iter().map(|word| (word.as_str(), 1));
        document.add_text(self.title_vocabulary, by_list(list, in_title));
        (words, u64::from(before_text), counted.coverage)
    }
}

/// Whether another word may be inside this one, with some letters left.
fn is_long(word: &str) -> bool {
    is_word_token(word)
        && word.chars().nth(COMPOUND_WORD - 1).is_some()
        && word.chars().all(char::is_alphabetic)
}

/// A word from its last letter to its first.
pub(crate) fn reversed(word: &str) -> String {
    word.chars().rev().collect()
}

/// Everything a page is called.
fn names<'a>(page: &Page<'a>) -> impl Iterator<Item = &'a str> {
    std::iter::once(page.title).chain(page.names.iter().map(String::as_str))
}

pub(crate) fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// The words of a name in one piece, for finding exactly that name. Of a very long one only the
/// beginning, which can find more than it, and never less.
pub(crate) fn whole_name<'w>(words: impl Iterator<Item = &'w str>) -> Vec<u8> {
    let mut name = words.collect::<Vec<_>>().join(" ").into_bytes();
    name.truncate(LONGEST_NAME);
    name
}
