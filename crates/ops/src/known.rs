//! Names in a request that the document does not have.
//!
//! Whoever sends a name that nobody reads means something by it, and would hear that all is well. So every program
//! that takes a request asks here first: the server for each body and each query, and the tools for their arguments.
//! It is the only place that knows which names there are, and it knows them from the document. It looks at names
//! alone. What is wrong with a value is for whoever reads it to say, and so is JSON that is broken.
//!
//! In a union the names are those of the variant whose word is there: `space_id` beside `"kind": "workspace"` is not
//! known.

use std::collections::BTreeSet;
use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

use crate::operation::{Answer, Operation, Place};
use crate::schema::{SchemaRef, Schemas};

/// How much of an unknown name is repeated, in characters.
const MOST_OF_A_NAME: usize = 60;

/// The types beside a schema that stands by itself.
const DEFS: &str = "#/$defs/";

/// A name in a request that nothing there is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownName {
    path: String,
    /// The one that was probably meant.
    meant: Option<String>,
    /// All that there are in its place.
    known: BTreeSet<String>,
}

impl UnknownName {
    fn new(at: &At<'_>, name: &str, known: BTreeSet<String>) -> Self {
        Self {
            path: at.to_string(),
            meant: meant_by(name, &known).cloned(),
            known,
        }
    }

    /// Where it is: `parent.pageid`, or `blocks[2].knd`, as the server names every field that is wrong.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.path
    }
}

impl fmt::Display for UnknownName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not known here", self.path)?;
        if let Some(meant) = &self.meant {
            write!(f, ", did you mean `{meant}`?")?;
        } else {
            f.write_str(".")?;
        }
        if self.known.is_empty() {
            return f.write_str(" There is nothing to say in its place");
        }
        let known: Vec<_> = self.known.iter().map(|name| format!("`{name}`")).collect();
        write!(f, " There are {}", known.join(", "))
    }
}

/// The one of the names that somebody meant who wrote `name`: it has a whole word of it, or is the same but for a letter
/// or two. Names that only have letters in common mean different things, as `content` and `icon` do, and whoever is sent
/// to the wrong one tries that.
fn meant_by<'k>(name: &str, known: &'k BTreeSet<String>) -> Option<&'k String> {
    let words = words_of(name);
    let alike = known.iter().filter_map(|it| {
        let theirs = words_of(it);
        let shared = words.iter().filter(|word| theirs.contains(word)).count();
        let may_be = shared > 0 || is_misspelt(&words.concat(), &theirs.concat());
        may_be.then(|| (shared, strsim::jaro(name, it), it))
    });
    let best = alike.max_by(|(one, near, _), (other, nearer, _)| {
        one.cmp(other).then_with(|| near.total_cmp(nearer))
    });
    best.map(|(_, _, it)| it)
}

/// The words in a name, which is written as `page_id` or as `pageId`. `id` is none of them: names of quite different
/// things have it.
fn words_of(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    // What is much longer is no name of ours.
    for letter in name.chars().take(MOST_OF_A_NAME) {
        if !letter.is_alphanumeric() || letter.is_uppercase() {
            words.push(String::new());
        }
        if letter.is_alphanumeric()
            && let Some(word) = words.last_mut()
        {
            word.extend(letter.to_lowercase());
        }
    }
    words.retain(|word| !word.is_empty() && word != "id");
    words
}

/// Whether one is the other with a letter or two that are wrong. In a short one each letter says too much for two.
fn is_misspelt(one: &str, other: &str) -> bool {
    let wrong = strsim::osa_distance(one, other);
    let letters = one.chars().count().max(other.chars().count());
    wrong <= 2 && wrong * 3 <= letters
}

impl Schemas {
    /// The first name in `json` that a value of the type `schema` does not have, at any depth.
    pub fn unknown_name<'de, D: Deserializer<'de>>(
        &self,
        schema: &SchemaRef,
        json: D,
    ) -> Option<UnknownName> {
        let schema = self.json(schema.name())?;
        look(Types::Document(self), schema, json)
    }
}

/// The same for a schema that stands by itself, with the types that it refers to in its `$defs`: what
/// [`Written`](crate::Written) is made into.
pub fn unknown_name<'de, D: Deserializer<'de>>(schema: &Value, json: D) -> Option<UnknownName> {
    look(Types::Beside(&schema["$defs"]), schema, json)
}

impl Operation {
    /// The first of these names in a query that the route does not take. Whatever another server adds for a browser that
    /// it sends here is no mistake of whoever sends it, and the document says nothing about it.
    #[must_use]
    pub fn unknown_in_query<'n>(
        &self,
        mut names: impl Iterator<Item = &'n str>,
    ) -> Option<UnknownName> {
        if self.answer == Answer::Redirect {
            return None;
        }
        let known = self.parameters.iter().filter(|it| it.place == Place::Query);
        let known: BTreeSet<String> = known.map(|it| it.name.clone()).collect();
        let name = names.find(|name| !known.contains(*name))?;
        Some(UnknownName::new(&At::Field(&At::Whole, name), name, known))
    }
}

