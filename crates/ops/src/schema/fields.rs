//! What a value of a type is asked for, one field at a time: the flags of a command.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{SchemaRef, Schemas, both};

/// One field of an object, or of a union, whose variants are put together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub asked: Asked,
    pub need: Need,
    pub kind: Kind,
    /// About the field, and then about its type. May be empty.
    pub help: String,
}

impl Field {
    /// Whether there must be a value, whatever else is said.
    #[must_use]
    pub fn is_required(&self) -> bool {
        self.asked == Asked::Always && self.need == Need::Value
    }
}

/// When a field belongs to the object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    Always,
    /// Only if the field `tag` has one of these words. With another word it is an error.
    With {
        tag: String,
        words: BTreeSet<String>,
    },
}

/// Whether a field needs a value. Where the variants of a union differ, the last one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    Value,
    /// It may be null, which must be said.
    ValueOrNull,
    /// It may be left out.
    Nothing,
}

/// What one value looks like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// One of these.
    Words(Vec<String>),
    /// A UUID.
    Id,
    /// Text that must not be shown: a password or a token.
    Secret,
    Text,
    Integer,
    Number,
    Boolean,
    /// It has fields of its own. Following these always comes to an end.
    Fields(SchemaRef),
    List(Box<Kind>),
    /// Whatever cannot be said in fields: a map, a type that contains itself, a union without a tag.
    Json,
}

impl Kind {
    /// The word, if there is no other to choose.
    fn only_word(&self) -> Option<&String> {
        let Self::Words(words) = self else {
            return None;
        };
        let [word] = words.as_slice() else {
            return None;
        };
        Some(word)
    }
}

type Fields = BTreeMap<String, Field>;

/// One use of a type.
struct Use {
    kind: Kind,
    may_be_null: bool,
    help: Option<String>,
}

impl Schemas {
    /// The fields of an object or of a tagged union, by name. `None` for anything else, which can only
    /// be given as a whole.
    #[must_use]
    pub fn fields(&self, schema: &SchemaRef) -> Option<Vec<Field>> {
        let definition = self.by_name.get(schema.name())?;
        let fields = self.collected(&definition.json, &mut vec![schema.name()])?;
        Some(fields.into_values().collect())
    }

    /// What a single value of this type looks like.
    #[must_use]
    pub fn kind(&self, schema: &SchemaRef) -> Kind {
        self.kind_of(schema.name())
    }

