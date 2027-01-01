//! What stands at the top of a note between two lines of `---`: its properties, as YAML.
//!
//! Only as much of YAML is read as programs for notes write. Every value stays as it is written, so `1.10` is no number and
//! `01:30` no time of day. An alias (`*name`) is not followed: with a few of them a short text stands for one of any length.

use granit_parser::{Event, Parser, ScalarStyle};

/// The longest that is read. Properties are a few lines, and there is one of these for each note.
const LONGEST: usize = 64 << 10;

/// How many properties a note can have here, and how deep they are in each other.
const MOST: usize = 500;
const DEEPEST: usize = 16;

/// What the comments of a front matter are called, which are of no property.
const COMMENTS: &str = "#";

/// What is at the top of a note, and the rest of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Front {
    None,
    Properties(Vec<Property>),
    /// It cannot be read as properties. It is kept as it is, in this language.
    Source {
        language: &'static str,
        text: String,
    },
}

impl Front {
    /// Whether the plugin for Excalidraw keeps a drawing in this note.
    #[must_use]
    pub fn is_of_drawing(&self) -> bool {
        const SIGN: &str = "excalidraw-plugin";
        match self {
            Self::None => false,
            Self::Properties(properties) => properties.iter().any(|it| it.name == SIGN),
            Self::Source { text, .. } => text.contains(SIGN),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    /// With the names of those that it is in before it, and a dot after each.
    pub name: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    One(String),
    Several(Vec<String>),
}

impl Value {
    /// Its texts, one or several.
    pub fn texts(&self) -> &[String] {
        match self {
            Self::One(text) => std::slice::from_ref(text),
            Self::Several(texts) => texts,
        }
    }
}

/// Takes the front matter off a text.
pub(super) fn split(text: &str) -> (Front, &str) {
    let fence = |sign: &'static str| {
        let (first, rest) = text.split_once('\n')?;
        (first.trim_end() == sign).then_some(rest)
    };
    let (rest, language, end) = match (fence("---"), fence("+++")) {
        (Some(rest), _) => (rest, "yaml", "---"),
        (None, Some(rest)) => (rest, "toml", "+++"),
        (None, None) => return (Front::None, text),
    };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        let is_end = line.trim_end() == end || language == "yaml" && line.trim_end() == "...";
        if is_end {
            let inside = rest.get(..at).unwrap_or_default();
            let after = rest.get(at + line.len()..).unwrap_or_default();
            return (read(language, inside), after);
        }
        at += line.len();
    }
    // A line and a text below it.
    (Front::None, text)
}

fn read(language: &'static str, text: &str) -> Front {
    if text.trim().is_empty() {
        return Front::None;
    }
    let properties = (language == "yaml" && text.len() <= LONGEST)
        .then(|| properties(text))
        .flatten();
    properties.map_or_else(
        || Front::Source {
            language,
            text: text.trim_end().to_owned(),
        },
        Front::Properties,
    )
}

/// What is open around the next value.
enum Around {
    /// Names and values. The name, once it was said.
    Map(Option<String>),
    /// A list, and what is in it so far.
    List { texts: Vec<String>, next: usize },
}

impl Around {
    const LIST: Self = Self::List {
        texts: Vec::new(),
        next: 1,
    };

    /// What the value that begins now is called in here.
    fn name(&mut self) -> Option<String> {
        match self {
            Self::Map(name) => name.take(),
            Self::List { next, .. } => {
                *next += 1;
                Some((*next - 1).to_string())
            }
        }
    }
}

