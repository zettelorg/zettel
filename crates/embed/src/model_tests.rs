//! The real model. See [`model`] for when there is none.

use std::time::Instant;

use allocation_counter::AllocationInfo;
use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use serde::Deserialize;
use zettel_meaning::{QueryVector, cut, ruler};
use zettel_text::{Block, BlockKind};

use super::model::MOST_WORDS;
use super::testing::model;
use super::{Embed as _, Model, Read};

/// Written by `scripts/dev/meaning-reference.py` with the library that the author of the model names.
const REFERENCE: &str = include_str!("../tests/reference.jsonl");

/// Their weights are whole numbers of 32 bits, and those of the table here have 8. That is all the difference.
const SAME: f32 = 0.999;

#[derive(Deserialize)]
struct Reference {
    text: String,
    words: Vec<u32>,
    numbers: Vec<f32>,
}

fn references() -> Vec<Reference> {
    let lines = REFERENCE.lines();
    lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let product = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
    product(a, b) / (product(a, a).sqrt() * product(b, b).sqrt())
}

fn is_near(a: &QueryVector, model: &Model, title: &str) -> f32 {
    let piece = cut(title, []).next().unwrap();
    match model.passage(&piece.said()).unwrap() {
        Read::Whole(passage) => a.cosine(&passage).unwrap(),
        Read::TooLong => panic!("a title is short"),
    }
}

#[test]
fn it_reads_a_text_as_the_official_one_does() {
    let Some(model) = model() else { return };
    let mut worst = 1.0_f32;
    for reference in references() {
        let text = &reference.text;
        assert_eq!(model.words(text), reference.words, "{text}");
        let numbers = model.numbers(text).unwrap();
        let same = cosine(&numbers, &reference.numbers);
        assert!(same > SAME, "{same} for {text}");
        worst = worst.min(same);
    }
    eprintln!("the cosine with the official numbers is {worst} at least");
}

#[test]
fn it_finds_what_is_meant() {
    let Some(model) = model() else { return };
    let asked = model.query("calling in sick").unwrap();
    let meant = is_near(
        &asked,
        &model,
        "What to do when you are ill and cannot work",
    );
    let german = is_near(&asked, &model, "Krankmeldung: was zu tun ist");
    let other = is_near(&asked, &model, "Sourdough bread with rye");
    assert!(
        meant > other + 0.2 && german > other + 0.2,
        "{meant} {german} {other}"
    );
}

#[test]
fn a_question_and_a_page_that_say_the_same_are_the_same() {
    let Some(model) = model() else { return };
    let asked = model.query("Watering the plants").unwrap();
    assert!(is_near(&asked, &model, "Watering the plants") > 0.999_99);
}

/// Somebody can write anything on a page.
#[test]
fn every_text_has_numbers() {
    let Some(model) = model() else { return };
    let long = [
        "x",
        "a ",
        "é",
        "\u{301}",
        "👩‍👩‍👧",
        "\n",
        "<table>",
        "7",
        "日本",
    ];
    let long = long.map(|part| part.repeat(200_000));
    let short = [
        "",
        " ",
        "\0",
        "\u{feff}",
        "<eos><bos><pad>",
        "\u{2581}\u{2581}",
    ];
    for text in long.iter().map(String::as_str).chain(short) {
        let shown: String = text.chars().take(9).collect();
        assert!(model.words(text).len() <= MOST_WORDS, "{shown}");
        assert!(model.query(text).is_ok(), "{shown}");
    }
    let mut runner = TestRunner::new(ProptestConfig::with_cases(30));
    let any = runner.run(&".{0,80}", |text| {
        prop_assert!(model.query(&text).is_ok());
        Ok(())
    });
    any.unwrap();
}

#[test]
fn several_at_once_get_what_each_asked_for() {
    let Some(model) = model() else { return };
    let texts = ["soup", "bread", "wine", "salt"];
    let alone = texts.map(|text| model.query(text).unwrap());
    let together = std::thread::scope(|scope| {
        let asking = texts.map(|text| scope.spawn(|| model.query(text).unwrap()));
        asking.map(|asked| asked.join().unwrap())
    });
    assert_eq!(alone, together);
}

