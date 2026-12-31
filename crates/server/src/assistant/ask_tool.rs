//! What a model is told of the tool that asks a database. It goes along with every call, and a small model has no room for more
//! words: `talk_tests.rs` has the smallest one.

use serde_json::json;
use zettel_ai::chat::Tool;

use super::ask::{ASK, Compares};

pub(super) fn tool() -> Tool {
    Tool {
        name: ASK,
        about: "Finds, counts and adds up the rows of a database by its columns. Read its page first: it shows them. Unpaid \
                invoices, next due first: {\"database\": 3, \"filters\": [{\"column\": \"Status\", \"is\": \"is_not\", \
                \"values\": [\"Paid\"]}], \"sort_by\": \"Due\"}",
        input: json!({
            "type": "object",
            "properties": {
                "database": { "type": "integer", "description": "The number in its mark" },
                "filters": {
                    "type": "array",
                    "description": "What a row has to fit",
                    "items": {
                        "type": "object",
                        "properties": {
                            "column": {
                                "type": "string",
                                "description": "Its name, or Title, Created, Edited, Created by",
                            },
                            "is": {
                                "type": "string",
                                "enum": Compares::WORDS.map(|(word, _)| word),
                                "description": "`is` one of the values; `is_not` any of them, also a row without a value. \
                                                Text: `contains`. Numbers: `less`, `more`. Days: `before`, `after`, without that \
                                                day. Both: `at_most`, `at_least`, `between`, with the ends. No values: \
                                                `empty`, `filled`",
                            },
                            "values": {
                                "type": "array",
                                "items": { "type": "string" },
                                "description": "Options, tags, texts, numbers; days: 2026-12-31, today, today-30; yes, no; \
                                                `you`: who asks; the number of a page",
                            },
                        },
                        "required": ["column", "is"],
                    },
                },
                "match": { "type": "string", "enum": ["all", "any"], "description": "`any`: one filter is enough" },
                "sort_by": {
                    "type": "string",
                    "description": "A column: the smallest or oldest first, options in the order of the column",
                },
                "descending": { "type": "boolean", "description": "The other way round" },
                "count_by": {
                    "type": "string",
                    "description": "Also count for each option of this column, yes and no, or year and month",
                },
                "sum_of": { "type": "string", "description": "Also add up this column over all rows that fit" },
                "rows": { "type": "integer", "description": "How many to show: 10, at most 25, or 0" },
                "from_row": { "type": "integer", "description": "11 for those after the first 10" },
            },
            "required": ["database"],
        }),
    }
}
