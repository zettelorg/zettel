//! Relation maps: which notes somebody has put beside each other, and how these belong together.
//!
//! Where each note stands on the map is lost. What a page can say is a diagram that is drawn anew, and a list of links to the
//! pages of the notes, because the boxes of a diagram lead nowhere.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use serde::Deserialize;

use crate::convert::ConvertedNote;
use crate::document::{Block, CodeBlock, Document, LinkTarget, NoteLinkText, TextKind};
use crate::language::CodeLanguage;
use crate::links::{Address, Links};
use crate::report::{UnresolvedLink, UnresolvedReason};
use crate::special::{block, line, original};
use crate::text::{cut, shorten};
use crate::tree::{Note, NoteId, NoteIndex, NoteTree, Relations, short_name};
use crate::warning::{Counted, CountedWarning, Warning};

/// How long a map is that is looked at. Each note takes some 50 bytes in it, so that is one of five thousand.
pub(crate) const MOST_BYTES: u64 = 256 << 10;

/// How much memory its page takes while it is made, for each byte of the map.
pub(crate) const ROOM_PER_BYTE: usize = 40;

/// The most boxes and arrows of a diagram that a person can still read, and how long its source may be. What draws it takes no
/// more than 500 arrows and 50,000 characters.
const MOST_BOXES: usize = 200;
const MOST_ARROWS: usize = 400;
const MOST_SOURCE: usize = 45_000;

/// How much of a title is in a box.
const MOST_LABEL: usize = 80;

/// Trilium makes these itself of what stands in a note, and draws them only on a map that names them.
const MADE_BY_ITSELF: [&str; 4] = [
    "imageLink",
    "includeNoteLink",
    "internalLink",
    "relationMapLink",
];

/// Which relations a map shows, by its labels.
enum Shown<'n> {
    Only(Vec<&'n str>),
    AllBut(Vec<&'n str>),
}

impl<'n> Shown<'n> {
    fn on(map: &'n Note) -> Self {
        let names = |label: &'n Option<Box<str>>| {
            let label = label.as_deref().filter(|names| !names.is_empty())?;
            let names = label.split(',').map(|name| short_name(name.trim()));
            Some(names.collect::<Vec<_>>())
        };
        let Some(labels) = map.oddities.as_deref() else {
            return Self::AllBut(Vec::new());
        };
        match names(&labels.shown_relations) {
            Some(only) => Self::Only(only),
            None => Self::AllBut(names(&labels.hidden_relations).unwrap_or_default()),
        }
    }

    fn has(&self, relation: &str) -> bool {
        match self {
            Self::Only(names) => names.contains(&relation),
            Self::AllBut(names) => {
                !names.contains(&relation) && !MADE_BY_ITSELF.contains(&relation)
            }
        }
    }
}

/// The ids of the notes on a map, each once and in their order. `None` if it is no map.
pub(crate) fn notes_on(content: &str) -> Option<Vec<String>> {
    #[derive(Deserialize)]
    struct Map {
        #[serde(default)]
        notes: Vec<Placed>,
    }

    #[derive(Deserialize)]
    struct Placed {
        #[serde(rename = "noteId")]
        id: String,
    }

    if content.trim().is_empty() {
        return Some(Vec::new());
    }
    let map: Map = serde_json::from_str(content).ok()?;
    let mut known = HashSet::new();
    let ids = map.notes.into_iter().map(|placed| placed.id);
    Some(ids.filter(|id| known.insert(id.clone())).collect())
}

/// What a relation map says, as a page. There is no `content` if it is too long to be looked at. `None` if its file is not there.
pub(crate) fn page(
    note: &Note,
    content: Option<&str>,
    links: &Links<'_>,
    (tree, relations): (&NoteTree, &Relations),
) -> Option<ConvertedNote> {
    let Some(ids) = content.and_then(notes_on) else {
        // Nobody can say what was on it, so there is the file.
        let original = Block::File(original(note, links)?);
        return Some(converted(
            vec![original],
            vec![CountedWarning::once(Warning::DrawingAsText)],
        ));
    };
    let mut gone = 0;
    let (mut places, mut list, mut unresolved) = (Vec::new(), Vec::new(), Vec::new());
    for id in ids {
        let address =
            NoteId::parse(&id).map_or(Address::Unknown, |id| links.resolve(&format!("#root/{id}")));
        let (title, link) = match address {
            Address::Note { note, .. } => {
                let link = LinkTarget::Note {
                    note: note.id.clone(),
                    text: NoteLinkText::Title,
                };
                places.extend(tree.index(&note.id));
                (note.title.to_string(), Some(link))
            }
            Address::SkippedNote(note) => {
                places.extend(tree.index(&note.id));
                unresolved.push(UnresolvedLink {
                    address: shorten(&id),
                    text: shorten(&note.title),
                    reason: UnresolvedReason::TargetSkipped,
                });
                (note.title.to_string(), None)
            }
            // Another import has brought it over, and nothing here says what it is called.
            Address::Elsewhere { note, .. } => {
                let text = NoteLinkText::Custom;
                (shorten(&id), Some(LinkTarget::Note { note, text }))
            }
            Address::File(_)
            | Address::External(_)
            | Address::SamePage(_)
            | Address::MissingAttachment
            | Address::Unknown
            | Address::Unsafe => {
                gone += 1;
                continue;
            }
        };
        list.push(block(TextKind::Bulleted, line(title, link), Vec::new()));
    }
    let mut blocks = Vec::new();
    if let Some(text) = diagram(&places, tree, (relations, &Shown::on(note))) {
        let language = CodeLanguage::from_mime("mermaid");
        blocks.push(Block::Code(CodeBlock { language, text }));
    }
    let mut warnings = Vec::new();
    if !list.is_empty() {
        warnings.push(CountedWarning::once(Warning::RelationMapRedrawn));
    }
    blocks.extend(list);
    if gone > 0 {
        warnings.push(CountedWarning {
            warning: Warning::RelationMapNotesGone,
            count: gone,
            counted: Counted::Same,
        });
    }
    let mut converted = converted(blocks, warnings);
    for link in unresolved {
        converted.unresolved_links.keep(link);
    }
    Some(converted)
}

