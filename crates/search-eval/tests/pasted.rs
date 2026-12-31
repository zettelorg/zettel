//! Whoever pastes a title, or types it to its end, finds that page first, in a workspace of any size.

use std::collections::BTreeMap;

use anyhow::Result;
use zettel_index::Filters;
use zettel_search_eval::corpus::{Corpus, Page};
use zettel_search_eval::random::Random;
use zettel_search_eval::texts::{in_memory, lists_of_ana};
use zettel_search_eval::titles::{index, readable};
use zettel_text::{TitleWord, title_words};

/// Pages of all workspaces, of which about seven in ten are readable.
const PAGES: u32 = 29_000;
/// How many titles of the workspace are tried, besides those of [`shapes`].
const SAMPLE: u32 = 100;

/// Titles of every shape that the query language or the cut to the best candidates could trip over,
/// each among many others like it.
fn shapes(random: &mut Random) -> Vec<String> {
    let mut titles = Vec::new();
    for day in 1..=28 {
        for month in 1..=12 {
            for year in 2020..=2026 {
                titles.push(format!("{year}-{month:02}-{day:02}"));
            }
            titles.push(format!("{day:02}.{month:02}.2025"));
            titles.push(format!("Standup {day}/{month}/2026"));
        }
    }
    for a in 0..12 {
        for b in 0..12 {
            for c in 0..6 {
                titles.push(format!("Release v{a}.{b}.{c}"));
                titles.push(format!("{a}.{b}.{c}"));
                titles.push(format!("192.168.{a}.{b}{c}"));
            }
            titles.push(format!("Notes - Emma {a} -old {b}"));
            titles.push(format!("-draft {a}-{b}"));
            titles.push(format!("How to do the {a} of {b}, and what it is"));
            titles.push(format!("Say \"hello {a}\" to \"all {b}"));
            titles.push(format!("wi-fi_pass-word-{a} get{b}UserName"));
            titles.push(format!("東京都の会議{a}・メモ{b}"));
            titles.push(format!("🎄 Party {a} 🎉{b}"));
            titles.push(format!("Größe & Café №{a}: C++ / C# {b}"));
            titles.push(format!("18 000 {a} 18,{b}00 Don't"));
        }
    }
    for length in [40, 200, 255, 256, 400] {
        titles.push("x".repeat(length));
        titles.push(format!("Key {}", "Ab9".repeat(length)));
    }
    let words = [
        "plan", "report", "the", "-", "a", "2025", "\"annual", "review", "wi-fi", "to",
    ];
    for _ in 0..20 {
        let mut long = String::new();
        while long.len() < 500 {
            long.push_str(random.pick(&words));
            long.push(' ');
        }
        titles.push(long);
    }
    titles
}

/// The words of a title. Titles with the same words cannot be told apart by them.
fn words(title: &str) -> Vec<String> {
    let words = title_words(title).words;
    words
        .iter()
        .map(TitleWord::text)
        .map(str::to_owned)
        .collect()
}

/// The pages of the workspace, and more of every shape.
fn pages(random: &mut Random) -> Result<(Vec<Page>, Vec<String>)> {
    let corpus = Corpus::new(1, PAGES)?;
    let mut pages: Vec<_> = readable(&corpus).collect();
    for page in &mut pages {
        // Whole texts would take a debug build a minute.
        page.blocks.truncate(2);
    }
    assert!(pages.len() > 20_000);
    let shapes = shapes(random);
    let like = pages[0].clone();
    pages.extend((PAGES..).zip(&shapes).map(|(number, title)| Page {
        number,
        title: title.clone(),
        age: 500.0,
        visits: None,
        favourite: false,
        ..like.clone()
    }));
    Ok((pages, shapes))
}

/// Fails if somebody who pastes one of the titles gets another page first.
fn check(first: impl Fn(&str) -> Option<u32>, (pages, shapes): &(Vec<Page>, Vec<String>)) {
    let titles: BTreeMap<u32, &String> = pages
        .iter()
        .map(|page| (page.number, &page.title))
        .collect();
    let mut random = Random::for_item(8, 8);
    let own = &pages[..pages.len() - shapes.len()];
    let sampled = (0..SAMPLE).map(|_| random.pick(own).title.clone());
    let sample: Vec<String> = sampled
        .chain(shapes.iter().step_by(31).cloned())
        .chain(shapes.iter().rev().take(40).cloned())
        .collect();
    let mut lost = Vec::new();
    for (at, title) in sample.iter().enumerate() {
        let wanted = words(title);
        let mut texts = vec![title.clone()];
        if at % 5 == 0 {
            texts.extend([format!("  {title} "), title.to_uppercase()]);
        }
        for text in texts.into_iter().filter(|_| !wanted.is_empty()) {
            let found = first(&text).and_then(|number| titles.get(&number));
            if found.is_none_or(|found| words(found) != wanted) {
                lost.push((text, found));
            }
        }
    }
    let shown = lost.get(..20).unwrap_or(&lost);
    assert!(
        lost.is_empty(),
        "{} titles were lost: {shown:#?}",
        lost.len()
    );
}

#[test]
fn every_title_finds_itself_in_the_browser() {
    let pages = pages(&mut Random::for_item(7, 7)).unwrap();
    let index = index(&pages.0);
    check(
        |text| index.search(text).first().map(|hit| hit.number),
        &pages,
    );
}

/// The texts are full of the same words.
#[test]
fn every_title_finds_itself_on_the_server() {
    let pages = pages(&mut Random::for_item(7, 7)).unwrap();
    let (index, known) = in_memory(pages.0.iter().cloned()).unwrap();
    let (filters, ana) = (Filters::default(), known.ana());
    let first = |text: &str| {
        let view = index
            .view(&lists_of_ana(zettel_index::Comments::Told), known.people())
            .unwrap();
        let rows = known.search(&view, (&filters, &ana), text, 1).unwrap();
        rows.first().map(|row| row.number)
    };
    check(first, &pages);
}
