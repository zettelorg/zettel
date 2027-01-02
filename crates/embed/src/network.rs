//! The network of the model, run by `rten`.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use rten::{ModelOptions, NodeId, OpRegistry, RunOptions, ThreadPool, Value, op_registry};

use super::graph::{ROWS_INPUT, WEIGHTS};

/// How many numbers this model gives.
const NUMBERS: usize = 384;

/// The network, and the one thread that it runs on. Opening it uses the threads of `rten` itself, too: see the notes about
/// what holds in `lib.rs`.
#[derive(Debug)]
pub(crate) struct Network {
    model: rten::Model,
    thread: Arc<ThreadPool>,
    words: NodeId,
    mask: NodeId,
    rows: NodeId,
    read: NodeId,
}

impl Network {
    pub(crate) fn load(network: Vec<u8>, weights: Vec<u8>) -> Result<Self, String> {
        let thread = Arc::new(ThreadPool::with_num_threads(1));
        caught(|| {
            let mut options = ModelOptions::with_ops(operators());
            options.external_data(WEIGHTS, weights);
            let model = options.load(network).map_err(|error| error.to_string())?;
            let node = |name: &str| model.node_id(name).map_err(|error| error.to_string());
            Ok(Self {
                words: node("input_ids")?,
                mask: node("attention_mask")?,
                rows: node(ROWS_INPUT)?,
                read: node("last_hidden_state")?,
                thread: Arc::clone(&thread),
                model,
            })
        })
    }

    /// Runs something on the thread of the network, to measure it.
    #[cfg(test)]
    pub(crate) fn on_its_thread<T: Send>(&self, work: impl FnOnce() -> T + Send) -> T {
        self.thread.run(work)
    }

    /// What a text says, by its words and their rows: the mean of what the network makes of each word.
    pub(crate) fn run(&self, words: &[u32], rows: Vec<f32>) -> Result<Vec<f32>, String> {
        let words: Vec<i32> = words.iter().map(|id| id.cast_signed()).collect();
        let shape = [1, words.len()];
        let mask = vec![1_i32; words.len()];
        let rows = Value::from_shape([1, words.len(), NUMBERS], rows);
        let read = caught(|| {
            let inputs = vec![
                (self.words, value(Value::from_shape(shape, words))?.into()),
                (self.mask, value(Value::from_shape(shape, mask))?.into()),
                (self.rows, value(rows)?.into()),
            ];
            let options = RunOptions::default().with_thread_pool(Some(Arc::clone(&self.thread)));
            let [read] = value(self.model.run_n(inputs, [self.read], Some(options)))?;
            let ([_, _, width], read) = value(read.into_shape_vec::<f32, 3>())?;
            if width == NUMBERS {
                Ok(read)
            } else {
                Err("it gave another count of numbers".to_owned())
            }
        })?;
        let mut mean = vec![0.0; NUMBERS];
        for word in read.as_chunks::<NUMBERS>().0 {
            for (sum, number) in mean.iter_mut().zip(word) {
                *sum += number;
            }
        }
        // A mean has the direction of the sum, and only the direction counts.
        Ok(mean)
    }
}

fn value<T, E: ToString>(value: Result<T, E>) -> Result<T, String> {
    value.map_err(|error| error.to_string())
}

/// A panic of `rten` ends what it was asked, and nothing else: it changes nothing of the model while it runs.
fn caught<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let done = catch_unwind(AssertUnwindSafe(work));
    done.unwrap_or_else(|_panic| Err("the runtime panicked".to_owned()))
}

/// The operators of this network. The program gets no others.
fn operators() -> OpRegistry {
    op_registry!(
        Abs,
        Add,
        Cast,
        Concat,
        ConstantOfShape,
        Cos,
        Div,
        Equal,
        Erf,
        Expand,
        Gather,
        LayerNormalization,
        LessOrEqual,
        MatMul,
        Mul,
        Neg,
        Not,
        Range,
        Reshape,
        Shape,
        Sin,
        Slice,
        Softmax,
        Split,
        Squeeze,
        Sub,
        Transpose,
        Unsqueeze,
        Where
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_an_error() {
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let done = caught::<()>(|| panic!("no"));
        std::panic::set_hook(hook);
        assert_eq!(done, Err("the runtime panicked".to_owned()));
    }

    #[test]
    fn what_is_no_network_is_refused() {
        assert!(Network::load(Vec::new(), Vec::new()).is_err());
        assert!(Network::load(b"\x08\x08\x3a\x00".to_vec(), Vec::new()).is_err());
    }
}
