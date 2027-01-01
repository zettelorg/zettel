//! What it makes of texts: two are as near as they have words together, whatever their order.

use axum::Json;
use axum::body::{Body, Bytes};
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use futures_util::{StreamExt as _, stream};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::answers::{endless, refusal};
use crate::{MEANING, Misbehaviour, NUMBERS};

/// The model that gives numbers, as it is at the moment.
#[derive(Debug, Clone)]
pub(crate) struct Meaning {
    /// How many numbers it gives for a text.
    pub(crate) size: usize,
    /// How many words of a text it reads. What comes after them it leaves out, and does not say so.
    pub(crate) reads: usize,
    /// Each list has words that mean the same.
    pub(crate) same: Vec<Vec<String>>,
    /// Another one is another model.
    pub(crate) series: u64,
    /// Two texts that are not the same have nothing in common.
    pub(crate) is_senseless: bool,
    /// It refuses a text with this word.
    pub(crate) refuses: Option<String>,
}

/// What any model knows of the world: enough for the questions with which a model is tried.
const KNOWN: [&str; 14] = [
    "boiler heating furnace",
    "mountains hiking cabin",
    "sourdough loaf bread baking",
    "backups deleted directory offsite",
    "allotment soil frost planted",
    "onboarding colleague company",
    "grandmother granny hospital medicine",
    "mattress sore wake",
    "budget courses estimate deadline",
    "moving address couch",
    "quiet loud music",
    "holiday holidaymakers visitors animals",
    "release outage schema",
    "swim water adult",
];

impl Default for Meaning {
    fn default() -> Self {
        Self {
            size: NUMBERS,
            reads: usize::MAX,
            same: KNOWN.map(|same| words(same).collect()).to_vec(),
            series: 0,
            is_senseless: false,
            refuses: None,
        }
    }
}

/// They are in every text, and say nothing.
const COMMON: &str = "what when where which with from that this they them then than does have will would could should \
                      your about into only until after before there their were been also some more most must such";

/// The end of a word says less than its beginning.
fn words(text: &str) -> impl Iterator<Item = String> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words = words.map(str::to_lowercase);
    let says_something = |word: &String| word.len() > 3 && !COMMON.split(' ').any(|it| it == word);
    let words = words.filter(says_something);
    words.map(|word| word.chars().take(5).collect())
}

impl Meaning {
    fn numbers(&self, text: &str) -> Vec<f32> {
        let mut sum = vec![0.0_f32; self.size];
        // So that a text without a word has a direction as well.
        sum[0] = 0.01;
        let words: Vec<String> = if self.is_senseless {
            vec![text.to_owned()]
        } else {
            words(text).take(self.reads).collect()
        };
        for word in words {
            let mut same = self.same.iter();
            let known = same.find(|words| words.contains(&word));
            let meaning = known.and_then(|words| words.first()).unwrap_or(&word);
            for (part, sums) in sum.chunks_mut(32).enumerate() {
                let hash = Sha256::digest(format!("{} {meaning} {part}", self.series));
                for (sum, byte) in sums.iter_mut().zip(hash) {
                    *sum += f32::from(byte) - 127.5;
                }
            }
        }
        sum
    }

    /// These words mean the same from now on.
    pub(crate) fn mean_the_same(&mut self, same: &[&str]) {
        self.same
            .push(same.iter().flat_map(|word| words(word)).collect());
    }
}

pub(crate) fn answer(body: &Value, meaning: &Meaning, how: Option<&Misbehaviour>) -> Response {
    if body["model"] != MEANING {
        return refusal(StatusCode::NOT_FOUND, "there is no such model");
    }
    match how {
        Some(Misbehaviour::Nonsense) => return Body::from("<html>").into_response(),
        Some(Misbehaviour::Endless) => {
            return Body::into_response(endless("{\"data\": [".to_owned(), "1, ".repeat(1 << 10)));
        }
        Some(Misbehaviour::BreakOff) => {
            let breaks = stream::once(async {
                tokio::task::yield_now().await;
                Err(std::io::Error::other("it breaks off here"))
            });
            let begun = stream::iter([Ok(Bytes::from("{\"data\": ["))]);
            return Body::from_stream(begun.chain(breaks)).into_response();
        }
        _ => {}
    }
    let texts = body["input"].as_array().into_iter().flatten();
    let texts: Vec<&str> = texts.filter_map(Value::as_str).collect();
    let refused = meaning.refuses.as_deref();
    if refused.is_some_and(|word| texts.iter().any(|text| text.contains(word))) {
        return refusal(StatusCode::INTERNAL_SERVER_ERROR, "no numbers for this");
    }
    let size = body["dimensions"]
        .as_u64()
        .and_then(|it| usize::try_from(it).ok());
    let data = texts.iter().enumerate().map(|(index, text)| {
        let mut numbers = meaning.numbers(text);
        numbers.truncate(size.unwrap_or(numbers.len()));
        json!({ "object": "embedding", "index": index, "embedding": numbers })
    });
    // Nobody has said that they come in order.
    let data: Vec<Value> = data.rev().collect();
    Json(json!({ "object": "list", "data": data, "model": MEANING })).into_response()
}
