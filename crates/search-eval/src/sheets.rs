//! What is written down of the queries of [`birdhouse`](crate::birdhouse), and compared by tests.

use anyhow::Result;
use zettel_find::Certainty;

use crate::birdhouse::{Half, ask_all, small, whole};
use crate::switcher::{Hit, shown};

/// The sizes of the workspaces that have a floor of their own, besides the one with all pages.
const SMALL: [usize; 2] = [10, 100];

/// The marks of every kind at every entrance, for `tests/birdhouse.tsv`, whose text is `before`. No number of it gets worse:
/// if search has, the gate says so.
pub fn floor(before: &str) -> Result<String> {
    let mut parts = before.split("# in workspaces of ");
    let of_all = parts.next().unwrap_or_default();
    let of_size = |size: usize| {
        let mut parts = parts.clone();
        let start = format!("{size} pages\n");
        parts.find_map(|part| part.strip_prefix(&start))
    };
    let mut lines = vec![
        "# Raise a number when search gets better, and never lower one. The last one is junk, which only falls."
            .to_owned(),
        "# half, group, entrance, queries, in the first 1, 3 and 10, pages above that nobody wants".to_owned(),
    ];
    let all = ask_all(&whole(&[])?, |_, _, _| ())?;
    lines.extend(
        [Half::Tune, Half::Held]
            .into_iter()
            .flat_map(|half| all.raised(half, of_all)),
    );
    for size in SMALL {
        lines.push(format!("# in workspaces of {size} pages"));
        let some = ask_all(&small(size)?, |_, _, _| ())?;
        let of_all = [Half::Tune, Half::Held]
            .into_iter()
            .flat_map(|half| some.raised(half, of_size(size).unwrap_or_default()));
        lines.extend(of_all.filter(|line| line.contains("\tall\t")));
    }
    Ok(lines.join("\n") + "\n")
}

/// Compares the marks of now with such a sheet, and says which are worse.
pub fn below(floor: &str) -> Result<Vec<String>> {
    let mut parts = floor.split("# in workspaces of ");
    let all = ask_all(&whole(&[])?, |_, _, _| ())?;
    let mut below = all.below(parts.next().unwrap_or_default());
    for part in parts {
        let (size, lines) = part.split_once(" pages\n").unwrap_or_default();
        let some = ask_all(&small(size.parse()?)?, |_, _, _| ())?;
        let worse = some.below(lines).into_iter();
        below.extend(worse.map(|line| format!("with {size} pages: {line}")));
    }
    Ok(below)
}

/// How many of the titles and of the pages of the server are in the sheet of the switcher.
const IN_SHEET: usize = 8;

/// What the browser and the server find for the queries for tuning, the first few each, and what the switcher shows of
/// it, for `web/src/features/switcher/judged.tsv`.
pub fn switcher_sheet() -> Result<String> {
    let mut sheet =
        "# text, titles, pages of the server, what is shown. A guess has a question mark.\n"
            .to_owned();
    ask_all(&whole(&[])?, |workspace, case, answers| {
        if case.half == Half::Held {
            return;
        }
        let first = |hits: &[Hit]| hits.iter().take(IN_SHEET).copied().collect::<Vec<_>>();
        let (titles, live) = (first(&answers.titles), first(&answers.live));
        let hit = |hit: &Hit| {
            let mark = match hit.certainty {
                Certainty::Complete => "",
                Certainty::Guessed => "?",
            };
            format!("{}{mark}", workspace.id(hit.number))
        };
        let hits = |hits: &[Hit]| hits.iter().map(hit).collect::<Vec<_>>().join(" ");
        let shown = shown(&titles, &live);
        let shown: Vec<&str> = shown.iter().map(|page| workspace.id(*page)).collect();
        let line = [
            case.text.clone(),
            hits(&titles),
            hits(&live),
            shown.join(" "),
        ];
        sheet.push_str(&(line.join("\t") + "\n"));
    })?;
    Ok(sheet)
}
