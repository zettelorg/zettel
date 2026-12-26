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
pub(crate) struct Reply {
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

    pub(crate) fn insert(&mut self, name: &str, value: impl Into<Value>) {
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

    pub(crate) fn remove(&mut self, name: &str) {
        self.fields.remove(name);
    }

    /// All of it as it is sent, in pieces.
    pub(crate) fn written(self) -> impl Iterator<Item = Bytes> + Send + 'static {
        let fields = self.fields.into_iter().enumerate();
        let fields = fields.flat_map(|(at, (name, value))| {
            once(before(at, &name).into()).chain(Writer::new(value))
        });
        once(BEGIN.into()).chain(fields).chain(once(END.into()))
    }

    #[cfg(test)]
    pub(crate) fn into_value(self) -> Value {
        let written: Vec<Bytes> = self.written().collect();
        serde_json::from_slice(&written.concat()).unwrap()
    }

    /// What [`Reply::written`] gives will have this length.
    pub(crate) fn length(&self) -> Length {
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