fn look<'a, 'de, D: Deserializer<'de>>(
    types: Types<'a>,
    schema: &'a Value,
    json: D,
) -> Option<UnknownName> {
    let mut walk = Walk { types, found: None };
    let schemas = types.told_apart([schema]);
    let whole = Look {
        schemas: &schemas,
        at: &At::Whole,
        walk: &mut walk,
    };
    // What is broken ends the walk, and is found again by whoever reads it.
    let _: Result<_, D::Error> = whole.deserialize(json);
    walk.found
}

/// Where the types are that a schema refers to.
#[derive(Clone, Copy)]
enum Types<'a> {
    Document(&'a Schemas),
    Beside(&'a Value),
}

impl<'a> Types<'a> {
    fn at(self, location: &str) -> Option<&'a Value> {
        match self {
            Self::Document(schemas) => schemas.json(schemas.at(location)?.name()),
            Self::Beside(defs) => defs.get(location.strip_prefix(DEFS)?),
        }
    }

    /// These schemas, each reference followed and each union as its variants.
    fn told_apart(self, schemas: impl IntoIterator<Item = &'a Value>) -> Vec<&'a Value> {
        let mut found = Vec::new();
        for schema in schemas {
            if let Some(location) = schema["$ref"].as_str() {
                found.extend(self.told_apart(self.at(location)));
            } else if let Some(variants) = schema["oneOf"].as_array() {
                found.extend(self.told_apart(variants));
            } else {
                found.push(schema);
            }
        }
        found
    }
}

/// Where a value is.
#[derive(Clone, Copy)]
enum At<'w> {
    Whole,
    Field(&'w At<'w>, &'w str),
    Item(&'w At<'w>, usize),
}

impl fmt::Display for At<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Whole => Ok(()),
            Self::Field(above, name) => {
                above.fmt(f)?;
                if !matches!(above, At::Whole) {
                    f.write_str(".")?;
                }
                name.chars()
                    .take(MOST_OF_A_NAME)
                    .try_for_each(|letter| write!(f, "{letter}"))
            }
            Self::Item(above, index) => write!(f, "{above}[{index}]"),
        }
    }
}

struct Walk<'a> {
    types: Types<'a>,
    found: Option<UnknownName>,
}

/// One value on the way, and what it can be. It is read piece by piece and nothing of it is kept, so this takes no
/// memory for a text of any size.
struct Look<'a, 'w> {
    schemas: &'w [&'a Value],
    at: &'w At<'w>,
    walk: &'w mut Walk<'a>,
}

/// Which names a schema has.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Names {
    /// It is no object.
    None,
    /// Whatever somebody writes.
    Any,
    /// Its `properties`.
    Its,
}

fn names(schema: &Value) -> Names {
    match &schema["additionalProperties"] {
        Value::Object(_) | Value::Bool(true) => return Names::Any,
        Value::Bool(false) => return Names::Its,
        Value::Null | Value::Number(_) | Value::String(_) | Value::Array(_) => {}
    }
    if schema["properties"].is_object() {
        return Names::Its;
    }
    let is_object = match &schema["type"] {
        Value::String(name) => name == "object",
        Value::Array(names) => names.iter().any(|name| name == "object"),
        // It says nothing at all about its values, or lists them.
        Value::Null => schema["enum"].is_null(),
        Value::Bool(_) | Value::Number(_) | Value::Object(_) => false,
    };
    if is_object { Names::Any } else { Names::None }
}

/// The name as the schema has it, and what is said about the field.
fn field<'a>(schema: &'a Value, name: &str) -> Option<(&'a str, &'a Value)> {
    let (name, field) = schema["properties"].as_object()?.get_key_value(name)?;
    Some((name.as_str(), field))
}

/// The words that a field can have, if the schema lists them.
fn words<'a>(schema: &'a Value, name: &str) -> Option<&'a Vec<Value>> {
    field(schema, name)?.1["enum"].as_array()
}

/// Those of `variants` that have this word in this field, if the field is what marks them: every variant has one with
/// words of its own.
fn marked<'a>(variants: &[&'a Value], name: &str, word: &str) -> Option<Vec<&'a Value>> {
    if variants.len() < 2 || variants.iter().any(|it| words(it, name).is_none()) {
        return None;
    }
    let has_word = |it: &&Value| words(it, name).is_some_and(|all| all.iter().any(|it| it == word));
    let marked: Vec<_> = variants.iter().copied().filter(has_word).collect();
    (!marked.is_empty()).then_some(marked)
}

