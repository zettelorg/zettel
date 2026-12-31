//! What it does with tools that find and read pages, by what was said to it last.

use serde_json::{Value, json};

use crate::Step;

/// How a page is named to a model: `[[s3]]`.
const NAMED: &str = "[[s";

/// What it reads of a page that has rows.
const DATABASE: &str = "This page is a database";

/// How much of a page it repeats.
const REPEATED: usize = 120;

/// All text in `content`, which is a text, or blocks with texts in them.
fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .map(|block| match block["type"].as_str() {
                Some("tool_result") => text_of(&block["content"]),
                _ => block["text"].as_str().unwrap_or_default().to_owned(),
            })
            .collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => String::new(),
    }
}

fn is_result(message: &Value) -> bool {
    let is_block = |block: &Value| block["type"] == "tool_result";
    let blocks = message["content"].as_array();
    message["role"] == "tool" || blocks.is_some_and(|blocks| blocks.iter().any(is_block))
}

/// The number of the first page that `text` names.
fn first_page(text: &str) -> Option<u32> {
    let (_, rest) = text.split_once(NAMED)?;
    rest.split("]]").next()?.parse().ok()
}

pub(crate) fn next_step(body: &Value) -> Step {
    let messages = body["messages"].as_array().map_or(&[][..], Vec::as_slice);
    let is_question = |message: &&Value| message["role"] == "user" && !is_result(message);
    let question = messages.iter().rfind(is_question);
    let question = question.map(|message| text_of(&message["content"]));
    let since = messages.iter().rev().take_while(|it| !is_question(it));
    // The newest first.
    let results: Vec<String> = since
        .filter(|message| is_result(message))
        .map(|message| text_of(&message["content"]))
        .collect();
    let page = results.last().and_then(|found| first_page(found));
    let may_call = body["tool_choice"] != "none" && body["tool_choice"]["type"] != "none";
    match (results.as_slice(), page) {
        ([], _) if may_call => Step::Call {
            name: "search_pages".to_owned(),
            input: json!({ "words": question }),
        },
        ([_], Some(page)) if may_call => Step::Call {
            name: "read_page".to_owned(),
            input: json!({ "page": page }),
        },
        ([read, _], Some(page)) if may_call && read.contains(DATABASE) => Step::Call {
            name: "ask_database".to_owned(),
            input: json!({ "database": page }),
        },
        ([read, ..], Some(page)) => {
            let text = read
                .split_once("\n\n")
                .map_or(read.as_str(), |(_, text)| text);
            let text: String = text.chars().take(REPEATED).collect();
            Step::Say(format!("Your page says: {} [[s{page}]]", text.trim()))
        }
        _ => Step::Say("There is nothing about that in your pages.".to_owned()),
    }
}
