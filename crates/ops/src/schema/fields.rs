//! What a value of a type is asked for, one field at a time: the flags of a command.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{SchemaRef, Schemas, both, look_into};

/// The fields of an object, or of a union, whose variants are put together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fields {
    /// By name.
    pub all: Vec<Field>,
    /// For a union: the field whose word says which variant it is.
    pub tag: Option<String>,
}

/// One field of an object or of a union.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub asked: Asked,
    pub need: Need,
    pub kind: Kind,
    /// The type it has, if that has a name of its own.
    pub of: Option<SchemaRef>,
    /// About the field, and then about its type. May be empty.
    pub help: String,
    /// Whether it is only still taken from older programs. No command and no tool shows it.
    pub is_deprecated: bool,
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
    /// A UUID, of what this type is the id of.
    Id(SchemaRef),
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
    Json {
        /// Whether a value in it, at any depth, must not be shown.
        has_secret: bool,
    },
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

type ByName = BTreeMap<String, Field>;

/// [`Fields`] while they are put together.
struct Collected {
    fields: ByName,
    tag: Option<String>,
}

/// One use of a type.
struct Use {
    kind: Kind,
    of: Option<SchemaRef>,
    may_be_null: bool,
    help: Option<String>,
}

impl Schemas {
    /// The fields of an object or of a tagged union, by name. `None` for anything else, which can only
    /// be given as a whole.
    #[must_use]
    pub fn fields(&self, schema: &SchemaRef) -> Option<Fields> {
        let definition = self.by_name.get(schema.name())?;
        let found = self.collected(&definition.json, &mut vec![schema.name()])?;
        Some(Fields {
            all: found.fields.into_values().collect(),
            tag: found.tag,
        })
    }

    /// What a single value of this type looks like.
    #[must_use]
    pub fn kind(&self, schema: &SchemaRef) -> Kind {
        self.kind_of(schema.name())
    }