/// `None` if it is something else than names with values.
fn properties(text: &str) -> Option<Vec<Property>> {
    let mut read = Reading::default();
    for event in Parser::new_from_str(text) {
        let (event, _) = event.ok()?;
        match event {
            // No row has a place for a type or for the name of an anchor.
            Event::MappingStart { anchor_id, tag, .. }
            | Event::SequenceStart { anchor_id, tag, .. }
            | Event::Scalar { anchor_id, tag, .. }
                if anchor_id != 0 || tag.is_some() =>
            {
                return None;
            }
            Event::MappingStart { .. } => read.begin(Around::Map(None))?,
            Event::SequenceStart { .. } => read.begin(Around::LIST)?,
            Event::Comment { value, .. } => read.comments.push(value.trim().to_owned()),
            Event::MappingEnd { .. } | Event::SequenceEnd { .. } => read.end()?,
            Event::Scalar { value, style, .. } => {
                read.value(&value, matches!(style, ScalarStyle::Plain { .. }))?;
            }
            Event::Alias { .. } | Event::UnresolvedAlias { .. } => return None,
            // A second text in one.
            Event::DocumentStart { .. } if !read.found.is_empty() => return None,
            Event::StreamStart { .. }
            | Event::StreamEnd { .. }
            | Event::DocumentStart { .. }
            | Event::DocumentEnd { .. }
            | Event::Anchor { .. }
            | _ => {}
        }
    }
    if !read.comments.is_empty() {
        let comments = Value::Several(std::mem::take(&mut read.comments));
        read.add(Some(COMMENTS.to_owned()), comments)?;
    }
    Some(read.found)
}

/// Properties while they are read. Each step gives `None` for something that is none.
#[derive(Default)]
struct Reading {
    found: Vec<Property>,
    /// What is open, each with how many were found before it.
    open: Vec<(Around, usize)>,
    comments: Vec<String>,
    /// The names of what is around the open one.
    path: Vec<String>,
}

impl Reading {
    fn begin(&mut self, inner: Around) -> Option<()> {
        let is_map = matches!(inner, Around::Map(_));
        match self.open.last_mut() {
            Some((around, _)) => self.path.push(around.name()?),
            None if is_map => {}
            None => return None,
        }
        self.open.push((inner, self.found.len()));
        (self.open.len() <= DEEPEST).then_some(())
    }

    fn end(&mut self) -> Option<()> {
        match self.open.pop()? {
            (Around::List { texts, next }, _) if !texts.is_empty() || next == 1 => {
                self.add(None, Value::Several(texts))?;
            }
            // Its name is all that there is of it.
            (Around::Map(_), before) if before == self.found.len() && !self.path.is_empty() => {
                self.add(None, Value::One(String::new()))?;
            }
            (Around::List { .. } | Around::Map(_), _) => {}
        }
        self.path.pop();
        Some(())
    }

    fn value(&mut self, written: &str, is_plain: bool) -> Option<()> {
        // The parser says `~` of nothing as well, and programs write `null`. In quotes it is a word.
        let is_nothing = is_plain && matches!(written, "~" | "null" | "Null" | "NULL");
        let value = if is_nothing { "" } else { written }.to_owned();
        let name = match &mut self.open.last_mut()?.0 {
            Around::Map(name @ None) => {
                *name = Some(written.to_owned());
                return Some(());
            }
            Around::Map(name) => name.take(),
            Around::List { texts, next } => {
                *next += 1;
                texts.push(value);
                return Some(());
            }
        };
        self.add(name, Value::One(value))
    }

