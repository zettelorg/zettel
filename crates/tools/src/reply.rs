//! What a tool answers, as the bytes that its route has sent. Only what this crate itself has to know is read.

use std::collections::BTreeMap;
use std::iter::once;

use axum::body::Bytes;
use serde_json::value::RawValue;
use serde_json::{Map, Value};

use crate::written::{Length, Writer, is_compact};

/// An object, because clients want one. Its fields are JSON, and parts of the same bytes for as long as nobody
/// puts others in their place.
#[derive(Debug, Clone, Default)]
pub struct Reply {
    fields: BTreeMap<String, Bytes>,
}

impl Reply {
    /// For a route that has done what it was asked for, and has nothing to say.
    pub(crate) fn done() -> Self {
        Map::from_iter([("done".to_owned(), true.into())]).into()
    }

    /// A list becomes `{ "items": [...] }`. `None` if these are no list and no object, or not written as the
    /// routes do it.
    pub(crate) fn read(json: &Bytes) -> Option<Self> {
        if !is_compact(json) {
            return None;
        }
        let part = |value: &RawValue| json.slice_ref(value.get().as_bytes());
        let fields = if json.first() == Some(&b'[') {
            let list: &RawValue = serde_json::from_slice(json).ok()?;
            BTreeMap::from([("items".to_owned(), part(list))])
        } else {
            let fields: BTreeMap<String, &RawValue> = serde_json::from_slice(json).ok()?;
            let fields = fields.into_iter();
            fields.map(|(name, value)| (name, part(value))).collect()
        };
        Some(Self { fields })
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Bytes> {
        self.fields.get(name)
    }

    pub fn insert(&mut self, name: &str, value: impl Into<Value>) {
        let value = value.into().to_string().into();
        self.fields.insert(name.to_owned(), value);
    }

    /// The same with `list` instead of the field of this name. The bytes from before are not needed any more.
    pub(crate) fn with_part(self, name: &str, list: &[&RawValue]) -> Self {
        let items: Vec<_> = list.iter().map(|item| item.get()).collect();
        let part = Bytes::from(format!("[{}]", items.join(",")));
        let fields = self.fields.into_iter().map(|(field, value)| {
            let value = if field == name {
                part.clone()
            } else {
                Bytes::copy_from_slice(&value)
            };
            (field, value)
        });
        Self {
            fields: fields.collect(),
        }
    }

    /// The same with what `change` makes of each field, which it gets as a value: only for an answer that is small.
    pub(crate) fn with_each(self, change: impl Fn(&mut Value)) -> Self {
        let fields = self.fields.into_iter().map(|(name, json)| {
            let changed = serde_json::from_slice::<Value>(&json).map(|mut value| {
                change(&mut value);
                Bytes::from(value.to_string())
            });
            // A field that cannot be read stays as it is.
            (name, changed.unwrap_or(json))
        });
        Self {
            fields: fields.collect(),
        }
    }

    pub(crate) fn remove(&mut self, name: &str) {
        self.fields.remove(name);
    }

    /// The fields as they are sent: by name, but the longest one last. A client that cuts a long answer short has all the
    /// rest of it then, such as how many parts a text has, and which version it is.
    fn in_order(self) -> impl Iterator<Item = (String, Bytes)> + Send + 'static {
        let mut fields = self.fields;
        let longest = fields.iter().max_by_key(|(_, value)| value.len());
        let longest = longest.map(|(name, _)| name.clone());
        let longest = longest.and_then(|name| fields.remove_entry(&name));
        fields.into_iter().chain(longest)
    }

    /// All of it as it is sent, in pieces.
    pub fn written(self) -> impl Iterator<Item = Bytes> + Send + 'static {
        let fields = self.in_order().enumerate();
        let fields = fields.flat_map(|(at, (name, value))| {
            once(before(at, &name).into()).chain(Writer::new(value))
        });
        once(BEGIN.into()).chain(fields).chain(once(END.into()))
    }

    /// Puts an object in the place of the field `name`, as it is here: what is shown to a model is made once, at the end.
    pub(crate) fn put(&mut self, name: &str, object: &Self) {
        let fields = object.fields.iter().enumerate();
        let fields =
            fields.map(|(at, (name, value))| [before(at, name).as_bytes(), value].concat());
        let fields: Vec<u8> = fields.flatten().collect();
        let object = [BEGIN.as_bytes(), &fields, END.as_bytes()].concat();
        self.fields.insert(name.to_owned(), object.into());
    }

    #[cfg(test)]
    pub(crate) fn into_value(self) -> Value {
        let written: Vec<Bytes> = self.written().collect();
        serde_json::from_slice(&written.concat()).unwrap()
    }

    /// What [`Reply::written`] gives will have this length, which is the same in every order.
    #[must_use]
    pub fn length(&self) -> Length {
        let mut length = Length::default();
        length.add(BEGIN.as_bytes());
        for (at, (name, value)) in self.fields.iter().enumerate() {
            length.add(before(at, name).as_bytes());
            length.add(value);
        }
        length.add(END.as_bytes());
        length
    }
}

impl From<Map<String, Value>> for Reply {
    fn from(fields: Map<String, Value>) -> Self {
        let mut reply = Self::default();
        for (name, value) in fields {
            reply.insert(&name, value);
        }
        reply
    }
}

const BEGIN: &str = "{";
const END: &str = "}";

/// What stands before the value of a field.
fn before(at: usize, name: &str) -> String {
    let comma = if at == 0 { "" } else { "," };
    format!("{comma}{}:", Value::from(name))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn written(fields: Value) -> String {
        let Value::Object(fields) = fields else {
            panic!("no object: {fields}");
        };
        let reply = Reply::from(fields);
        let length = reply.length().plain;
        let written: Vec<Bytes> = reply.written().collect();
        let written = String::from_utf8(written.concat()).unwrap();
        assert_eq!(length, written.len());
        written
    }

    /// Whatever cuts it off leaves the fields that say how to go on.
    #[test]
    fn the_longest_field_is_the_last_one() {
        let text = "Peas and more peas";
        let read = json!({ "version": "1f", "markdown": text, "parts": 3, "part": 1 });
        let expected = format!(r#"{{"part":1,"parts":3,"version":"1f","markdown":"{text}"}}"#);
        assert_eq!(written(read), expected);
        assert_eq!(written(json!({ "done": true })), r#"{"done":true}"#);
        assert_eq!(written(json!({})), "{}");
    }
}
