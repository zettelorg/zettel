//! Takes the network apart: what runs, its weights, and the table of the words, which stays where it is.
//!
//! The numbers of the messages and fields are those of `onnx.proto`, which never change.

use std::ops::Range;

use super::wire::{
    Bytes, Field, Fields, Value, WireError, read, write_bytes_field, write_number_field,
};

/// A row of the table for each word.
pub(crate) const ROWS: u64 = 256_000;
/// The numbers of a row, a byte each.
pub(crate) const COLUMNS: u64 = 384;

/// What the network takes in place of the table: a row for each word of the text.
pub(crate) const ROWS_INPUT: &str = "/embeddings/tok_embeddings/Gather_output_0";
/// The name of the weights, for `rten`. It has to end like this.
pub(crate) const WEIGHTS: &str = "weights.data";

const TABLE: &str = "embeddings.tok_embeddings.weight";
const SCALES: &str = "static_small_embeddings.rowwise_scale";

/// What the operators make that look up a row and scale it. The last one is what `Table` gives instead.
const LOOKED_UP: [&str; 4] = [
    "/embeddings/tok_embeddings/Gather_output_0_quantized",
    "/embeddings/tok_embeddings/Gather_output_0_fp32_unscaled",
    "static_small_embeddings.rowwise_scale_gather",
    ROWS_INPUT,
];

// `ModelProto`
const GRAPH: u64 = 7;
// `GraphProto`
const NODE: u64 = 1;
const INITIALIZER: u64 = 5;
const INPUT: u64 = 11;
// `NodeProto`
const OUTPUT: u64 = 2;
// `TensorProto`
const DATA_TYPE: u64 = 2;
const NAME: u64 = 8;
const RAW_DATA: u64 = 9;
const EXTERNAL_DATA: u64 = 13;
const DATA_LOCATION: u64 = 14;
/// `TensorProto.DataType.FLOAT`
const FLOAT: u64 = 1;
/// `TensorProto.DataLocation.EXTERNAL`
const EXTERNAL: u64 = 1;

/// An ONNX file in its parts.
#[derive(Debug)]
pub(crate) struct Parts {
    /// The network as an ONNX file without any weights.
    pub(crate) network: Vec<u8>,
    /// They are once in memory so, and not three times as when `rten` reads the file by itself.
    pub(crate) weights: Vec<u8>,
    /// Where the numbers of the table are in the file.
    pub(crate) table: Range<u64>,
    /// Where there is one more number for each row, to scale it by.
    pub(crate) scales: Range<u64>,
}

pub(crate) fn take_apart(file: &impl Bytes, length: u64) -> Result<Parts, WireError> {
    let mut network = Vec::new();
    let mut graph = None;
    for field in Fields::new(file, 0..length) {
        let field = field?;
        match (field.number, field.value) {
            (GRAPH, Value::Bytes(at)) => graph = Some(at),
            _ => network.extend(read(file, &field.whole)?),
        }
    }
    let graph = graph.ok_or(WireError::Malformed("it has no graph"))?;
    let mut taken = Graph::default();
    for field in Fields::new(file, graph) {
        taken.add(file, &field?)?;
    }
    let (Some(table), Some(scales), LOOKED_UP_COUNT) = (taken.table, taken.scales, taken.looked_up)
    else {
        return Err(WireError::Malformed("it has no table of words"));
    };
    write_bytes_field(&mut taken.fields, INPUT, &rows_input());
    write_bytes_field(&mut network, GRAPH, &taken.fields);
    Ok(Parts {
        network,
        weights: weights(file, &taken.weights)?,
        table,
        scales,
    })
}

const LOOKED_UP_COUNT: usize = LOOKED_UP.len();

/// A graph that is being taken apart.
#[derive(Default)]
struct Graph {
    /// What stays of it.
    fields: Vec<u8>,
    /// Where the weights are, in the order in which they will be in memory.
    weights: Vec<Range<u64>>,
    /// The length of all of them.
    weighed: u64,
    table: Option<Range<u64>>,
    scales: Option<Range<u64>>,
    /// How many operators have been left out.
    looked_up: usize,
}

impl Graph {
    fn add(&mut self, file: &impl Bytes, field: &Field) -> Result<(), WireError> {
        match (field.number, &field.value) {
            (NODE, Value::Bytes(at)) if looks_up(file, at)? => self.looked_up += 1,
            (INITIALIZER, Value::Bytes(at)) => self.add_tensor(file, at)?,
            _ => self.fields.extend(read(file, &field.whole)?),
        }
        Ok(())
    }

