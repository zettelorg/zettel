//! Filters and orders beside a simple model in memory: some hundred random questions about rows with random values, each
//! answered a second time here, by going through the rows as a person would.

use std::cmp::Ordering;

use anyhow::{Context as _, Result};
use serde_json::{Value, json};
use zettel_api::PageId;

use super::ask;
use crate::properties::{Stage, set};

/// Numbers that look as if they were random, and are the same in every run.
struct Chance(u64);

impl Chance {
    fn below(&mut self, count: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let count = u64::try_from(count).unwrap();
        usize::try_from((self.0 >> 33) % count).unwrap()
    }

    fn one<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

/// One row as the model has it.
#[derive(Debug, Clone)]
struct Line {
    id: PageId,
    at: usize,
    title: &'static str,
    text: Option<&'static str>,
    number: Option<i32>,
    /// The first day of May and the last.
    days: Option<(usize, usize)>,
    ticked: bool,
    status: Option<usize>,
    kinds: Vec<&'static str>,
}

const TITLES: [&str; 5] = ["", "Seeds", "seeds and beds", "Résumé", "Zebra"];
const TEXTS: [&str; 5] = ["Ask Ana", "ask ana first", "RESUME", "straße", "10"];
const STATUS: [&str; 3] = ["Doing", "Waiting", "Finished"];
const KINDS: [&str; 2] = ["Orchard", "House"];

/// Case and the marks on letters make no difference, for the letters that are used here.
fn folded(text: &str) -> String {
    text.to_lowercase().replace('é', "e").replace('ß', "ss")
}

fn day(n: usize) -> String {
    format!("2026-05-{n:02}")
}

async fn fill(stage: &Stage, chance: &mut Chance) -> Result<Vec<Line>> {
    let (tasks, member) = (stage.made.tasks, &stage.member);
    for old in [stage.made.seeds, stage.made.beds, stage.made.payroll] {
        stage.db.trash_page(member, old).await?;
    }
    let mut lines = Vec::new();
    for at in 0..40 {
        let first = 1 + chance.below(9);
        let kinds = chance.below(4);
        let mut line = Line {
            id: PageId::generate(),
            at,
            title: chance.one(&TITLES),
            text: (chance.below(4) > 0).then(|| chance.one(&TEXTS)),
            number: (chance.below(4) > 0).then(|| i32::try_from(chance.below(5)).unwrap() - 2),
            days: (chance.below(4) > 0).then(|| (first, first + chance.below(3))),
            ticked: chance.below(2) == 0,
            status: (chance.below(4) > 0).then(|| chance.below(3)),
            kinds: KINDS
                .into_iter()
                .enumerate()
                .filter(|(n, _)| kinds >> n & 1 == 1)
                .map(|(_, it)| it)
                .collect(),
        };
        let days = line
            .days
            .map(|(first, last)| format!("{}/{}", day(first), day(last)));
        let values = json!({
            "Remarks": line.text.unwrap_or_default(),
            "Estimate": line.number.map_or(json!(""), |number| json!(number)),
            "Due": days.unwrap_or_default(),
            "Paid": line.ticked,
            "Status": line.status.map(|at| STATUS[at]).unwrap_or_default(),
            "Kind": line.kinds,
        });
        let draft = zettel_api::RowDraft {
            title: line.title.to_owned().try_into()?,
            icon: None,
            place: zettel_api::NewPlace::last_in(zettel_api::ParentRef::Page { page_id: tasks }),
            values: set(values)?,
        };
        line.id = stage.db.create_row(member, tasks, &draft).await?.id;
        lines.push(line);
    }
    Ok(lines)
}

type Judge = Box<dyn Fn(&Line) -> bool>;

/// A test as a request says it, and as the model does.
fn test(chance: &mut Chance) -> (Value, Judge) {
    match chance.below(6) {
        0 => {
            let words = chance.one(&[
                "seed", "RÉS", "ask ana", "Strasse", "10", "resume", "nowhere",
            ]);
            let is = chance.one(&["contains", "lacks", "exactly", "not", "empty", "filled"]);
            let of_title = chance.below(2) == 0;
            let value = (!matches!(is, "empty" | "filled")).then_some(words);
            let mut said = json!({ "is": is, "value": value });
            if of_title {
                said["field"] = "title".into();
            } else {
                said["property"] = "Remarks".into();
            }
            let judge = move |line: &Line| {
                let has = if of_title {
                    Some(line.title).filter(|it| !it.is_empty())
                } else {
                    line.text
                };
                let (has, words) = (has.map(folded), folded(words));
                match is {
                    "contains" => has.is_some_and(|it| it.contains(&words)),
                    "lacks" => !has.is_some_and(|it| it.contains(&words)),
                    "exactly" => has == Some(words),
                    "not" => has != Some(words),
                    "empty" => has.is_none(),
                    _ => has.is_some(),
                }
            };
            (said, Box::new(judge))
        }
        1 => {
            let with = i32::try_from(chance.below(5)).unwrap() - 2;
            let is = chance.one(&["exactly", "not", "below", "at_most", "above", "at_least"]);
            let judge = move |line: &Line| match (line.number, is) {
                (None, is) => is == "not",
                (Some(has), "exactly") => has == with,
                (Some(has), "not") => has != with,
                (Some(has), "below") => has < with,
                (Some(has), "at_most") => has <= with,
                (Some(has), "above") => has > with,
                (Some(has), _) => has >= with,
            };
            (
                json!({ "property": "Estimate", "is": is, "value": with }),
                Box::new(judge),
            )
        }
        2 => {
            // Today is the fifth.
            let (first, more) = (1 + chance.below(9), chance.below(4));
            let is = chance.one(&["exactly", "not", "before", "after", "within"]);
            let last = if is == "within" { first + more } else { first };
            let moving = |n: usize| format!("today{:+}", i32::try_from(n).unwrap() - 5);
            let said = match (is, more) {
                ("within", 0) => format!("{}/{}", moving(first), moving(last)),
                ("within", _) => format!("{}/{}", day(first), day(last)),
                (_, 0) => moving(first),
                (_, _) => day(first),
            };
            let judge = move |line: &Line| match (line.days, is) {
                (None, is) => is == "not",
                (Some((_, to)), "before") => to < first,
                (Some((from, _)), "after") => from > first,
                (Some((from, to)), is) => {
                    ((first..=last).any(|n| (from..=to).contains(&n))) == (is != "not")
                }
            };
            (
                json!({ "property": "Due", "is": is, "value": said }),
                Box::new(judge),
            )
        }
        3 => {
            let (ticked, is) = (chance.below(2) == 0, chance.one(&["exactly", "not"]));
            let judge = move |line: &Line| (line.ticked == ticked) == (is == "exactly");
            (
                json!({ "property": "Paid", "is": is, "value": ticked }),
                Box::new(judge),
            )
        }
        4 => {
            let some: Vec<usize> = (0..3).filter(|_| chance.below(2) == 0).collect();
            let is = chance.one(&["any_of", "none_of"]);
            let names: Vec<_> = some.iter().map(|at| STATUS[*at]).collect();
            let judge = move |line: &Line| {
                line.status.is_some_and(|it| some.contains(&it)) == (is == "any_of")
            };
            (
                json!({ "property": "Status", "is": is, "value": names }),
                Box::new(judge),
            )
        }
        _ => {
            let (kind, is) = (
                chance.one(&KINDS),
                chance.one(&["exactly", "not", "empty", "filled"]),
            );
            let judge = move |line: &Line| match is {
                "exactly" => line.kinds.contains(&kind),
                "not" => !line.kinds.contains(&kind),
                "empty" => line.kinds.is_empty(),
                _ => !line.kinds.is_empty(),
            };
            let value = (!matches!(is, "empty" | "filled")).then_some(kind);
            (
                json!({ "property": "Kind", "is": is, "value": value }),
                Box::new(judge),
            )
        }
    }
}

fn fits(any: bool, judges: &[Judge], line: &Line) -> bool {
    let kept = judges.iter().filter(|judge| judge(line)).count();
    if any {
        kept > 0 || judges.is_empty()
    } else {
        kept == judges.len()
    }
}

/// What a row is sorted by, as a text that sorts alike. `None` comes last.
fn key(by: &str, line: &Line) -> Option<String> {
    match by {
        "title" => Some(folded(line.title)).filter(|it| !it.is_empty()),
        "Remarks" => line.text.map(folded),
        "Estimate" => line.number.map(|number| (number + 50).to_string()),
        "Due" => line.days.map(|(first, _)| day(first)),
        "Paid" => Some(line.ticked.to_string()),
        _ => line.status.map(|at| at.to_string()),
    }
}

fn compare(sorts: &[(&str, bool)], one: &Line, other: &Line) -> Ordering {
    for (by, down) in sorts {
        let ordering = match (key(by, one), key(by, other)) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(one), Some(other)) if *down => other.cmp(&one),
            (Some(one), Some(other)) => one.cmp(&other),
        };
        if ordering.is_ne() {
            return ordering;
        }
    }
    one.at.cmp(&other.at)
}