impl<'a> Walk<'a> {
    /// Nobody needs to hear of more than one at a time.
    fn unknown(&mut self, (at, name): (&At<'_>, &str), variants: &[&'a Value]) {
        if self.found.is_none() {
            let fields = variants
                .iter()
                .filter_map(|it| it["properties"].as_object());
            // What is only still taken from older programs is not for anybody who writes a new request.
            let told = fields.flatten().filter(|(_, it)| it["deprecated"] != true);
            let known = told.map(|(name, _)| name.clone()).collect();
            self.found = Some(UnknownName::new(&At::Field(at, name), name, known));
        }
    }
}

impl<'de, 'a> DeserializeSeed<'de> for Look<'a, '_> {
    type Value = Seen<'a>;

    fn deserialize<D: Deserializer<'de>>(self, json: D) -> Result<Seen<'a>, D::Error> {
        json.deserialize_any(self)
    }
}

/// What a value was, as far as it says something about the object that it is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen<'a> {
    /// It says the same as nothing.
    Null,
    /// A word that the document lists. It can say which variant is meant.
    Word(&'a str),
    Other,
}

impl<'de, 'a> Visitor<'de> for Look<'a, '_> {
    type Value = Seen<'a>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON")
    }

    fn visit_bool<E: Error>(self, _: bool) -> Result<Seen<'a>, E> {
        Ok(Seen::Other)
    }

    fn visit_i64<E: Error>(self, _: i64) -> Result<Seen<'a>, E> {
        Ok(Seen::Other)
    }

    fn visit_u64<E: Error>(self, _: u64) -> Result<Seen<'a>, E> {
        Ok(Seen::Other)
    }

    fn visit_f64<E: Error>(self, _: f64) -> Result<Seen<'a>, E> {
        Ok(Seen::Other)
    }

    fn visit_unit<E: Error>(self) -> Result<Seen<'a>, E> {
        Ok(Seen::Null)
    }

    fn visit_str<E: Error>(self, text: &str) -> Result<Seen<'a>, E> {
        let mut lists = self.schemas.iter().filter_map(|it| it["enum"].as_array());
        let word = lists.find_map(|words| {
            let mut words = words.iter().filter_map(Value::as_str);
            words.find(|word| *word == text)
        });
        Ok(word.map_or(Seen::Other, Seen::Word))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Seen<'a>, A::Error> {
        let Self { schemas, at, walk } = self;
        let of = schemas.iter().copied().map(|it| &it["items"]);
        let schemas = walk.types.told_apart(of.filter(|it| it.is_object()));
        let mut index = 0;
        loop {
            let item = Look {
                schemas: &schemas,
                at: &At::Item(at, index),
                walk: &mut *walk,
            };
            if items.next_element_seed(item)?.is_none() {
                return Ok(Seen::Other);
            }
            index += 1;
        }
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Seen<'a>, A::Error> {
        let Self { schemas, at, walk } = self;
        let is_open = schemas.iter().any(|it| names(it) == Names::Any);
        let objects = schemas.iter().copied();
        let all: Vec<_> = objects.filter(|it| names(it) == Names::Its).collect();
        if is_open || all.is_empty() {
            while fields.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            return Ok(Seen::Other);
        }
        // Those that it can still be.
        let mut variants = all.clone();
        let mut said = Vec::new();
        while let Some(name) = fields.next_key::<String>()? {
            let Some((name, _)) = all.iter().copied().find_map(|it| field(it, &name)) else {
                walk.unknown((at, &name), &variants);
                fields.next_value::<IgnoredAny>()?;
                continue;
            };
            let of = variants.iter().copied().filter_map(|it| field(it, name));
            let schemas = walk.types.told_apart(of.map(|(_, it)| it));
            let value = fields.next_value_seed(Look {
                schemas: &schemas,
                at: &At::Field(at, name),
                walk: &mut *walk,
            })?;
            let marked = match value {
                // It can be of another variant: many programs send every field that there is, and `null` for what they
                // leave out.
                Seen::Null => continue,
                Seen::Word(word) => marked(&variants, name, word),
                Seen::Other => None,
            };
            said.push(name);
            if variants.iter().all(|it| field(it, name).is_none()) {
                walk.unknown((at, name), &variants);
            }
            let Some(marked) = marked else {
                continue;
            };
            variants = marked;
            // Those that came before the word were looked for in every variant.
            let is_strange = |name: &&str| variants.iter().all(|it| field(it, name).is_none());
            if let Some(name) = said.iter().copied().find(is_strange) {
                walk.unknown((at, name), &variants);
            }
        }
        Ok(Seen::Other)
    }
}

#[cfg(test)]
#[path = "known_tests.rs"]
mod tests;