    fn add_tensor(&mut self, file: &impl Bytes, at: &Range<u64>) -> Result<(), WireError> {
        let tensor = Tensor::read(file, at)?;
        let length = tensor.data.end - tensor.data.start;
        match tensor.name.as_slice() {
            name if name == TABLE.as_bytes() && length == ROWS * COLUMNS => {
                self.table = Some(tensor.data);
            }
            name if name == SCALES.as_bytes() && length == ROWS * 4 => {
                self.scales = Some(tensor.data);
            }
            _ if tensor.data_type != FLOAT || !length.is_multiple_of(4) => {
                return Err(WireError::Malformed("a weight is no number"));
            }
            _ => {
                let elsewhere = tensor.elsewhere(self.weighed, length);
                write_bytes_field(&mut self.fields, INITIALIZER, &elsewhere);
                self.weighed += length;
                self.weights.push(tensor.data);
            }
        }
        Ok(())
    }
}

/// Whether an operator is one of those that look up a word in the table.
fn looks_up(file: &impl Bytes, node: &Range<u64>) -> Result<bool, WireError> {
    for field in Fields::new(file, node.clone()) {
        let field = field?;
        if let (OUTPUT, Value::Bytes(at)) = (field.number, &field.value) {
            let name = read(file, at)?;
            return Ok(LOOKED_UP.iter().any(|known| known.as_bytes() == name));
        }
    }
    Ok(false)
}

struct Tensor {
    name: Vec<u8>,
    data_type: u64,
    data: Range<u64>,
    /// All but the data.
    fields: Vec<u8>,
}

impl Tensor {
    fn read(file: &impl Bytes, at: &Range<u64>) -> Result<Self, WireError> {
        let mut tensor = Self {
            name: Vec::new(),
            data_type: 0,
            data: 0..0,
            fields: Vec::new(),
        };
        for field in Fields::new(file, at.clone()) {
            let field = field?;
            match (field.number, &field.value) {
                (RAW_DATA, Value::Bytes(at)) => {
                    tensor.data = at.clone();
                    continue;
                }
                (NAME, Value::Bytes(at)) => tensor.name = read(file, at)?,
                (DATA_TYPE, Value::Number(number)) => tensor.data_type = *number,
                _ => {}
            }
            tensor.fields.extend(read(file, &field.whole)?);
        }
        Ok(tensor)
    }

    /// The same tensor, whose data is at a place in [`WEIGHTS`].
    fn elsewhere(&self, from: u64, length: u64) -> Vec<u8> {
        let mut tensor = self.fields.clone();
        let mut say = |key: &str, value: &str| {
            let mut entry = Vec::new();
            write_bytes_field(&mut entry, 1, key.as_bytes());
            write_bytes_field(&mut entry, 2, value.as_bytes());
            write_bytes_field(&mut tensor, EXTERNAL_DATA, &entry);
        };
        say("location", WEIGHTS);
        say("offset", &from.to_string());
        say("length", &length.to_string());
        write_number_field(&mut tensor, DATA_LOCATION, EXTERNAL);
        tensor
    }
}

/// The places are parts of the file one after the other, so this is never longer than the file.
fn weights(file: &impl Bytes, places: &[Range<u64>]) -> Result<Vec<u8>, WireError> {
    let length: u64 = places.iter().map(|at| at.end - at.start).sum();
    let length = usize::try_from(length).map_err(|_error| WireError::Malformed("too large"))?;
    let mut weights = vec![0; length];
    let mut left = weights.as_mut_slice();
    for at in places {
        let length = usize::try_from(at.end - at.start).unwrap_or(usize::MAX);
        let Some((part, rest)) = left.split_at_mut_checked(length) else {
            return Err(WireError::Malformed("too large"));
        };
        file.read(part, at.start)?;
        left = rest;
    }
    Ok(weights)
}

/// Says that the rows are an input of the network: a `ValueInfoProto` for numbers in the shape texts × words ×
/// [`COLUMNS`].
fn rows_input() -> Vec<u8> {
    let mut shape = Vec::new();
    for name in ["batch_size", "sequence_length"] {
        let mut dimension = Vec::new();
        write_bytes_field(&mut dimension, 2, name.as_bytes());
        write_bytes_field(&mut shape, 1, &dimension);
    }
    let mut dimension = Vec::new();
    write_number_field(&mut dimension, 1, COLUMNS);
    write_bytes_field(&mut shape, 1, &dimension);
    let mut tensor = Vec::new();
    write_number_field(&mut tensor, 1, FLOAT);
    write_bytes_field(&mut tensor, 2, &shape);
    let mut kind = Vec::new();
    write_bytes_field(&mut kind, 1, &tensor);
    let mut input = Vec::new();
    write_bytes_field(&mut input, 1, ROWS_INPUT.as_bytes());
    write_bytes_field(&mut input, 2, &kind);
    input
}