    fn add(&mut self, name: Option<String>, value: Value) -> Option<()> {
        let name: Vec<&str> = self.path.iter().chain(&name).map(String::as_str).collect();
        self.found.push(Property {
            name: name.join("."),
            value,
        });
        (self.found.len() <= MOST).then_some(())
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn said(text: &str) -> Vec<(String, Vec<String>)> {
        let (Front::Properties(properties), _) = split(text) else {
            return Vec::new();
        };
        let said = properties.into_iter();
        said.map(|it| (it.name, it.value.texts().to_vec()))
            .collect()
    }

    #[test]
    fn properties_are_what_is_written() {
        let text = "---\ntitle: \"The: trip\"\ntags: [travel, a/b]\nversion: 1.10\nempty:\nnothing: NULL\nword: 'null'\nlink: \"[[Plan]]\"\nnone: {}\n# why\nauthor: # who\n  name: Ana\n  pets:\n    - Tom\n    - name: Bo\n---\nText\n---\n";
        let one = |name: &str, texts: &[&str]| {
            (
                name.to_owned(),
                texts.iter().map(|text| (*text).to_owned()).collect(),
            )
        };
        assert_eq!(
            said(text),
            [
                one("title", &["The: trip"]),
                one("tags", &["travel", "a/b"]),
                one("version", &["1.10"]),
                one("empty", &[""]),
                one("nothing", &[""]),
                one("word", &["null"]),
                one("link", &["[[Plan]]"]),
                one("none", &[""]),
                one("author.name", &["Ana"]),
                one("author.pets.2.name", &["Bo"]),
                one("author.pets", &["Tom"]),
                one("#", &["why", "who"]),
            ]
        );
        assert_eq!(split(text).1, "Text\n---\n");
    }

    #[test]
    fn what_is_no_property_stays() {
        for text in [
            "",
            "a",
            "---\n\nText",
            "--- a\nb: c\n---\n",
            "a\n---\nb: c\n---\n",
        ] {
            assert_eq!(split(text), (Front::None, text));
        }
        assert_eq!(split("---\n---\nText"), (Front::None, "Text"));
        for text in [
            "- a\n- b",
            "a: [b",
            "a: &x b\nc: *x",
            "just words",
            "a: b\n\u{0}",
        ] {
            let (front, rest) = split(&format!("---\n{text}\n---\nText")).to_owned_pair();
            assert_eq!(rest, "Text");
            let source = Front::Source {
                language: "yaml",
                text: text.to_owned(),
            };
            assert_eq!(front, source, "{text}");
        }
        let long = format!("---\na: {}\n---\n", "x".repeat(LONGEST));
        assert!(matches!(split(&long).0, Front::Source { .. }));
        let deep = format!("---\na: {}\n---\n", "[".repeat(100_000));
        assert!(matches!(split(&deep).0, Front::Source { .. }));
        let toml = split("+++\ntitle = 1\n+++\nx");
        assert!(matches!(
            toml,
            (
                Front::Source {
                    language: "toml",
                    ..
                },
                "x"
            )
        ));
    }

    trait Owned {
        fn to_owned_pair(self) -> (Front, String);
    }

    impl Owned for (Front, &str) {
        fn to_owned_pair(self) -> (Front, String) {
            (self.0, self.1.to_owned())
        }
    }

    /// What somebody can have written, without the signs that YAML has between it.
    fn words(text: &str) -> Vec<String> {
        let mut words: Vec<String> = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect();
        words.sort_unstable();
        words
    }

    proptest! {
        /// Whatever it is, each of its words is in the front or in the rest, as often as it is there.
        #[test]
        fn nothing_of_a_front_goes_away(
            pieces in prop::collection::vec(prop_oneof![
                4 => Just(None),
                6 => prop::sample::select(vec![
                    ": ", ":\n  ", "\n", "\n", "\n- ", "- ", "\n  ", "[", "]", ", ", "{", "}", "#", " # ", "\"", "'", "|\n  ", ">\n  ", "&x ", "*x", "!t ", "\n---\n", "\n\n",
                ]).prop_map(Some),
            ], 0..24),
        ) {
            // Each word is another one, and none is in another one.
            let inside: String = (10..).zip(&pieces).map(|(at, piece)| piece.map_or_else(|| format!("w{at}"), str::to_owned)).collect();
            let text = format!("---\n{inside}\n---\nrest");
            let (front, rest) = split(&text);
            let mut kept = rest.to_owned();
            match front {
                Front::None => {}
                Front::Properties(properties) => for property in properties {
                    kept = format!("{kept} {} {}", property.name, property.value.texts().join(" "));
                },
                Front::Source { text, .. } => kept = format!("{kept} {text}"),
            }
            let kept = words(&kept);
            for word in words(&inside) {
                prop_assert!(kept.contains(&word), "{word} is lost: {text:?}");
            }
        }
    }
}
