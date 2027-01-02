//! What texts mean, as numbers: `/embeddings`, as `OpenAI` has it and Ollama, llama.cpp, vLLM and many others understand it.

use serde::Deserialize;
use serde_json::json;

use super::{Compatible, read};
use crate::{Broken, Trouble};

/// The largest answer, in bytes. A number is about twenty of them, and a text has a few thousand numbers.
const ANSWER: usize = 16 << 20;

#[derive(Deserialize)]
struct Answer {
    data: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    embedding: Vec<f32>,
    /// Which of the texts it is of. Without it they are in the order of the texts.
    index: Option<usize>,
}

impl Compatible {
    pub(crate) async fn vectors(
        &self,
        model: &str,
        texts: &[String],
        size: Option<usize>,
    ) -> Result<Vec<Vec<f32>>, Broken> {
        // Without the format some would answer with bytes.
        let mut body = json!({ "model": model, "input": texts, "encoding_format": "float" });
        if let Some(size) = size {
            body["dimensions"] = size.into();
        }
        let answer = self
            .send(self.network.post("embeddings").json(&body))
            .await?;
        let answer = read(answer, ANSWER).await?;
        let answer: Answer =
            serde_json::from_slice(&answer).map_err(|_error| Trouble::BadAnswer)?;
        let vectors = in_order(answer, texts.len()).ok_or(Trouble::BadAnswer)?;
        Ok(vectors)
    }
}

/// One for each text. `None` if that is not what was answered.
fn in_order(answer: Answer, texts: usize) -> Option<Vec<Vec<f32>>> {
    let mut vectors = vec![Vec::new(); texts];
    for (at, entry) in answer.data.into_iter().enumerate() {
        let place = vectors.get_mut(entry.index.unwrap_or(at))?;
        if !place.is_empty() {
            return None;
        }
        *place = entry.embedding;
    }
    let size = vectors.first().map_or(0, Vec::len);
    let are_right = vectors.iter().all(|it| !it.is_empty() && it.len() == size);
    are_right.then_some(vectors)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn read(data: Value, texts: usize) -> Option<Vec<Vec<f32>>> {
        in_order(serde_json::from_value(json!({ "data": data })).ok()?, texts)
    }

    #[test]
    fn each_text_has_its_own_numbers_or_there_are_none() {
        let of = |index: usize, number: f32| json!({ "index": index, "embedding": [number, 0.5] });
        let two = Some(vec![vec![1.0, 0.5], vec![2.0, 0.5]]);
        assert_eq!(read(json!([of(1, 2.0), of(0, 1.0)]), 2), two);
        let unsaid = json!([{ "embedding": [1.0, 0.5] }, { "embedding": [2.0, 0.5] }]);
        assert_eq!(read(unsaid, 2), two);
        for wrong in [
            json!([]),
            json!([of(0, 1.0)]),
            json!([of(0, 1.0), of(0, 2.0)]),
            json!([of(0, 1.0), of(1, 2.0), of(2, 3.0)]),
            json!([of(0, 1.0), { "index": 1, "embedding": [] }]),
            json!([of(0, 1.0), { "index": 1, "embedding": [1.0] }]),
            json!([of(0, 1.0), of(7, 2.0)]),
        ] {
            assert_eq!(read(wrong.clone(), 2), None, "{wrong}");
        }
    }
}