    /// `open` are the types whose fields are being collected.
    fn collected<'a>(&'a self, schema: &Value, open: &mut Vec<&'a str>) -> Option<Fields> {
        if let Some((name, target)) = self.target(schema) {
            if open.contains(&name) {
                return None;
            }
            open.push(name);
            let fields = self.collected(target, open);
            open.pop();
            return fields;
        }
        if let Some(variants) = schema["oneOf"].as_array() {
            let variants = variants.iter().map(|variant| self.collected(variant, open));
            return union(&variants.collect::<Option<Vec<_>>>()?);
        }
        if let Some(parts) = schema["allOf"].as_array() {
            let parts = parts.iter().map(|part| self.collected(part, open));
            return Some(
                parts
                    .collect::<Option<Vec<_>>>()?
                    .into_iter()
                    .flatten()
                    .collect(),
            );
        }
        let required: Vec<&str> = (schema["required"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .collect();
        let properties = schema["properties"].as_object()?.iter();
        let field = |(name, schema): (&String, &Value)| {
            let field = self.field(name, schema, required.contains(&name.as_str()));
            (name.clone(), field)
        };
        Some(properties.map(field).collect())
    }

    fn field(&self, name: &str, schema: &Value, is_required: bool) -> Field {
        let used = self.used(schema);
        Field {
            name: name.to_owned(),
            asked: Asked::Always,
            need: match (used.may_be_null, is_required) {
                (true, _) => Need::ValueOrNull,
                (false, true) => Need::Value,
                (false, false) => Need::Nothing,
            },
            kind: used.kind,
            help: used.help.unwrap_or_default(),
        }
    }

    fn used(&self, schema: &Value) -> Use {
        let here = schema["description"].as_str();
        if let Some((name, target)) = self.target(schema) {
            return Use {
                kind: self.kind_of(name),
                may_be_null: is_nullable(target),
                help: both(here, target["description"].as_str()),
            };
        }
        if let Some(variants) = schema["oneOf"].as_array() {
            let others: Vec<_> = variants.iter().filter(|it| !is_null(it)).collect();
            if let [only] = others.as_slice() {
                let inner = self.used(only);
                return Use {
                    may_be_null: inner.may_be_null || is_nullable(schema),
                    help: both(here, inner.help.as_deref()),
                    kind: inner.kind,
                };
            }
        }
        Use {
            kind: self.plain(schema),
            may_be_null: is_nullable(schema),
            help: here.map(str::to_owned),
        }
    }

    fn kind_of(&self, name: &str) -> Kind {
        let Some(definition) = self
            .by_name
            .get(name)
            .filter(|_| !self.endless.contains(name))
        else {
            return Kind::Json;
        };
        match self.collected(&definition.json, &mut vec![]) {
            Some(_) => Kind::Fields(SchemaRef(name.to_owned())),
            None => self.used(&definition.json).kind,
        }
    }

    /// The kind of a schema that is neither a reference nor an object with a name.
    fn plain(&self, schema: &Value) -> Kind {
        if let Some(words) = schema["enum"].as_array() {
            let words = words.iter().map(|word| word.as_str().map(str::to_owned));
            return words.collect::<Option<_>>().map_or(Kind::Json, Kind::Words);
        }
        if let Some(variants) = schema["oneOf"].as_array() {
            let kinds = variants.iter().map(|variant| self.used(variant).kind);
            return kinds.reduce(joined).unwrap_or(Kind::Json);
        }
        let types = &schema["type"];
        let types = types
            .as_array()
            .map_or(std::slice::from_ref(types), Vec::as_slice);
        let types = types.iter().filter_map(Value::as_str);
        let types: Vec<&str> = types.filter(|kind| *kind != "null").collect();
        match types.as_slice() {
            ["string"] => text(schema["format"].as_str()),
            ["integer"] => Kind::Integer,
            ["number"] => Kind::Number,
            ["boolean"] => Kind::Boolean,
            ["array"] if schema["items"].is_object() && schema["prefixItems"].is_null() => {
                Kind::List(Box::new(self.used(&schema["items"]).kind))
            }
            _ => Kind::Json,
        }
    }
}

fn is_null(schema: &Value) -> bool {
    schema["type"] == "null"
}

/// Whether null is one of the types or one of the variants.
fn is_nullable(schema: &Value) -> bool {
    let types = schema["type"].as_array().into_iter().flatten();
    let variants = schema["oneOf"].as_array().into_iter().flatten();
    types.into_iter().any(|kind| kind == "null") || variants.into_iter().any(is_null)
}

fn text(format: Option<&str>) -> Kind {
    match format {
        Some("uuid") => Kind::Id,
        Some("secret" | "password") => Kind::Secret,
        Some(_) | None => Kind::Text,
    }
}

/// The variants of a union as one object. `None` if no field tells them apart, or if one of them is a
/// union again.
fn union(variants: &[Fields]) -> Option<Fields> {
    let mut all = variants.iter().flat_map(BTreeMap::values);
    if all.any(|field| field.asked != Asked::Always) {
        return None;
    }
    let tag = tag(variants)?;
    let word = |variant: &Fields| variant.get(&tag)?.kind.only_word().cloned();
    let names: BTreeSet<&String> = variants.iter().flat_map(BTreeMap::keys).collect();
    let field = |name: &&String| {
        let with: Vec<_> = (variants.iter())
            .filter(|it| it.contains_key(*name))
            .collect();
        let found = with
            .iter()
            .filter_map(|variant| variant.get(*name).cloned());
        let mut field = found.reduce(merged)?;
        if with.len() < variants.len() {
            field.asked = Asked::With {
                tag: tag.clone(),
                words: with.iter().filter_map(|variant| word(variant)).collect(),
            };
        }
        Some((field.name.clone(), field))
    };
    Some(names.iter().filter_map(field).collect())
}

/// The field that every variant has with one word of its own.
fn tag(variants: &[Fields]) -> Option<String> {
    let is_tag = |name: &&String| {
        let words = (variants.iter()).filter_map(|variant| variant.get(*name)?.kind.only_word());
        words.collect::<BTreeSet<_>>().len() == variants.len()
    };
    variants.first()?.keys().find(is_tag).cloned()
}

fn merged(one: Field, other: Field) -> Field {
    Field {
        need: one.need.max(other.need),
        kind: joined(one.kind, other.kind),
        help: if one.help == other.help || other.help.is_empty() {
            one.help
        } else if one.help.is_empty() {
            other.help
        } else {
            format!("{}\n{}", one.help, other.help)
        },
        ..one
    }
}

/// Words are put together. Anything else has to be the same in both.
fn joined(one: Kind, other: Kind) -> Kind {
    match (one, other) {
        (Kind::Words(mut words), Kind::Words(more)) => {
            for word in more {
                if !words.contains(&word) {
                    words.push(word);
                }
            }
            Kind::Words(words)
        }
        (one, other) if one == other => one,
        _ => Kind::Json,
    }
}
