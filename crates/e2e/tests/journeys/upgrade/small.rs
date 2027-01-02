//! The data files of a small server that releases have left, and what is known of each.

/// A data file of a small server, in the order in which they were made. A later one has what the earlier ones have
/// and more, and none of them ever gets more: whatever is looked for names the first file that has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Shipped {
    /// People, workspaces and the tree of pages: the tables that there were when pages had no text yet.
    Tree,
    /// Releases 0.1.0 and 0.1.1: everything that a server of them writes, as `zettel_e2e::shipped` names it.
    V0_1,
    /// Release 0.3.0: threads and an inbox that people are told in, an address of a public link that is kept, a
    /// conversation with the assistant, and people who come by the list of a sign-in provider.
    V0_3,
    /// Release 0.3.1: comments on words, one of which are gone, a page that came with an own export, and an address of
    /// a public link that is stored as it is, because the server had no key.
    V0_3_1,
    /// Release 0.3.2: databases, answers of the assistant, people who are told of a mention in a page, notes from a folder,
    /// what a model makes of every page for search by meaning, and a second secret key.
    V0_3_2,
    /// Release 0.3.3: a model of an admin's own, which has read the pages in the place of the one of the server.
    V0_3_3,
}

impl Shipped {
    /// Every file. The one of the last migration that has shipped is among them: the first test says so.
    pub(super) const ALL: [Self; 6] = [
        Self::Tree,
        Self::V0_1,
        Self::V0_3,
        Self::V0_3_1,
        Self::V0_3_2,
        Self::V0_3_3,
    ];

    /// The last migration that its server had.
    pub(super) const fn last(self) -> i64 {
        match self {
            Self::Tree => 20_261_226_000_400,
            Self::V0_1 => 20_261_228_008_000,
            Self::V0_3 => 20_261_231_121_000,
            Self::V0_3_1 => 20_270_101_004_000,
            Self::V0_3_2 => 20_270_101_020_000,
            Self::V0_3_3 => 20_270_101_030_000,
        }
    }

    pub(super) const fn data(self) -> &'static str {
        match self {
            Self::Tree => include_str!("../../../shipped/20261226000400.sql"),
            Self::V0_1 => include_str!("../../../shipped/20261228008000.sql"),
            Self::V0_3 => include_str!("../../../shipped/20261231121000.sql"),
            Self::V0_3_1 => include_str!("../../../shipped/20270101004000.sql"),
            Self::V0_3_2 => include_str!("../../../shipped/20270101020000.sql"),
            Self::V0_3_3 => include_str!("../../../shipped/20270101030000.sql"),
        }
    }

    /// The titles of the pages that the member of the first workspace sees, sorted.
    pub(super) fn titles(self) -> Vec<&'static str> {
        let there = TITLES.iter().filter(|(since, _)| *since <= self);
        there.map(|(_, title)| *title).collect()
    }
}

/// The pages that the member of the first workspace sees, sorted by title, each with the first file that has it.
const TITLES: &[(Shipped, &str)] = &[
    (Shipped::V0_3_1, "Boat rules"),
    (Shipped::V0_3_1, "Boat rules for guests"),
    (Shipped::Tree, "Budget"),
    (Shipped::Tree, "Diary"),
    (Shipped::V0_3_2, "Dropping the anchor"),
    (Shipped::V0_3_2, "Garden"),
    (Shipped::V0_3_2, "Imported from Markdown"),
    (Shipped::V0_1, "Imported from Trilium"),
    (Shipped::V0_3_1, "Imported from Zettel"),
    (Shipped::Tree, "Minutes"),
    (Shipped::Tree, "Notes for Gus"),
    (Shipped::V0_1, "Packing list"),
    (Shipped::V0_1, "Pancakes"),
    (Shipped::Tree, "Plan"),
    (Shipped::V0_1, "Recipes"),
    (Shipped::Tree, "Salaries"),
];

/// Tables of a data file that have no rows, each with why no server of that version can have one there. Every other
/// table of that file has rows, and a table that is here has none: the test fails both ways. An entry stays for
/// good, as its file does. When a later server begins to write there, the file of that one gets no entry.
pub(super) const NEVER_WRITTEN: &[(Shipped, &str, &str)] = &[
    (
        Shipped::V0_1,
        "notifications",
        "the table is there since 0.1.0, and up to 0.1.1 nothing tells anybody of a comment or a mention",
    ),
    (
        Shipped::V0_1,
        "page_mentions",
        "the table is there since 0.1.0, and up to 0.1.1 nothing reads the mentions out of the text of a page",
    ),
    (
        Shipped::V0_3,
        "ai_turns",
        "no route of 0.3.0 asks the assistant anything, so a conversation has no turns",
    ),
    (
        Shipped::V0_3,
        "ai_lookups",
        "no route of 0.3.0 asks the assistant anything, so it looks nothing up",
    ),
    (
        Shipped::V0_3,
        "ai_sources",
        "no route of 0.3.0 asks the assistant anything, so no answer has a source",
    ),
    (
        Shipped::V0_3,
        "ai_usage",
        "no route of 0.3.0 asks the assistant anything, so nothing is used",
    ),
    (
        Shipped::V0_3,
        "databases",
        "the routes for databases are not built in 0.3.0",
    ),
    (
        Shipped::V0_3,
        "database_columns",
        "the routes for databases are not built in 0.3.0",
    ),
    (
        Shipped::V0_3,
        "database_views",
        "the routes for databases are not built in 0.3.0",
    ),
    (
        Shipped::V0_3,
        "page_mentions",
        "up to 0.3.0 nothing reads the mentions out of the text of a page",
    ),
    (
        Shipped::V0_3_1,
        "ai_turns",
        "no route of 0.3.1 asks the assistant anything, so a conversation has no turns",
    ),
    (
        Shipped::V0_3_1,
        "ai_lookups",
        "no route of 0.3.1 asks the assistant anything, so it looks nothing up",
    ),
    (
        Shipped::V0_3_1,
        "ai_sources",
        "no route of 0.3.1 asks the assistant anything, so no answer has a source",
    ),
    (
        Shipped::V0_3_1,
        "ai_usage",
        "no route of 0.3.1 asks the assistant anything, so nothing is used",
    ),
    (
        Shipped::V0_3_1,
        "databases",
        "the routes for databases are not built in 0.3.1",
    ),
    (
        Shipped::V0_3_1,
        "database_columns",
        "the routes for databases are not built in 0.3.1",
    ),
    (
        Shipped::V0_3_1,
        "database_views",
        "the routes for databases are not built in 0.3.1",
    ),
    (
        Shipped::V0_3_1,
        "page_mentions",
        "up to 0.3.1 nothing reads the mentions out of the text of a page",
    ),
];
