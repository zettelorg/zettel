//! How well, how fast and with how much memory texts are searched in a workspace of any size:
//! `cargo run --release -p zettel-search-eval --example texts -- 125000`. Four pages in five are in the
//! workspace that is searched.

use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use zettel_index::{Filters, Index, Opened, Order};
use zettel_search_eval::corpus::{Corpus, Page};
use zettel_search_eval::data::{independent_queries, queries};
use zettel_search_eval::judge::judge;
use zettel_search_eval::texts::{Known, More, SHOWN, lists_of_ana};

/// Pages that are stored together while an index is built.
const STORED: u32 = 5_000;
/// Texts that are found on very many pages, or that take much work.
const HARD: [&str; 12] = [
    "a",
    "s",
    "co",
    "re",
    "the",
    "how to do this",
    "\"in the\"",
    "\"the s",
    "the and of to in is it for on with as at by from",
    "backpu resotre databse certifcate kuberntes documnet ackowledge retrospectve accesibility",
    "xyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyzxyz",
    "aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm nnnn oooo pppp qqqq",
];

fn main() -> Result<()> {
    let size = std::env::args().nth(1);
    let size = size.map_or(Ok(20_000), |size| size.parse())?;
    let folder = tempfile::tempdir()?;
    let mut out = std::io::stdout();
    let corpus = Corpus::new(1, size)?;
    writeln!(out, "load of the machine: {}", load()?)?;

    let (known, built) = build(&corpus, folder.path())?;
    writeln!(out, "built in {built:.1?} without making the pages")?;
    let start = Instant::now();
    let Opened::Ready(index) = Index::open(folder.path()) else {
        anyhow::bail!("the index is not whole");
    };
    let size = index.size()?;
    writeln!(
        out,
        "{} pages, {} MB, opened and checked in {:.1?}, {}",
        size.pages,
        size.bytes / 1_000_000,
        start.elapsed(),
        memory()?
    )?;
    let start = Instant::now();
    let versions = index.stored()?.len();
    writeln!(out, "{versions} versions listed in {:.1?}", start.elapsed())?;
    for what in ["first", "second"] {
        let start = Instant::now();
        index.view(&lists_of_ana(zettel_index::Comments::Told), known.people())?;
        writeln!(out, "{what} view in {:.1?}", start.elapsed())?;
    }

    keys(&mut out, &corpus, &index, &known)?;
    hard(&mut out, &index, &known)?;
    one_edit(&mut out, &corpus, &index, known)?;
    writeln!(out, "{}, load {}", memory()?, load()?)?;
    Ok(())
}

/// Fills an index as after a loss of it, and says how long that took without making the pages.
fn build(corpus: &Corpus, folder: &Path) -> Result<(Known, Duration)> {
    let index = Index::create(folder)?;
    let mut writer = index.writer()?;
    let mut known = Known::default();
    let mut took = Duration::ZERO;
    let numbers: Vec<u32> = (0..corpus.size())
        .filter(|number| corpus.workspace_of(*number) == 0)
        .collect();
    for numbers in numbers.chunks(usize::try_from(STORED)?) {
        let pages = made(corpus, numbers);
        let start = Instant::now();
        for page in pages {
            known.put(&mut writer, page, More::default())?;
        }
        writer.commit()?;
        took += start.elapsed();
    }
    let start = Instant::now();
    writer.close()?;
    Ok((known, took + start.elapsed()))
}

/// Makes these pages on several threads.
fn made(corpus: &Corpus, numbers: &[u32]) -> Vec<Page> {
    std::thread::scope(|scope| {
        let part = numbers.len().div_ceil(8).max(1);
        let make = |numbers: &[u32]| -> Vec<Page> {
            numbers.iter().map(|number| corpus.page(*number)).collect()
        };
        let parts = numbers
            .chunks(part)
            .map(|numbers| scope.spawn(move || make(numbers)));
        let parts: Vec<_> = parts.collect();
        parts
            .into_iter()
            .flat_map(|part| part.join().unwrap_or_default())
            .collect()
    })
}

