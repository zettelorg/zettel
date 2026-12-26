//! Lists in a request that may only be so long.

use std::ops::RangeInclusive;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer};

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
    let list = Vec::deserialize(json)?;
    if counts.contains(&list.len()) {
        return Ok(list);
    }
    let (least, most) = counts.into_inner();
    let message = match least {
        0 => format!("at most {most} {what}"),
        least => format!("{least} to {most} {what}"),
    };
    Err(D::Error::custom(message))
}
