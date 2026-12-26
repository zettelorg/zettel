//! Values of attributes, exactly as browsers store them.

use std::collections::BTreeMap;

use serde_json::{Map, Value as Json};

use super::lib0::MAX_SAFE_INTEGER;

/// A number as JavaScript has it, so never infinite and never "not a number".
///
/// Two are equal only when they are the same to the bit, which tells `0` from `-0`.
#[derive(Debug, Clone, Copy)]
pub struct Number(f64);

impl Number {
    /// `None` for what is infinite or not a number.
    #[must_use]
    pub fn new(value: f64) -> Option<Self> {
        value.is_finite().then_some(Self(value))
    }

    #[must_use]
    pub fn as_f64(self) -> f64 {
        self.0
    }

    /// The number as an integer, `None` when it has a fraction or is too large to be exact.
    #[must_use]
    pub fn as_i64(self) -> Option<i64> {
        // Rust writes a float out exactly, and one without a fraction as an integer.
        let integer: i64 = self.0.to_string().parse().ok()?;
        (integer.unsigned_abs() <= MAX_SAFE_INTEGER).then_some(integer)
    }

    fn fits_a_mark(self) -> bool {
        let integer = self.as_i64().map(i32::try_from);
        // The last part keeps out `-0`.
        matches!(integer, Some(Ok(integer)) if Self::from(integer) == self)
    }
}

impl PartialEq for Number {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Eq for Number {}

impl From<i32> for Number {
    fn from(value: i32) -> Self {
        Self(f64::from(value))
    }
}

/// The value of one attribute, of an element or of a mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrValue {
    /// The same as no attribute at all. Browsers leave these out of elements but not out of marks.
    Null,
    Bool(bool),
    Number(Number),
    Text(String),
    /// Anything else a peer wrote, such as the list of column widths of a table.
    Opaque(OpaqueValue),
}

impl AttrValue {
    #[must_use]
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Null | Self::Bool(_) | Self::Number(_) | Self::Opaque(_) => None,
        }
    }

    /// The value as JSON, see [`OpaqueValue::to_json`].
    #[must_use]
    pub fn to_json(&self) -> Json {
        match self {
            Self::Null => Json::Null,
            Self::Bool(value) => Json::Bool(*value),
            Self::Number(number) => json_number(*number),
            Self::Text(text) => Json::String(text.clone()),
            Self::Opaque(value) => value.to_json(),
        }
    }

    pub(super) fn from_raw(raw_value: RawValue) -> Self {
        let number = match &raw_value {
            RawValue::Null => return Self::Null,
            RawValue::Bool(value) => return Self::Bool(*value),
            RawValue::Text(text) => return Self::Text(text.clone()),
            RawValue::Integer(value) => Some(Number::from(*value)),
            RawValue::Float32(bits) => Number::new(f64::from(f32::from_bits(*bits))),
            RawValue::Float64(bits) => Number::new(f64::from_bits(*bits)),
            RawValue::Undefined
            | RawValue::BigInt(_)
            | RawValue::List(_)
            | RawValue::Object(_)
            | RawValue::Bytes(_)
            | RawValue::NestedType => None,
        };
        number.map_or(Self::Opaque(OpaqueValue(raw_value)), Self::Number)
    }

    /// Marks are stored as JSON, and the engine changes some numbers when it writes that JSON
    /// again. Integers of 32 bits survive; no other number is let into a mark.
    pub(super) fn fits_a_mark(&self) -> bool {
        match self {
            Self::Null | Self::Bool(_) | Self::Text(_) => true,
            Self::Number(number) => number.fits_a_mark(),
            Self::Opaque(value) => value.fits_a_mark(),
        }
    }

    pub(super) fn weight(&self) -> usize {
        match self {
            Self::Null | Self::Bool(_) | Self::Number(_) => 9,
            Self::Text(text) => text.len(),
            Self::Opaque(value) => value.0.weight(),
        }
    }
}

