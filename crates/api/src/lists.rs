//! Lists in a request that may only be so long.

use std::ops::RangeInclusive;

use serde::{Deserialize, Deserializer};

use crate::body::left_out;

/// Reads a list of as many things as `counts` allows. `what` stands after the numbers in the message.
pub(crate) fn a_few<'de, D, T>(
    json: D,
    counts: RangeInclusive<usize>,
    what: &str,
) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    checked(Vec::deserialize(json)?, counts, what)
}

/// The same for a list that is not always there. `null` says the same as nothing.
pub(crate) fn a_few_if_any<'de, D, T>(
    json: D,
    counts: RangeInclusive<usize>,
    what: &str,
) -> Result<Option<Vec<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let list = Option::deserialize(json)?;
    list.map(|list| checked(list, counts, what)).transpose()
}

/// The same for a list that may be left out, which is an empty one then. So is `null`.
pub(crate) fn up_to<'de, D, T>(json: D, most: usize, what: &str) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    checked(left_out(json)?, 0..=most, what)
}

fn checked<T, E: serde::de::Error>(
    list: Vec<T>,
    counts: RangeInclusive<usize>,
    what: &str,
) -> Result<Vec<T>, E> {
    if counts.contains(&list.len()) {
        return Ok(list);
    }
    let (least, most) = counts.into_inner();
    let message = match least {
        0 => format!("at most {most} {what}"),
        least => format!("{least} to {most} {what}"),
    };
    Err(E::custom(message))
}