#[tokio::test]
async fn every_question_has_the_rows_that_a_person_would_find() -> Result<()> {
    let stage = Stage::new().await?;
    let chance = &mut Chance(20_261_230);
    let lines = fill(&stage, chance).await?;
    let mut found_some = 0;
    for round in 0..150 {
        let (any, any_inside) = (chance.below(2) == 0, chance.below(2) == 0);
        let (said, judges): (Vec<_>, Vec<_>) = (0..chance.below(4)).map(|_| test(chance)).unzip();
        let (inside, judges_inside): (Vec<_>, Vec<_>) =
            (0..chance.below(3)).map(|_| test(chance)).unzip();
        let sorts: Vec<(&str, bool)> = (0..chance.below(4))
            .map(|_| {
                let by = chance.one(&["title", "Remarks", "Estimate", "Due", "Paid", "Status"]);
                (by, chance.below(2) == 0)
            })
            .collect();
        let sorted = sorts.iter().map(|(by, down)| {
            let direction = if *down { "descending" } else { "ascending" };
            let what = if *by == "title" { "field" } else { "property" };
            json!({ what: by, "direction": direction })
        });
        let word = |any| if any { "any" } else { "all" };
        let mut body = json!({
            "fits": word(any), "filters": said, "sorts": sorted.collect::<Vec<_>>(), "today": "2026-05-05",
            "limit": 1 + chance.below(20),
        });
        let has_group = !inside.is_empty();
        if has_group {
            body["filter_groups"] = json!([{ "fits": word(any_inside), "filters": inside }]);
        }
        let mut all: Vec<Judge> = judges;
        if has_group {
            all.push(Box::new(move |line| fits(any_inside, &judges_inside, line)));
        }
        let mut expected: Vec<&Line> = lines.iter().filter(|line| fits(any, &all, line)).collect();
        expected.sort_by(|one, other| compare(&sorts, one, other));
        let expected: Vec<PageId> = expected.iter().map(|line| line.id).collect();

        // In parts, which together have every row once and in its place.
        let mut found = Vec::new();
        loop {
            let part = ask(&stage, &stage.member, stage.made.tasks, body.clone()).await;
            let part = part.with_context(|| format!("round {round}: {body}"))?;
            assert_eq!(
                usize::try_from(part.count)?,
                expected.len(),
                "round {round}: {body}"
            );
            found.extend(part.items.iter().map(|row| row.id));
            let Some(next) = part.next else { break };
            body["after"] = json!(next);
            assert!(
                found.len() <= expected.len(),
                "round {round}: it has no end"
            );
        }
        assert_eq!(found, expected, "round {round}: {body}");
        found_some += usize::from(!found.is_empty());
    }
    assert!(
        found_some > 60,
        "only {found_some} questions found something"
    );
    stage.end().await
}