fn json_number(number: Number) -> Json {
    match number.as_i64() {
        Some(integer) => Json::from(integer),
        None => serde_json::Number::from_f64(number.as_f64()).map_or(Json::Null, Json::Number),
    }
}

impl From<&str> for AttrValue {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for AttrValue {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<bool> for AttrValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i32> for AttrValue {
    fn from(value: i32) -> Self {
        Self::Number(value.into())
    }
}

/// Attributes by name.
pub type Attributes = BTreeMap<String, AttrValue>;

/// A value we have no use for, kept exactly as the peer wrote it. It can be read and copied to
/// another element, but not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpaqueValue(pub(super) RawValue);

impl OpaqueValue {
    /// The value as JSON. What JSON does not have (`undefined`, `NaN`, bytes, a nested Yjs type)
    /// becomes `null`.
    #[must_use]
    pub fn to_json(&self) -> Json {
        self.0.to_json()
    }

    pub(super) fn fits_a_mark(&self) -> bool {
        self.0.fits_a_mark()
    }
}

/// lib0's `Any`, with floats as their bits so that equal means identical.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RawValue {
    Undefined,
    Null,
    Bool(bool),
    Integer(i32),
    Float32(u32),
    Float64(u64),
    BigInt(i64),
    Text(String),
    List(Vec<Self>),
    Object(BTreeMap<String, Self>),
    Bytes(Vec<u8>),
    /// A nested Yjs type. Only a crafted update puts one in an attribute.
    NestedType,
}

impl RawValue {
    fn to_json(&self) -> Json {
        let float = |value| Number::new(value).map_or(Json::Null, json_number);
        match self {
            Self::Undefined | Self::Null | Self::Bytes(_) | Self::NestedType => Json::Null,
            Self::Bool(value) => Json::Bool(*value),
            Self::Integer(value) => Json::from(*value),
            Self::Float32(bits) => float(f64::from(f32::from_bits(*bits))),
            Self::Float64(bits) => float(f64::from_bits(*bits)),
            Self::BigInt(value) => Json::from(*value),
            Self::Text(text) => Json::String(text.clone()),
            Self::List(values) => values.iter().map(Self::to_json).collect(),
            Self::Object(entries) => {
                let entries = entries.iter().map(|(key, v)| (key.clone(), v.to_json()));
                Json::Object(entries.collect::<Map<_, _>>())
            }
        }
    }

    fn fits_a_mark(&self) -> bool {
        match self {
            Self::Null | Self::Bool(_) | Self::Integer(_) | Self::Text(_) => true,
            Self::List(values) => values.iter().all(Self::fits_a_mark),
            Self::Object(entries) => entries.values().all(Self::fits_a_mark),
            Self::Undefined
            | Self::Float32(_)
            | Self::Float64(_)
            | Self::BigInt(_)
            | Self::Bytes(_)
            | Self::NestedType => false,
        }
    }

    pub(super) fn has_nested_type(&self) -> bool {
        match self {
            Self::NestedType => true,
            Self::List(values) => values.iter().any(Self::has_nested_type),
            Self::Object(entries) => entries.values().any(Self::has_nested_type),
            Self::Undefined
            | Self::Null
            | Self::Bool(_)
            | Self::Integer(_)
            | Self::Float32(_)
            | Self::Float64(_)
            | Self::BigInt(_)
            | Self::Text(_)
            | Self::Bytes(_) => false,
        }
    }

    fn weight(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Bytes(bytes) => bytes.len(),
            Self::List(values) => values.iter().map(|value| value.weight() + 2).sum(),
            Self::Object(entries) => {
                let weight = |(key, value): (&String, &Self)| key.len() + value.weight() + 4;
                entries.iter().map(weight).sum()
            }
            Self::Undefined
            | Self::Null
            | Self::Bool(_)
            | Self::Integer(_)
            | Self::Float32(_)
            | Self::Float64(_)
            | Self::BigInt(_)
            | Self::NestedType => 9,
        }
    }
}