/// Asks every beginning of every judged query, as somebody types it.
fn keys(
    out: &mut impl std::io::Write,
    corpus: &Corpus,
    index: &Index,
    known: &Known,
) -> Result<()> {
    let (filters, ana) = (Filters::default(), known.ana());
    for (name, queries) in [("own", queries()?), ("independent", independent_queries()?)] {
        let (mut keys, mut whole) = (Vec::new(), Vec::new());
        let mut failed = None;
        let mut slowest = (Duration::ZERO, String::new());
        let outcome = judge(&queries, corpus, |text| {
            let mut found = Vec::new();
            let mut last = Duration::ZERO;
            let ends = text.char_indices().map(|(at, c)| at + c.len_utf8());
            for typed in ends.filter_map(|end| text.get(..end)) {
                let start = Instant::now();
                let rows = index
                    .view(&lists_of_ana(zettel_index::Comments::Told), known.people())
                    .map_err(anyhow::Error::from)
                    .and_then(|view| known.search(&view, (&filters, &ana), typed, SHOWN));
                last = start.elapsed();
                keys.push(last);
                if last > slowest.0 {
                    slowest = (last, typed.to_owned());
                }
                match rows {
                    Ok(rows) => found = rows,
                    Err(error) => failed = Some(error),
                }
            }
            whole.push(last);
            found.into_iter().map(|row| row.number).collect()
        });
        if let Some(error) = failed {
            return Err(error);
        }
        writeln!(out, "{name}: {:?}", outcome.report.words)?;
        writeln!(out, "  hidden pages found: {}", outcome.leaks.len())?;
        writeln!(out, "  whole queries: {}", spread(whole))?;
        writeln!(out, "  every key: {}, for {:?}", spread(keys), slowest.1)?;
    }
    Ok(())
}

fn hard(out: &mut impl std::io::Write, index: &Index, known: &Known) -> Result<()> {
    let (filters, ana) = (Filters::default(), known.ana());
    for text in HARD {
        let mut times = Vec::new();
        let mut found = 0;
        for _ in 0..7 {
            let start = Instant::now();
            let view = index.view(&lists_of_ana(zettel_index::Comments::Told), known.people())?;
            found = known.search(&view, (&filters, &ana), text, SHOWN)?.len();
            times.push(start.elapsed());
        }
        writeln!(out, "{text:.40}: {found} shown, {}", spread(times))?;
    }
    let start = Instant::now();
    let view = index.view(&lists_of_ana(zettel_index::Comments::Told), known.people())?;
    let newest = view.by_date(&filters, &ana, Order::EditedNewest, None, SHOWN)?;
    writeln!(
        out,
        "the {} newest pages in {:.1?}",
        newest.len(),
        start.elapsed()
    )?;
    Ok(())
}

/// How long it takes until one changed page is found.
fn one_edit(
    out: &mut impl std::io::Write,
    corpus: &Corpus,
    index: &Index,
    mut known: Known,
) -> Result<()> {
    let mut writer = index.writer()?;
    let mut times = Vec::new();
    for number in 0..20 {
        let page = Page {
            title: format!("Quite new {number}"),
            list: 0,
            ..corpus.page(number * 7)
        };
        let start = Instant::now();
        known.put(&mut writer, page, More::default())?;
        writer.commit()?;
        let view = index.view(&lists_of_ana(zettel_index::Comments::Told), known.people())?;
        let text = format!("quite new {number}");
        let rows = known.search(&view, (&Filters::default(), &known.ana()), &text, 1)?;
        times.push(start.elapsed());
        anyhow::ensure!(
            rows.first().is_some_and(|row| row.number == number * 7),
            "not found"
        );
    }
    writeln!(
        out,
        "from an edit to the page in a search: {}",
        spread(times)
    )?;
    writer.close()?;
    Ok(())
}

fn spread(mut times: Vec<Duration>) -> String {
    times.sort_unstable();
    let time = |percent: usize| {
        let at = times.len().saturating_sub(1) * percent / 100;
        times.get(at).copied().unwrap_or_default()
    };
    format!(
        "median {:.1?}, p95 {:.1?}, worst {:.1?}",
        time(50),
        time(95),
        time(100)
    )
}

/// What the process holds itself, without the files of the index that the system keeps in memory.
fn memory() -> Result<String> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    let line = |name: &str| {
        let line = status.lines().find(|line| line.starts_with(name));
        line.map(str::to_owned).with_context(|| name.to_owned())
    };
    Ok(format!("{}, {}", line("RssAnon")?, line("RssFile")?).replace('\t', " "))
}

fn load() -> Result<String> {
    let load = std::fs::read_to_string("/proc/loadavg")?;
    Ok(load
        .split_whitespace()
        .take(3)
        .collect::<Vec<_>>()
        .join(" "))
}
