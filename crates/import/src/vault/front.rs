//! What stands at the top of a note between two lines of `---`: its properties, as YAML.
//!
//! Only as much of YAML is read as programs for notes write. Every value stays as it is written, so `1.10` is no number and
//! `01:30` no time of day. An alias (`*name`) is not followed: with a few of them a short text stands for one of any length.

use granit_parser::{Event, Parser};

/// The longest that is read. Properties are a few lines, and there is one of these for each note.
const LONGEST: usize = 64 << 10;

/// How many properties a note can have here, and how deep they are in each other.
const MOST: usize = 500;
const DEEPEST: usize = 16;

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
            Event::MappingStart { .. } => read.begin(Around::Map(None))?,
            Event::SequenceStart { .. } => read.begin(Around::LIST)?,
            Event::MappingEnd { .. } | Event::SequenceEnd { .. } => read.end()?,
            Event::Scalar { value, .. } => read.value(&value)?,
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
    Some(read.found)
}

/// Properties while they are read. Each step gives `None` for something that is none.
#[derive(Default)]
struct Reading {
    found: Vec<Property>,
    open: Vec<Around>,
    /// The names of what is around the open one.
    path: Vec<String>,
}

impl Reading {
    fn begin(&mut self, inner: Around) -> Option<()> {
        let is_map = matches!(inner, Around::Map(_));
        match self.open.last_mut() {
            Some(around) => self.path.push(around.name()?),
            None if is_map => {}
            None => return None,
        }
        self.open.push(inner);
        (self.open.len() <= DEEPEST).then_some(())
    }

    fn end(&mut self) -> Option<()> {
        let ended = self.open.pop();
        if let Some(Around::List { texts, next }) = ended
            && (!texts.is_empty() || next == 1)
        {
            self.add(None, Value::Several(texts))?;
        }
        self.path.pop();
        Some(())
    }

    fn value(&mut self, value: &str) -> Option<()> {
        // The parser says that of nothing as well.
        let value = if value == "~" { "" } else { value }.to_owned();
        let name = match self.open.last_mut()? {
            Around::Map(name @ None) => {
                *name = Some(value);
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
        let text = "---\ntitle: \"The: trip\"\ntags: [travel, a/b]\nversion: 1.10\nempty:\nlink: \"[[Plan]]\"\nauthor:\n  name: Ana\n  pets:\n    - Tom\n    - name: Bo\n---\nText\n---\n";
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
                one("link", &["[[Plan]]"]),
                one("author.name", &["Ana"]),
                one("author.pets.2.name", &["Bo"]),
                one("author.pets", &["Tom"]),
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

    proptest! {
        /// Whatever it is, all of it is in one of the two or in the rest.
        #[test]
        fn nothing_of_a_front_goes_away(inside in "[a-c:\\-\\[\\]{}&*!|> \\n\"']{0,60}") {
            let text = format!("---\n{inside}\n---\nrest");
            let (front, rest) = split(&text);
            match front {
                Front::None => prop_assert!(rest == text || inside.split("\n---").next().unwrap_or("").trim().is_empty() || inside.starts_with("---")),
                Front::Properties(_) => prop_assert!(rest.ends_with("rest")),
                Front::Source { text: source, .. } => prop_assert!(text.contains(&source)),
            }
        }
    }
}