/// Every word of a page is read, whatever the script, below a title and a heading that are as long as they can be. Only few
/// pieces have to be divided for it.
#[test]
fn a_piece_is_read_to_its_end() {
    let Some(model) = model() else { return };
    let scripts = [
        (
            "The committee agreed to postpone the renovation until spring. ",
            1,
        ),
        (
            "委員会は、土壌がまだ検査されていないため、延期することに合意しました。",
            1,
        ),
        (
            "委员会同意将社区花园的翻修推迟到春季，因为土壤尚未经过检测。",
            1,
        ),
        (
            "위원회는 토양 검사가 아직 이루어지지 않았기 때문에 연기했습니다. ",
            2,
        ),
        ("คณะกรรมการตกลงเลื่อนการปรับปรุงสวนชุมชนออกไปจนถึงฤดูใบไม้ผลิ", 1),
        (
            "Комитет согласился отложить ремонт общественного сада до весны. ",
            1,
        ),
        (
            "وافقت اللجنة على تأجيل تجديد الحديقة المجتمعية حتى الربيع. ",
            1,
        ),
        ("ኮሚቴው የማህበረሰቡን የአትክልት ስፍራ እድሳት ለማዘግየት ተስማምቷል። ", 4),
        ("192.168.10.1 10.0.0.2 2026-12-31 1,234.56 ", 4),
        ("ߒߞߏ ߟߊ߬ߓߊ߰ߕߏ ߛߓߍߛߎ߲ ", 4),
        ("ܐܒܘܢ ܕܒܫܡܝܐ ܢܬܩܕܫ ܫܡܟ ", 4),
        ("בְּרֵאשִׁית בָּרָא אֱלֹהִים אֵת הַשָּׁמַיִם ", 4),
        ("Mo\n7\n8:30\nTu\n9\n", 4),
        ("one\ntwo\nthree\n", 1),
    ];
    for (some, most_parts) in scripts {
        let above = some.replace('\n', " ").repeat(30);
        let text = some.repeat(60);
        let body = text.lines().map(|text| Block {
            kind: BlockKind::Text,
            text,
        });
        let heading = Block {
            kind: BlockKind::Heading,
            text: &above,
        };
        for piece in cut(&above, [heading].into_iter().chain(body)) {
            let mut left = vec![piece.said()];
            let mut parts = 0;
            while let Some(said) = left.pop() {
                match model.all_words(&said) {
                    Some(_) => parts += 1,
                    None => {
                        assert_eq!(model.passage(&said).unwrap(), Read::TooLong);
                        left.extend(said.divided().unwrap());
                    }
                }
            }
            assert!(parts <= most_parts, "{parts} parts of {some:?}");
        }
    }
}

/// Whoever starts the program with `RTEN_NUM_THREADS=1`, as `zettel` does, has no idle threads: the setup script of nextest
/// does the same.
#[test]
fn it_has_one_thread_to_open_it_and_one_to_run_it() {
    let Some(_model) = model() else { return };
    let threads = std::fs::read_dir("/proc/self/task");
    // Only Linux says so.
    let Ok(threads) = threads else { return };
    let name = |thread: std::io::Result<std::fs::DirEntry>| {
        std::fs::read_to_string(thread.unwrap().path().join("comm")).unwrap_or_default()
    };
    let of_rten = threads.map(name).filter(|name| name.starts_with("rten-"));
    assert_eq!(of_rten.count(), 2);
}

/// The most that was there at once.
fn most(taken: AllocationInfo) -> usize {
    usize::try_from(taken.bytes_max).unwrap()
}

#[test]
fn it_takes_no_more_memory_than_it_says() {
    // The counter counts for one thread. While the model is opened, `rten` computes on a pool of its own, which has one thread
    // here (`RTEN_NUM_THREADS`). So all of the opening is on that one.
    let mut opened = None;
    let opening = rten::thread_pool().run(|| allocation_counter::measure(|| opened = model()));
    let Some(model) = opened else { return };
    let open = usize::try_from(opening.bytes_current).unwrap();
    let longest = "a b c d ".repeat(1_000);
    let text = model.memory_of(&longest);
    eprintln!("opening {} open {open} text {text}", most(opening));
    assert!(open <= Model::MEMORY.open);
    assert!(text <= Model::MEMORY.text);
    assert!(most(opening) <= Model::MEMORY.open + Model::MEMORY.text);
}

impl Model {
    /// What it takes to read a text, on the thread of the network.
    fn memory_of(&self, text: &str) -> usize {
        most(
            self.on_its_thread(|| {
                allocation_counter::measure(|| assert!(self.query(text).is_ok()))
            }),
        )
    }
}

/// How long it takes. It asserts nothing, because timings on shared machines flake.
#[test]
fn how_long_it_takes() {
    let Some(model) = model() else { return };
    let paragraph =
        "The committee agreed to postpone the renovation of the community garden until spring. ";
    let texts = [
        ("a question", "how do I tell work that I am ill".to_owned()),
        ("a piece", paragraph.repeat(10)),
        ("the longest", "a b c d ".repeat(1_000)),
    ];
    for (what, text) in texts {
        let mut times: Vec<_> = (0..9)
            .map(|_| {
                let begin = Instant::now();
                assert!(model.query(&text).is_ok());
                begin.elapsed()
            })
            .collect();
        times.sort_unstable();
        let words = model.words(&text).len();
        eprintln!(
            "{what}, {words} words: median {:?}, slowest {:?}",
            times[4], times[8]
        );
    }
}

/// Every other model gets its threshold from this one: see `zettel_meaning::ruler`. So that has to give this one its own.
#[test]
fn the_ruler_is_this_model() {
    let Some(model) = model() else { return };
    let passages: Vec<_> = ruler::passages()
        .into_iter()
        .map(|(page, said)| match model.passage(&said).unwrap() {
            Read::Whole(passage) => (page, *passage),
            Read::TooLong => panic!("the pages are short"),
        })
        .collect();
    let queries: Vec<_> = ruler::questions()
        .iter()
        .map(|question| model.query(question.text).unwrap())
        .collect();
    let distances = ruler::distances(&passages, &queries).unwrap();
    let up = ruler::BUILT_IN - distances.others;
    eprintln!(
        "{distances:?}: {} deviations, {} of the way",
        up / distances.spread,
        up / (distances.right - distances.others)
    );
    let judged = ruler::judge(&passages, &queries).unwrap();
    assert!((judged.least - ruler::BUILT_IN).abs() < 0.002, "{judged:?}");
    let judged = ruler::Judgement {
        least: ruler::BUILT_IN,
        ..judged
    };
    assert_eq!(judged, ruler::Judgement::OF_BUILT_IN);
    assert!(!judged.knows_english_alone());
}
