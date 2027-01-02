//! What well-known models want to read in front of a text. Without it some of them find nonsense, and none of them says so.
//!
//! The words are those that the makers of each model give.

/// What stands in front of a question, and in front of a piece of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct InFront {
    pub(super) of_question: &'static str,
    pub(super) of_page: &'static str,
}

const fn in_front_of(of_question: &'static str, of_page: &'static str) -> InFront {
    InFront {
        of_question,
        of_page,
    }
}

const NOTHING: InFront = in_front_of("", "");
const NOMIC: InFront = in_front_of("search_query: ", "search_document: ");
const GEMMA: InFront = in_front_of("task: search result | query: ", "title: none | text: ");
const QWEN: InFront = in_front_of(
    "Instruct: Given a web search query, retrieve relevant passages that answer the query\nQuery:",
    "",
);
const REPRESENT: InFront = in_front_of(
    "Represent this sentence for searching relevant passages: ",
    "",
);
/// As the instruct models of E5 have it, with a space at the end.
const INSTRUCT: InFront = in_front_of(
    "Instruct: Given a web search query, retrieve relevant passages that answer the query\nQuery: ",
    "",
);
const E5: InFront = in_front_of("query: ", "passage: ");
const QUERY: InFront = in_front_of("query: ", "");

/// What to try with a model that nobody knows: nothing, and then whatever a known one wants.
pub(super) const KINDS: [InFront; 8] =
    [NOTHING, NOMIC, GEMMA, QWEN, INSTRUCT, REPRESENT, E5, QUERY];

/// A part of the name of a model, and what it wants. The first one that is in a name counts. Whoever makes a model of their own of
/// one of these often keeps the beginning of its name, so each is as short as it can be.
const KNOWN: [(&str, InFront); 17] = [
    ("nomic-embed", NOMIC),
    ("embeddinggemma", GEMMA),
    ("embedding-gemma", GEMMA),
    ("qwen3-embed", QWEN),
    ("mxbai-embed", REPRESENT),
    // Before the next one, which has a part of its name.
    ("arctic-embed2", QUERY),
    ("arctic-embed-l-v2", QUERY),
    ("arctic-embed-m-v2", QUERY),
    ("arctic-embed", REPRESENT),
    ("bge-m3", NOTHING),
    ("bge-", REPRESENT),
    // Before the next one, which is a part of their names.
    ("e5-large-instruct", INSTRUCT),
    ("e5-mistral", INSTRUCT),
    ("e5-", E5),
    ("all-minilm", NOTHING),
    ("text-embedding-3", NOTHING),
    ("text-embedding-ada", NOTHING),
];

/// `None` for a model that nobody here knows.
pub(super) fn in_front(model: &str) -> Option<InFront> {
    let model = model.to_lowercase();
    let found = KNOWN.iter().find(|(part, _)| model.contains(part));
    found.map(|(_, in_front)| *in_front)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_known_by_its_name_wherever_it_comes_from() {
        for (name, question, page) in [
            ("nomic-embed-text", "search_query: ", "search_document: "),
            (
                "nomic-ai/nomic-embed-text-v1.5",
                "search_query: ",
                "search_document: ",
            ),
            (
                "embeddinggemma:300m",
                "task: search result | query: ",
                "title: none | text: ",
            ),
            ("bge-m3:latest", "", ""),
            ("intfloat/multilingual-e5-large", "query: ", "passage: "),
            ("snowflake-arctic-embed2", "query: ", ""),
            ("Snowflake/snowflake-arctic-embed-m-v2.0", "query: ", ""),
            (
                "Snowflake/snowflake-arctic-embed-m-v1.5",
                REPRESENT.of_question,
                "",
            ),
            (
                "intfloat/multilingual-e5-large-instruct",
                INSTRUCT.of_question,
                "",
            ),
            ("intfloat/e5-mistral-7b-instruct", INSTRUCT.of_question, ""),
            ("Qwen/Qwen3-Embedding-0.6B", QWEN.of_question, ""),
            // Made from one of them with another name.
            ("qwen3-embed-notes:latest", QWEN.of_question, ""),
        ] {
            let found = in_front(name).unwrap();
            assert_eq!(
                (found.of_question, found.of_page),
                (question, page),
                "{name}"
            );
        }
        let snow = in_front("snowflake-arctic-embed:335m").unwrap();
        assert!(snow.of_question.starts_with("Represent"));
        assert_eq!(in_front("made-up-meaning"), None);
    }

    #[test]
    fn whatever_a_known_model_wants_is_tried_with_an_unknown_one() {
        assert_eq!(KINDS[0], NOTHING);
        for (name, in_front) in KNOWN {
            assert!(KINDS.contains(&in_front), "{name}");
        }
    }
}
