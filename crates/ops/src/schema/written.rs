//! A type written out: a schema that stands by itself.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{SchemaRef, Schemas, both, children, reference};

/// The references in `schema` and in `defs` are `#/$defs/<name>`, so `defs` belongs in the `$defs` of
/// whatever the schema is put into. Two of them can be put together: a name means the same in both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub schema: Value,
    pub defs: BTreeMap<String, Value>,
}

impl Schemas {
    /// Types that consist of others and are used more than once go to `defs`. All others are written
    /// where they are used. Extensions (`x-…`) are left out, and so are patterns: they are long, not every
    /// program can read them, and the server checks what they say.
    #[must_use]
    pub fn written_out(&self, schema: &SchemaRef) -> Written {
        let shared = self.shared(schema);
        let write = |name: &str| {
            let definition = self.by_name.get(name);
            definition.map_or(Value::Null, |it| self.expanded(it.json.clone(), &shared))
        };
        let defs = shared.iter().map(|name| ((*name).to_owned(), write(name)));
        let defs = defs.collect();
        let root = json!({ "$ref": format!("{}{schema}", super::PREFIX) });
        Written {
            schema: self.expanded(root, &shared),
            defs,
        }
    }

    /// A type that contains itself is always one of these: it is used from outside and from inside. So
    /// writing the others out comes to an end.
    fn shared(&self, root: &SchemaRef) -> BTreeSet<&str> {
        let reachable = self.reachable(root);
        let mut uses: BTreeMap<&str, usize> = BTreeMap::new();
        let inner = (reachable.iter()).flat_map(|schema| self.contained(schema.name()));
        let root = self.by_name.get_key_value(root.name());
        for name in root.map(|(name, _)| name.as_str()).into_iter().chain(inner) {
            *uses.entry(name).or_default() += 1;
        }
        let is_composed = |name: &str| self.by_name.get(name).is_some_and(|it| it.is_composed);
        uses.into_iter()
            .filter(|(name, count)| *count > 1 && is_composed(name))
            .map(|(name, _)| name)
            .collect()
    }

    fn expanded(&self, mut schema: Value, shared: &BTreeSet<&str>) -> Value {
        if let Some(name) = reference(&schema) {
            if shared.contains(name) {
                schema["$ref"] = format!("#/$defs/{name}").into();
                return schema;
            }
            if let Some((_, target)) = self.target(&schema) {
                return with_what_is_said_here(self.expanded(target.clone(), shared), schema);
            }
        }
        if let Some(keywords) = schema.as_object_mut() {
            keywords.retain(|keyword, _| !keyword.starts_with("x-") && keyword != "pattern");
        }
        for (_, child) in children(&mut schema) {
            *child = self.expanded(child.take(), shared);
        }
        schema
    }
}

/// `whole` in the place of the reference `here`, with its description and whatever else is beside it.
fn with_what_is_said_here(mut whole: Value, here: Value) -> Value {
    let description = both(here["description"].as_str(), whole["description"].as_str());
    if let (Some(whole), Value::Object(here)) = (whole.as_object_mut(), here) {
        whole.extend(here.into_iter().filter(|(keyword, _)| keyword != "$ref"));
        whole.extend(description.map(|text| ("description".to_owned(), text.into())));
    }
    whole
}
