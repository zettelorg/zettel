//! Files that are damaged, or that somebody has made.

use std::cell::Cell;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt as _;
use std::sync::LazyLock;

use proptest::prelude::*;

use super::files::{NETWORK, WORDS};
use super::graph::{COLUMNS, ROWS, ROWS_INPUT, WEIGHTS, take_apart};
use super::table::Table;
use super::wire::{Bytes, Fields, WireError, write_bytes_field, write_number, write_number_field};
use super::{Model, NotOpened};

const TABLE_BYTES: u64 = ROWS * COLUMNS;

/// A file like that of the network. The table is a hole in it, so it takes no room on the disk. The second value is where
/// the hole is.
fn network() -> (File, u64) {
    static BEFORE_THE_TABLE: LazyLock<Vec<u8>> = LazyLock::new(before_the_table);
    let file = tempfile::tempfile().unwrap();
    file.write_all_at(&BEFORE_THE_TABLE, 0).unwrap();
    let hole = BEFORE_THE_TABLE.len() as u64;
    file.set_len(hole + TABLE_BYTES).unwrap();
    (file, hole)
}

/// One weight, one operator that stays, and the four that look up a word.
fn before_the_table() -> Vec<u8> {
    let mut graph = Vec::new();
    let node = |output: &str| {
        let mut node = Vec::new();
        write_bytes_field(&mut node, 1, b"input");
        write_bytes_field(&mut node, 2, output.as_bytes());
        node
    };
    for output in [
        "/embeddings/tok_embeddings/Gather_output_0_quantized",
        "/embeddings/tok_embeddings/Gather_output_0_fp32_unscaled",
        "static_small_embeddings.rowwise_scale_gather",
        ROWS_INPUT,
        "stays",
    ] {
        write_bytes_field(&mut graph, 1, &node(output));
    }
    let tensor = |name: &str, kind: u64, data: &[u8]| {
        let mut tensor = Vec::new();
        write_number_field(&mut tensor, 2, kind);
        write_bytes_field(&mut tensor, 8, name.as_bytes());
        write_bytes_field(&mut tensor, 9, data);
        tensor
    };
    let scales = vec![0; usize::try_from(ROWS * 4).unwrap()];
    let scales = tensor("static_small_embeddings.rowwise_scale", 1, &scales);
    write_bytes_field(&mut graph, 5, &tensor("weight", 1, &[1, 2, 3, 4]));
    write_bytes_field(&mut graph, 5, &scales);
    // The table comes last, and its bytes are not written.
    let mut table = Vec::new();
    write_number_field(&mut table, 2, 3);
    write_bytes_field(&mut table, 8, b"embeddings.tok_embeddings.weight");
    write_number(&mut table, 9 << 3 | 2);
    write_number(&mut table, TABLE_BYTES);
    write_number(&mut graph, 5 << 3 | 2);
    write_number(&mut graph, table.len() as u64 + TABLE_BYTES);
    graph.extend(table);

    let mut model = Vec::new();
    write_number_field(&mut model, 1, 8);
    write_number(&mut model, 7 << 3 | 2);
    write_number(&mut model, graph.len() as u64 + TABLE_BYTES);
    model.extend(graph);
    model
}

fn has(bytes: &[u8], name: &str) -> bool {
    bytes.windows(name.len()).any(|at| at == name.as_bytes())
}

#[test]
fn the_table_stays_where_it_is() {
    let (file, hole) = network();
    let parts = take_apart(&file, hole + TABLE_BYTES).unwrap();
    assert_eq!(parts.table, hole..hole + TABLE_BYTES);
    assert_eq!(parts.weights, [1, 2, 3, 4]);
    assert!(parts.network.len() < 1_000);
    for name in ["stays", "weight", WEIGHTS, ROWS_INPUT] {
        assert!(has(&parts.network, name), "{name}");
    }
    assert!(!has(&parts.network, "fp32_unscaled"));
    assert!(!has(&parts.network, "rowwise_scale"));
}

#[test]
fn a_row_is_scaled_and_a_word_that_is_not_there_is_refused() {
    let mut file = vec![0; 3 * 384 + 12];
    file[384..768].fill(0xff);
    file[3 * 384 + 4..3 * 384 + 8].copy_from_slice(&0.5_f32.to_le_bytes());
    let table = Table::new(file, 0, 3 * 384);
    let rows = table.rows(&[1, 0]).unwrap();
    assert_eq!(rows[..384], [-0.5; 384]);
    assert_eq!(rows[384..], [0.0; 384]);
    // This one is behind the end of a file that was cut off, and this one is in no vocabulary.
    assert!(table.rows(&[2_000]).is_err());
    assert!(table.rows(&[u32::MAX]).is_err());
}

#[test]
fn another_file_is_refused_before_it_is_read() {
    let folder = tempfile::tempdir().unwrap();
    let missing = Model::open(folder.path()).unwrap_err();
    assert!(matches!(missing, NotOpened::Unreadable { file, .. } if file == WORDS.path));
    std::fs::write(folder.path().join(WORDS.path), "{}").unwrap();
    let another = Model::open(folder.path()).unwrap_err();
    assert!(matches!(another, NotOpened::Another { file } if file == WORDS.path));
    std::fs::create_dir(folder.path().join("onnx")).unwrap();
    std::fs::write(folder.path().join(NETWORK.path), "").unwrap();
    let looked = Model::look(folder.path()).unwrap_err();
    assert!(matches!(looked, NotOpened::Another { file } if file == WORDS.path));
    let another = NETWORK.open(folder.path()).unwrap_err();
    assert!(matches!(another, NotOpened::Another { file } if file == NETWORK.path));
}

/// A file that counts how often it is read.
struct Counted {
    file: File,
    reads: Cell<usize>,
}

impl Bytes for Counted {
    fn read(&self, into: &mut [u8], at: u64) -> io::Result<()> {
        self.reads.set(self.reads.get() + 1);
        self.file.read(into, at)
    }
}

/// A file of this kind is read in about a hundred steps. However it is damaged, it is not many more: the table has
/// 98 million bytes, and whoever goes through those a few at a time is busy for a minute.
const MOST_READS: usize = 1_000;

/// The table is called something else, or the length of something before it reaches into it. What is there are zeros.
#[test]
fn nobody_looks_for_fields_in_the_table() {
    let (file, hole) = network();
    let fields = Fields::new(&file, hole..hole + TABLE_BYTES);
    let found: Vec<_> = fields.take(MOST_READS).collect();
    assert!(
        matches!(found[..], [Err(WireError::Malformed(_))]),
        "{} fields",
        found.len()
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn a_damaged_network_is_read_or_refused(
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..4),
        cut in prop::option::of(any::<prop::sample::Index>()),
    ) {
        let (file, hole) = network();
        // What is not zeros is at the beginning and just before the hole.
        let at = |index: prop::sample::Index| match index.index(700) {
            near @ 0..500 => near as u64,
            far => hole - 700 + far as u64,
        };
        for (index, byte) in changes {
            file.write_all_at(&[byte], at(index)).unwrap();
        }
        let length = cut.map_or(hole + TABLE_BYTES, at);
        let file = Counted { file, reads: Cell::new(0) };
        let parts = take_apart(&file, length);
        prop_assert!(file.reads.get() <= MOST_READS, "{} reads", file.reads.get());
        if let Ok(parts) = parts {
            prop_assert!(parts.table.end <= length && parts.scales.end <= length);
            prop_assert!(parts.weights.len() as u64 <= length);
        }
    }
}
