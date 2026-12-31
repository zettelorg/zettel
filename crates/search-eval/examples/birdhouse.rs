//! How well the judged queries of `birdhouse` do, in workspaces of several sizes:
//! `cargo run --release -p zettel-search-eval --example birdhouse`.
//!
//! - `-- misses` lists what the queries for tuning did not find. Those that are held out are never listed.
//! - `-- held` adds the marks of the queries that are held out. Look at them once a change is made, not before.
//! - `-- floor` raises the numbers of `tests/birdhouse.tsv`, `-- switcher` prints `web/src/features/switcher/judged.tsv`.

use std::io::Write as _;

use anyhow::Result;
use zettel_search_eval::birdhouse::{Answers, Case, Half, Workspace, ask_all, small, whole};
use zettel_search_eval::corpus::Corpus;
use zettel_search_eval::marks::{Entrance, Table};
use zettel_search_eval::sheets::{floor, switcher_sheet};

/// How many pages of nobody make a workspace large.
const LARGE: u32 = 15_000;

fn main() -> Result<()> {
    let wish = std::env::args().nth(1).unwrap_or_default();
    let mut out = std::io::stdout();
    match wish.as_str() {
        "floor" => {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/birdhouse.tsv");
            let raised = floor(&std::fs::read_to_string(path)?)?;
            return Ok(std::fs::write(path, raised)?);
        }
        "switcher" => return Ok(out.write_all(switcher_sheet()?.as_bytes())?),
        _ => {}
    }
    let mut misses = Vec::new();
    let all = whole(&[])?;
    let table = ask_all(&all, |workspace, case, answers| {
        misses.extend(missed(workspace, case, answers));
    })?;
    if wish == "misses" {
        misses.iter().try_for_each(|miss| writeln!(out, "{miss}"))?;
    }
    for line in table.lines(Half::Tune) {
        writeln!(out, "{line}")?;
    }
    let corpus = Corpus::new(1, LARGE)?;
    let fillers = |most| {
        (0..most)
            .map(|number| corpus.page(number))
            .collect::<Vec<_>>()
    };
    let sizes = [
        ("10 pages", small(10)?),
        ("100 pages", small(100)?),
        ("all pages", all),
        ("1,000 pages", whole(&fillers(200))?),
        ("16,000 pages", whole(&fillers(LARGE))?),
    ];
    let halves: &[Half] = if wish == "held" {
        &[Half::Tune, Half::Held]
    } else {
        &[Half::Tune]
    };
    for (name, workspaces) in sizes {
        let table = ask_all(&workspaces, |_, _, _| ())?;
        for half in halves {
            summary(&mut out, name, &table, *half)?;
        }
    }
    Ok(())
}

/// All queries, and those of the honest set, in percent.
fn summary(out: &mut impl std::io::Write, name: &str, table: &Table, half: Half) -> Result<()> {
    let groups = ["all", "set first", "set second", "set cases", "set messy"];
    for line in table.lines(half) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [_, group, entrance, queries, marks @ .., junk] = fields.as_slice() else {
            continue;
        };
        if !groups.contains(group) {
            continue;
        }
        let queries: f64 = queries.parse()?;
        let percent = marks.iter().map(|mark| {
            let mark: f64 = mark.parse().unwrap_or_default();
            format!("{:5.1}", 100.0 * mark / queries)
        });
        let percent = percent.collect::<Vec<_>>().join(" ");
        let junk: f64 = junk.parse()?;
        let junk = junk / queries;
        writeln!(
            out,
            "{name:13} {half} {group:11} {entrance:9} {percent}  junk {junk:.2}"
        )?;
    }
    Ok(())
}

fn missed(workspace: &Workspace, case: &Case, answers: &Answers) -> Option<String> {
    if case.half == Half::Held {
        return None;
    }
    let of = |entrance| {
        let mut found = case.counted(&workspace.found(answers, entrance));
        let rank = found.iter().position(|id| case.wants(id));
        found.truncate(4);
        (rank.map(|rank| rank + 1), found.join(" "))
    };
    let (route, first) = of(Entrance::Route);
    let (switcher, listed) = of(Entrance::Switcher);
    let is_missed = route != Some(1) || switcher != Some(1);
    is_missed.then(|| {
        let Case { kind, text, want, .. } = case;
        let sure = answers.route.iter();
        let sure = sure.filter(|hit| hit.certainty == zettel_find::Certainty::Complete);
        format!(
            "[{kind}] {text:?} route {route:?} switcher {switcher:?} want {want:?}\n    route ({} sure): {first}\n    switcher: {listed}",
            sure.count()
        )
    })
}
