//! What is written down for a page, field by field: words, numbers and ids. Titles and texts for display come
//! from the database.

use tantivy::Term;
use tantivy::schema::{
    BytesOptions, FAST, Field, IndexRecordOption, Schema, TantivyDocument, TextFieldIndexing,
    TextOptions,
};
use uuid::Uuid;
use zettel_text::{PageToken, Place, TitleWord, page_tokens, title_words};

use crate::page::Page;
use crate::starts::starts;
use crate::tokens::{Encoder, NAME};

/// The version of what this module writes. Bump it with every change to that; all indexes are then built
/// again. A new version of Tantivy or of the analyzer does the same by itself.
pub const INDEX_FORMAT: u32 = 1;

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
    /// Each name of the page, its words in one piece.
    pub(crate) called: Field,
    /// The words of the title and of the other names.
    pub(crate) title: Field,
    /// All words: title, names, headings and text. So a query can have some here and some there.
    pub(crate) text: Field,
    /// The first letters of these words, see [`crate::starts`].
    pub(crate) starts: Field,
    numbers: Numbers<Field>,
}

/// The numbers that a page has. An id is two of them, so that two pages are compared without looking
/// anything up.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Numbers<T> {
    pub(crate) page: [T; 2],
    pub(crate) version: [T; 2],
    pub(crate) edited: T,
    pub(crate) created: T,
    /// The length of the text, without the title.
    pub(crate) words: T,
    /// The length of the shortest of the page's names.
    pub(crate) named: T,
}

/// What the numbers are called.
pub(crate) const NUMBERS: Numbers<&str> = Numbers {
    page: ["page_high", "page_low"],
    version: ["version_high", "version_low"],
    edited: "edited",
    created: "created",
    words: "words",
    named: "named",
};

pub(crate) fn schema() -> (Schema, Fields) {
    let mut schema = Schema::builder();
    let words = |option| {
        let indexing = TextFieldIndexing::default()
            .set_tokenizer(NAME)
            .set_fieldnorms(false)
            .set_index_option(option);
        TextOptions::default().set_indexing_options(indexing)
    };
    let placed = IndexRecordOption::WithFreqsAndPositions;
    let id = || BytesOptions::default().set_indexed();
    let fields = Fields {
        page: schema.add_bytes_field("page", id()),
        list: schema.add_bytes_field("list", id()),
        space: schema.add_bytes_field("space", id()),
        author: schema.add_bytes_field("author", id()),
        tag: schema.add_bytes_field("tag", id()),
        called: schema.add_bytes_field("called", id()),
        title: schema.add_text_field("title", words(placed)),
        text: schema.add_text_field("text", words(placed)),
        starts: schema.add_text_field("starts", words(IndexRecordOption::WithFreqs)),
        numbers: Numbers {
            page: NUMBERS.page.map(|name| schema.add_u64_field(name, FAST)),
            version: NUMBERS.version.map(|name| schema.add_u64_field(name, FAST)),
            edited: schema.add_i64_field(NUMBERS.edited, FAST),
            created: schema.add_i64_field(NUMBERS.created, FAST),
            words: schema.add_u64_field(NUMBERS.words, FAST),
            named: schema.add_u64_field(NUMBERS.named, FAST),
        },
    };
    (schema.build(), fields)
}

pub(crate) fn id_term(field: Field, id: Uuid) -> Term {
    Term::from_field_bytes(field, id.as_bytes())
}

impl Fields {
    pub(crate) fn document(&self, page: &Page<'_>) -> TantivyDocument {
        let mut document = TantivyDocument::new();
        let mut ids = vec![
            (self.page, page.id.0),
            (self.list, page.list.0),
            (self.space, page.space.0),
        ];
        ids.extend(page.author.map(|author| (self.author, author.0)));
        ids.extend(page.tags.iter().map(|tag| (self.tag, tag.0)));
        for (field, id) in ids {
            document.add_bytes(field, id.as_bytes());
        }

        let names = || page.names.iter().map(String::as_str);
        let tokens = page_tokens(page.title, names(), page.body.iter().copied());
        let is_name = |token: &&PageToken| match token.place {
            Place::Title | Place::Name => true,
            Place::Heading | Place::Text => false,
        };
        let mut title = Encoder::default();
        tokens
            .iter()
            .take_while(is_name)
            .for_each(|token| title.add(token));
        let mut text = Encoder::default();
        tokens.iter().for_each(|token| text.add(token));
        document.add_text(self.title, title.text());
        document.add_text(self.text, text.text());
        let mut beginnings = Encoder::default();
        for token in &tokens {
            starts(&token.lexeme).for_each(|start| beginnings.add_anywhere(start));
        }
        document.add_text(self.starts, beginnings.text());

        let mut shortest = u64::MAX;
        for name in std::iter::once(page.title).chain(names()) {
            let words = title_words(name).words;
            shortest = shortest.min(number(words.len()));
            if !words.is_empty() {
                document.add_bytes(self.called, &whole_name(words.iter().map(TitleWord::text)));
            }
        }

        let mut last = 0;
        let mut words = 0;
        for token in tokens.iter().skip_while(is_name) {
            words += u64::from(token.position != last);
            last = token.position;
        }
        let numbers = &self.numbers;
        let halves = |id: Uuid| <[u64; 2]>::from(id.as_u64_pair());
        for (fields, id) in [(numbers.page, page.id.0), (numbers.version, page.version.0)] {
            for (field, half) in fields.into_iter().zip(halves(id)) {
                document.add_u64(field, half);
            }
        }
        document.add_i64(numbers.edited, page.edited.0);
        document.add_i64(numbers.created, page.created.0);
        document.add_u64(numbers.words, words);
        document.add_u64(numbers.named, shortest);
        document
    }
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// The words of a name in one piece, for finding exactly that name. Of a very long one only the
/// beginning, which can find more than it, and never less.
pub(crate) fn whole_name<'w>(words: impl Iterator<Item = &'w str>) -> Vec<u8> {
    let mut name = words.collect::<Vec<_>>().join(" ").into_bytes();
    name.truncate(LONGEST_NAME);
    name
}
