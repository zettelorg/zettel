//! Texts that somebody marks, what a language model could make of them, and what the server reads in that
//! (`Masked::changed`): the editor puts just these blocks in the place of the text, so its tests begin with them.
//!
//! They are made up by numbers that are the same every time.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::Block;
use zettel_doc::markdown::Masked;

const TEXTS: usize = 36;
const ANSWERS: usize = 5;

/// Numbers in an order that looks like none.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut now = self.0;
        now = (now ^ (now >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        now = (now ^ (now >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let most = u64::try_from(most.max(1)).unwrap_or(u64::MAX);
        usize::try_from((now ^ (now >> 31)) % most).unwrap_or(0)
    }

    fn pick<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }
}

const WORDS: [&str; 14] = [
    "teh",
    "plan",
    "is",
    "good",
    "rent",
    "due",
    "we",
    "milk",
    "été",
    "漢字",
    "👩‍💻",
    "sea",
    "train",
    "late",
];

fn words(dice: &mut Dice) -> String {
    let many = 1 + dice.below(4);
    let words: Vec<_> = (0..many).map(|_| dice.pick(&WORDS)).collect();
    words.join(" ")
}

/// Some pieces of a line, which begins and ends with a word.
fn line(dice: &mut Dice) -> Value {
    let plain = |text: String| json!({ "type": "text", "text": text, "marks": [] });
    let mut line = vec![plain(words(dice) + " ")];
    let number = dice.below(9);
    match dice.below(6) {
        0 => line.push(json!({ "type": "text", "text": words(dice),
                               "marks": [{ "type": "link", "href": format!("https://example.org/{number}") }] })),
        1 => line.push(json!({ "type": "text", "text": words(dice), "marks": [{ "type": "bold" }] })),
        2 => line.push(json!({ "type": "mention", "id": format!("m{}", dice.below(1000)),
                               "user_id": format!("0190b2f0-7c3a-7e4b-9a51-0242ac12000{number}") })),
        3 => line.push(json!({ "type": "page_link",
                               "page_id": format!("0190b2f0-7c3a-7e4b-9a51-0242ac12010{number}") })),
        4 => line.push(json!({ "type": "line_break" })),
        _ => {}
    }
    if line.len() > 1 {
        line.push(plain(format!(" {}", words(dice))));
        return Value::Array(line);
    }
    json!([plain(words(dice))])
}

fn content(dice: &mut Dice) -> Value {
    let cell =
        |dice: &mut Dice| json!({ "kind": "data", "columns": 1, "rows": 1, "text": line(dice) });
    match dice.below(12) {
        0 => {
            json!({ "type": "heading", "level": dice.pick(&["one", "two", "three"]), "text": line(dice) })
        }
        1 | 2 => json!({ "type": "bulleted", "text": line(dice) }),
        3 => json!({ "type": "numbered", "start": null, "text": line(dice) }),
        4 => json!({ "type": "todo", "state": dice.pick(&["open", "done"]), "text": line(dice) }),
        5 => json!({ "type": "quote", "text": line(dice) }),
        6 => {
            json!({ "type": "code", "language": "rust", "long_lines": "scroll", "text": "fn main() {\n}" })
        }
        7 => json!({ "type": "divider" }),
        8 => {
            let rows = (0..2).map(|_| json!({ "cells": [cell(dice), cell(dice)] }));
            json!({ "type": "table", "rows": rows.collect::<Vec<_>>() })
        }
        _ => json!({ "type": "paragraph", "text": line(dice) }),
    }
}

fn text(dice: &mut Dice) -> Result<Vec<Block>> {
    let many = 1 + dice.below(4);
    let mut blocks = Vec::new();
    let mut deepest = 0;
    for number in 0..many {
        // Who marks text begins and ends in a line.
        let is_edge = number == 0 || number + 1 == many;
        let mut now = content(dice);
        while is_edge && now["text"].as_array().is_none() {
            now = content(dice);
        }
        let indent = dice.below(deepest + 1);
        deepest = indent + 1;
        blocks.push(json!({ "id": format!("s{number}"), "indent": indent, "content": now }));
    }
    serde_json::from_value(Value::Array(blocks)).context("a made-up text")
}

/// What a model writes: the text with some of its lines changed, gone, twice, in another order, or with something new.
fn answer(dice: &mut Dice, markdown: &str) -> String {
    let mut parts: Vec<String> = markdown
        .trim_end()
        .split("\n\n")
        .map(str::to_owned)
        .collect();
    for _ in 0..=dice.below(3) {
        let at = dice.below(parts.len());
        let new = match dice.below(4) {
            0 => format!("- {}\n- {}\n  - {}", words(dice), words(dice), words(dice)),
            1 => format!("## {}", words(dice)),
            2 => format!(
                "| {} | {} |\n| --- | --- |\n| {} | {} |",
                words(dice),
                words(dice),
                words(dice),
                words(dice)
            ),
            _ => words(dice),
        };
        match dice.below(9) {
            0 | 1 => {
                let (old, new) = (dice.pick(&WORDS), dice.pick(&WORDS));
                for part in &mut parts {
                    *part = part.replace(old, new);
                }
            }
            2 if parts.len() > 1 => drop(parts.remove(at)),
            3 => parts.insert(at, parts[at].clone()),
            4 => parts.rotate_left(1),
            5 => parts.insert(at, new),
            6 => parts.push(new),
            7 => parts = vec![new],
            _ => parts[at] = format!("{} {}", words(dice), parts[at]),
        }
    }
    parts.join("\n\n") + "\n"
}

pub(super) fn render() -> Result<String> {
    let mut dice = Dice(7);
    let mut cases = Vec::new();
    while cases.len() < TEXTS {
        let sent = text(&mut dice)?;
        let masked = Masked::new(&sent)?;
        let mut answers = Vec::new();
        for _ in 0..ANSWERS {
            answers.push(masked.changed(&answer(&mut dice, masked.markdown()))?);
        }
        // One that puts none of the text's blocks among its own: what stands beside a text can take its place as well.
        answers.push(masked.beside(&answer(&mut dice, masked.markdown()))?);
        cases.push(json!({ "sent": sent, "answers": answers }));
    }
    let mut cases = Value::Array(cases);
    cases.sort_all_objects();
    // One text in a line: nobody reads them, and each number in a line of its own would be a file of its own kind.
    let lines = cases.as_array().into_iter().flatten();
    let lines: Vec<_> = lines.map(serde_json::to_string).collect::<Result<_, _>>()?;
    Ok(format!("[\n{}\n]\n", lines.join(",\n")))
}
