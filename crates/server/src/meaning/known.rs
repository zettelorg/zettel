//! What well-known models want to read in front of a text. Without it some of them find nonsense, and none of them says so.
//!
//! The words are those that the makers of each model give.

/// What stands in front of a question, and in front of a piece of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct InFront {
    pub(super) of_question: &'static str,
    pub(super) of_page: &'static str,
}

const NOTHING: InFront = InFront {
    of_question: "",
    of_page: "",
};

/// A part of the name of a model, and what it wants. The first one that is in a name counts.
const KNOWN: [(&str, InFront); 13] = [
    (
        "nomic-embed",
        InFront {
            of_question: "search_query: ",
            of_page: "search_document: ",
        },
    ),
    (
        "embeddinggemma",
        InFront {
            of_question: "task: search result | query: ",
            of_page: "title: none | text: ",
        },
    ),
    (
        "qwen3-embedding",
        InFront {
            of_question: "Instruct: Given a web search query, retrieve relevant passages that answer the query\nQuery:",
            of_page: "",
        },
    ),
    (
        "mxbai-embed",
        InFront {
            of_question: "Represent this sentence for searching relevant passages: ",
            of_page: "",
        },
    ),
    // Before the next one, which has a part of its name.
    ("snowflake-arctic-embed2", QUERY),
    ("arctic-embed-l-v2", QUERY),
    (
        "arctic-embed",
        InFront {
            of_question: "Represent this sentence for searching relevant passages: ",
            of_page: "",
        },
    ),
    ("bge-m3", NOTHING),
    (
        "bge-",
        InFront {
            of_question: "Represent this sentence for searching relevant passages: ",
            of_page: "",
        },
    ),
    (
        "e5-",
        InFront {
            of_question: "query: ",
            of_page: "passage: ",
        },
    ),
    ("all-minilm", NOTHING),
    ("text-embedding-3", NOTHING),
    ("text-embedding-ada", NOTHING),
];

const QUERY: InFront = InFront {
    of_question: "query: ",
    of_page: "",
};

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
            ("Qwen/Qwen3-Embedding-0.6B", KNOWN[2].1.of_question, ""),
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
}