fn converted(blocks: Vec<Block>, warnings: Vec<CountedWarning>) -> ConvertedNote {
    ConvertedNote {
        document: Document { blocks },
        warnings,
        ..ConvertedNote::default()
    }
}

/// A flowchart with a box for each of these notes and an arrow for each relation that the map shows between two of them. `None` if there are more
/// than anybody could read, or nothing to draw.
fn diagram(
    places: &[NoteIndex],
    tree: &NoteTree,
    (relations, shown): (&Relations, &Shown<'_>),
) -> Option<String> {
    if places.is_empty() || places.len() > MOST_BOXES {
        return None;
    }
    let boxes = places
        .iter()
        .zip(1..)
        .map(|(place, number)| (place.get(), number));
    let boxes: HashMap<usize, usize> = boxes.collect();
    let mut source = "flowchart LR\n".to_owned();
    for (place, number) in places.iter().zip(1..) {
        let title = label(&tree.note_at(*place)?.title);
        writeln!(source, "  n{number}[\"{title}\"]").ok()?;
    }
    let mut arrows = 0;
    for (place, number) in places.iter().zip(1..) {
        let drawn = relations.of(*place)?.iter();
        for relation in drawn.filter(|it| shown.has(&it.name)) {
            if let Some(to) = boxes.get(&relation.to) {
                let name = label(&relation.name);
                writeln!(source, "  n{number} -->|\"{name}\"| n{to}").ok()?;
                arrows += 1;
                // A small map can have a hundred thousand.
                if arrows > MOST_ARROWS || source.len() > MOST_SOURCE {
                    return None;
                }
            }
        }
    }
    (source.len() <= MOST_SOURCE).then_some(source)
}

/// A title as the text of a box. Whoever has written it can have meant anything, and the language of these diagrams gives nearly
/// every sign a meaning: quotes end a text, two percent signs begin a comment or even settings, and a dash begins a list.
/// So every sign but a few harmless ones is written by its number.
fn label(title: &str) -> String {
    let words: Vec<&str> = title
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    let title = words.join(" ");
    let short = cut(&title, MOST_LABEL);
    let mut label = String::new();
    for c in short.unwrap_or(&title).chars() {
        match c {
            ' ' | ',' | '/' | '?' | '!' => label.push(c),
            c if c.is_ascii() && !c.is_ascii_alphanumeric() => {
                label.push_str(&format!("#{};", u32::from(c)));
            }
            c => label.push(c),
        }
    }
    if short.is_some() {
        label.push('…');
    }
    if label.is_empty() {
        label.push('…');
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_only_text_in_a_box() {
        for (title, expected) in [
            ("Plan", "Plan"),
            ("a \"b\" [c]", "a #34;b#34; #91;c#93;"),
            ("one\r\n two\u{0}", "one two"),
            ("1. x", "1#46; x"),
            (
                "%%{init: {}}%%",
                "#37;#37;#123;init#58; #123;#125;#125;#37;#37;",
            ),
            ("#quot;<b>", "#35;quot#59;#60;b#62;"),
            ("köö 🌱", "köö 🌱"),
            ("  ", "…"),
        ] {
            assert_eq!(label(title), expected, "{title}");
        }
        assert_eq!(label(&"é".repeat(500)).chars().count(), MOST_LABEL + 1);
    }

    #[test]
    fn a_map_names_its_notes_once() {
        let of = |content: &str| notes_on(content);
        let two = r#"{"notes": [{"noteId": "b", "x": 1.5}, {"noteId": "a"}, {"noteId": "b"}], "transform": {}}"#;
        assert_eq!(of(two), Some(vec!["b".to_owned(), "a".to_owned()]));
        for empty in ["", " ", "{}", r#"{"notes": []}"#] {
            assert_eq!(of(empty), Some(Vec::new()), "{empty}");
        }
        for damaged in ["{", "[]x", r#"{"notes": 3}"#, r#"{"notes": [{"x": 1}]}"#] {
            assert_eq!(of(damaged), None, "{damaged}");
        }
    }
}
