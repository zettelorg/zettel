//! An export is the same whatever order its files have, and however it is divided.

use std::collections::BTreeMap;
use std::io::Cursor;

use proptest::prelude::*;
use time::OffsetDateTime;
use zettel_import::{Archive, Asked, CellValue, Limits, NotionKind};

use super::*;

type Export = NotionExport<Cursor<Vec<u8>>>;

const TEA: [&str; 3] = [
    "b0000000000000000000000000000011",
    "b0000000000000000000000000000012",
    "b0000000000000000000000000000013",
];

/// What has to be found out from several files at once, in both forms: files of nobody, pages that are called the same, a folder
/// without an id that could belong to two of them, rows with one title, and the same page twice.
fn odd(files: Vec<File>) -> Vec<File> {
    let [one, two, three] = TEA;
    let more = [
        ("zebra.txt".to_owned(), "z"),
        ("ant.txt".to_owned(), "a"),
        ("middle.bin".to_owned(), "m"),
        (format!("Twin {one}.md"), "# Twin\n\nOne\n"),
        (format!("Twin {two}.md"), "# Twin\n\nTwo\n"),
        ("Twin/of whom.txt".to_owned(), "?"),
        ("Team/Deep/file.txt".to_owned(), "deep"),
        (format!("Team/Page {three}.md"), "# Page\n\nIn a team\n"),
        (
            format!("Team/Page {three}.html"),
            "<article><div class=\"page-body\"><p>In a team</p></div></article>",
        ),
        (format!("Other/Page {three}.md"), "# Page\n\nOnce more\n"),
        (
            "Teas b0000000000000000000000000000014.csv".to_owned(),
            "Name,Kind,Price\nTea,green,1\nTea,black,2\nTea,black,3\nTea,,\nTea,,\n",
        ),
        (
            format!("Teas b0000000000000000000000000000014/Tea {one}.md"),
            "# Tea\n\nKind: black\nPrice: 2\n\nA\n",
        ),
        (
            format!("Teas b0000000000000000000000000000014/Tea {two}.md"),
            "# Tea\n\nKind: odd\n\nB\n",
        ),
        (
            format!("Teas b0000000000000000000000000000014/Tea {three}.md"),
            "# Tea\n\nKind: odder\n\nC\n",
        ),
    ];
    let more = more
        .into_iter()
        .map(|(path, text)| (path, text.as_bytes().to_vec()));
    files.into_iter().chain(more).collect()
}

fn open(zip: Vec<u8>) -> Result<Export> {
    let limits = Limits::default();
    let asked = Asked {
        now: OffsetDateTime::UNIX_EPOCH,
        is_over: &|| false,
    };
    Ok(NotionExport::of(
        Archive::open(Cursor::new(zip), &limits)?,
        &limits,
        asked,
    )?)
}

/// All that is known of each page, by its id. Only its place among the pages beside it is not in it: that is the one of the archive.
fn everything(export: &mut Export) -> Result<BTreeMap<String, String>> {
    let notes = export.tree().notes().to_vec();
    let id = |place: usize| notes.get(place).map(|note| note.id.to_string());
    let mut all = BTreeMap::new();
    for (place, note) in notes.iter().enumerate() {
        let sheet = export.sheet(place).cloned();
        let about = match sheet.as_ref().map(|sheet| sheet.kind) {
            Some(NotionKind::Row(table, row)) => {
                let says = export.row(table, row);
                let columns = &export.tables()[table].columns;
                let values = says.values.iter().map(|(at, value)| {
                    let name = &columns[*at].name;
                    if let CellValue::Pages(pages) = value {
                        let pages: Vec<_> = pages.iter().map(|page| id(*page)).collect();
                        return format!("{name:?} {pages:?}");
                    }
                    format!("{name:?} {value:?}")
                });
                let values: Vec<String> = values.collect();
                format!("row {values:?} {:?}", says.rest)
            }
            Some(NotionKind::Database(table)) => {
                let table = &export.tables()[table];
                let columns = table.columns.iter().map(|column| {
                    let to = column.leads_to.map(id);
                    format!(
                        "{:?} {:?} {:?} {to:?}",
                        column.name, column.kind, column.options
                    )
                });
                let columns: Vec<String> = columns.collect();
                format!(
                    "database {columns:?} {} {:?}",
                    table.left_out, table.unclear
                )
            }
            kind => format!("{kind:?}"),
        };
        let sheet = sheet.map(|sheet| (sheet.icon, sheet.times, sheet.is_too_deep, sheet.says));
        let text = export.text(place, PLENTY)?;
        let says = format!("{note:?}\n{sheet:?}\n{about}\n{text:?}");
        assert!(all.insert(note.id.to_string(), says).is_none(), "{note:?}");
    }
    Ok(all)
}

/// A list in another order, which a number stands for.
fn mixed<T: Clone>(files: &[T], mut seed: u64) -> Vec<T> {
    let mut left = files.to_vec();
    let mut mixed = Vec::new();
    while !left.is_empty() {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let at = usize::try_from(seed >> 33).unwrap() % left.len();
        mixed.push(left.swap_remove(at));
    }
    mixed
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        cases: 24,
        ..ProptestConfig::default()
    })]

    #[test]
    fn the_order_of_the_files_says_nothing_of_the_pages(seed in any::<u64>(), parts in 1..4_usize) {
        for files in [markdown(), html()] {
            let files = odd(files);
            let all = |files: &[File], parts| -> Result<_> {
                everything(&mut open(export(files, parts, Packed::Deflated)?)?)
            };
            let first = all(&files, 1).unwrap();
            let other = all(&mixed(&files, seed), parts).unwrap();
            prop_assert_eq!(first.keys().collect::<Vec<_>>(), other.keys().collect::<Vec<_>>());
            for (id, says) in &first {
                prop_assert_eq!(says, &other[id]);
            }
        }
    }
}