    /// `open` are the types whose fields are being collected.
    fn collected<'a>(&'a self, schema: &Value, open: &mut Vec<&'a str>) -> Option<Collected> {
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
            return self.union(&variants.collect::<Option<Vec<_>>>()?);
        }
        if let Some(parts) = schema["allOf"].as_array() {
            let parts = parts.iter().map(|part| self.collected(part, open));
            let mut whole = Collected {
                fields: ByName::new(),
                tag: None,
            };
            for part in parts.collect::<Option<Vec<_>>>()? {
                whole.fields.extend(part.fields);
                whole.tag = whole.tag.or(part.tag);
            }
            return Some(whole);
        }
        let required: Vec<&str> = (schema["required"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .collect();
        let properties = schema["properties"].as_object()?.iter();
        let field = |(name, schema): (&String, &Value)| {
            let field = self.field(name, schema, required.contains(&name.as_str()));
            (name.clone(), field)
        };
        Some(Collected {
            fields: properties.map(field).collect(),
            tag: None,
        })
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
            of: used.of,
            help: used.help.unwrap_or_default(),
            is_deprecated: schema["deprecated"] == true,
        }
    }

    fn used(&self, schema: &Value) -> Use {
        let here = schema["description"].as_str();
        if let Some((name, target)) = self.target(schema) {
            return Use {
                kind: self.kind_of(name),
                of: Some(SchemaRef(name.to_owned())),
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
                    of: inner.of,
                    kind: inner.kind,
                };
            }
        }
        Use {
            kind: self.plain(schema),
            of: None,
            may_be_null: is_nullable(schema),
            help: here.map(str::to_owned),
        }
    }

    fn kind_of(&self, name: &str) -> Kind {
        let schema = SchemaRef(name.to_owned());
        let Some(definition) = self.by_name.get(name) else {
            return Kind::Json { has_secret: false };
        };
        if self.endless.contains(name) {
            let has_secret = self.secret_in(&schema).is_some();
            return Kind::Json { has_secret };
        }
        if definition.json["format"] == "uuid" {
            return Kind::Id(schema);
        }
        match self.collected(&definition.json, &mut vec![]) {
            Some(_) => Kind::Fields(schema),
            None => self.used(&definition.json).kind,
        }
    }

    /// Something that can only be given as a whole.
    fn whole(&self, schema: &Value) -> Kind {
        let mut references = Vec::new();
        let has_secret = look_into(&mut schema.clone(), &mut references);
        let in_types =
            (references.into_iter()).any(|name| self.secret_in(&SchemaRef(name)).is_some());
        Kind::Json {
            has_secret: has_secret || in_types,
        }
    }

    fn has_secret(&self, kind: &Kind) -> bool {
        match kind {
            Kind::Secret => true,
            Kind::Json { has_secret } => *has_secret,
            Kind::Fields(schema) => self.secret_in(schema).is_some(),
            Kind::List(items) => self.has_secret(items),
            Kind::Words(_)
            | Kind::Id(_)
            | Kind::Text
            | Kind::Integer
            | Kind::Number
            | Kind::Boolean => false,
        }
    }

    /// The kind of a schema that is neither a reference nor an object with a name.
    fn plain(&self, schema: &Value) -> Kind {
        if let Some(words) = schema["enum"].as_array() {
            let words = words.iter().map(|word| word.as_str().map(str::to_owned));
            let words = words.collect::<Option<_>>().map(Kind::Words);
            return words.unwrap_or_else(|| self.whole(schema));
        }
        if let Some(variants) = schema["oneOf"].as_array() {
            let kinds = variants.iter().map(|variant| self.used(variant).kind);
            let kind = kinds.reduce(|one, other| self.joined(one, other));
            return kind.unwrap_or_else(|| self.whole(schema));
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
            _ => self.whole(schema),
        }
    }

    /// The variants of a union as one object. `None` if no field tells them apart, or if one of them is a
    /// union again.
    fn union(&self, variants: &[Collected]) -> Option<Collected> {
        if variants.iter().any(|variant| variant.tag.is_some()) {
            return None;
        }
        let variants: Vec<&ByName> = variants.iter().map(|variant| &variant.fields).collect();
        let tag = tag(&variants)?;
        let word = |variant: &ByName| variant.get(&tag)?.kind.only_word().cloned();
        let names: BTreeSet<&String> = variants.iter().flat_map(|variant| variant.keys()).collect();
        let field = |name: &&String| {
            let with: Vec<_> = (variants.iter())
                .filter(|it| it.contains_key(*name))
                .collect();
            let found = with
                .iter()
                .filter_map(|variant| variant.get(*name).cloned());
            let mut field = found.reduce(|one, other| self.merged(one, other))?;
            if with.len() < variants.len() {
                field.asked = Asked::With {
                    tag: tag.clone(),
                    words: with.iter().filter_map(|variant| word(variant)).collect(),
                };
            }
            Some((field.name.clone(), field))
        };
        let fields = names.iter().filter_map(field).collect();
        Some(Collected {
            fields,
            tag: Some(tag),
        })
    }

    fn merged(&self, one: Field, other: Field) -> Field {
        Field {
            need: one.need.max(other.need),
            kind: self.joined(one.kind, other.kind),
            of: one.of.filter(|of| other.of.as_ref() == Some(of)),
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
    fn joined(&self, one: Kind, other: Kind) -> Kind {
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
            (one, other) => Kind::Json {
                has_secret: self.has_secret(&one) || self.has_secret(&other),
            },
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
        Some("secret" | "password") => Kind::Secret,
        Some(_) | None => Kind::Text,
    }
}

/// The field that every variant has with one word of its own.
fn tag(variants: &[&ByName]) -> Option<String> {
    let is_tag = |name: &&String| {
        let words = (variants.iter()).filter_map(|variant| variant.get(*name)?.kind.only_word());
        words.collect::<BTreeSet<_>>().len() == variants.len()
    };
    variants.first()?.keys().find(is_tag).cloned()
}
