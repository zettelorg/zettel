//! What the small server has that the program `shipped-data` fills, by name. The program writes it, and the test of
//! upgrades (`tests/journeys/upgrade.rs`) asks a later server for it.
//!
//! A data file in `crates/e2e/shipped/` is never made again. So what is here may become more, and none of it changes:
//! the test would look for words that the older files do not have.

use zettel_api::PublicLinkSecret;

/// `ZETTEL_SECRET_KEY` of the small server, which sealed [`PROVIDER_KEY`] with it. Whoever reads the data needs the
/// same one. It was made up for this and is the key of no server.
pub const SECRET_KEY: &str = "3d9a61f2c07b4e85a1d6f03b92c4e7581f6a0d3c5b8e9274c1a6f0d3b5e89a17";

/// The key of the connection to a provider of language models, made up as well.
pub const PROVIDER_KEY: &str = "sk-made-up-and-shipped-4711";

/// The name of that connection.
pub const CONNECTION: &str = "Models elsewhere";

/// Its one model, which the first workspace uses.
pub const MODEL: &str = "made-up-large";

/// The secret of the link by which anybody reads the plan. A server gives one once and keeps its hash, so the
/// program stores the hash of this one in its place.
#[must_use]
pub fn link() -> PublicLinkSecret {
    PublicLinkSecret::from_bytes(b"the link to the plan, for anyone")
}

/// The name of a second link to the plan, which a page can have since it has several. That one has no name, and
/// nothing is kept of its address. Of this one the server keeps the address, sealed with [`SECRET_KEY`], and shows it
/// again to the owner who made it. No data file up to 0.1.1 has it.
pub const KEPT_LINK: &str = "For the neighbours";

/// What the member typed on the page `Plan`, before the owner replaced it. The version with these lines has the name
/// [`VERSION`].
pub const FIRST_PLAN: [&str; 2] = [
    "We leave on the first of July",
    "Nobody has booked anything yet",
];

/// The name of the version of the plan from before it was replaced. One with a name is kept for good.
pub const VERSION: &str = "Before the booking";

/// What is on the page `Plan` since. A second paragraph mentions the guest and links to `Notes for Gus`.
pub const PLAN: &str = "The cabin by the lake is ours for the first week of July";

/// A word of [`PLAN`] that no other page has.
pub const WORD: &str = "lake";

/// The file on the page `Plan`, and what is in it.
pub const FILE: (&str, &[u8]) = ("tickets.pdf", b"%PDF-1.7\nTwo tickets for the ferry");

/// The tag on the page `Plan`.
pub const TAG: &str = "summer";

/// What the member asks in a thread on `Notes for Gus`, and what the guest answers.
pub const THREAD: [&str; 2] = ["Does Gus bring the boat?", "He does, on Saturday."];

/// What is on the page `Budget`. Its first document was damaged, and the page began again with these lines.
pub const BUDGET: [&str; 2] = ["Cabin: 900", "Ferry: 120"];

/// What the admin typed into the first line of `Minutes` while the member, who had not seen it, deleted that line.
/// The server was killed before it put these words back.
pub const UNSEEN: &str = "At seven: ";

/// The note that the owner imported from Trilium, and what it says.
pub const NOTE: (&str, &str) = ("Recipes", "Pancakes need three eggs");

/// Who came through the sign-in provider, and is a member by a rule for her group there.
pub const NEWCOMER: &str = "cleo@example.org";

/// The page that the owner made, and what a program of the member's added to it with a token.
pub const LIST: (&str, &str) = ("Packing list", "Sun cream");

// From here on: what no data file up to 0.1.1 has.

/// Who came by the list that the sign-in provider sends, and has never signed in.
pub const LISTED: &str = "dora@example.org";

/// The group of the provider that a rule from the browser is about. It makes whoever is in it a guest of the first
/// workspace.
pub const RULED_GROUP: &str = "tasters";

/// The title of the member's conversation with the assistant, in which nothing was asked up to 0.3.1.
pub const CONVERSATION: &str = "What to pack";

// From here on: what no data file up to 0.3.0 has.

/// The name of a link to the plan that the owner made while the server had no `ZETTEL_SECRET_KEY`: its address is stored
/// as it is. The one of [`KEPT_LINK`] is sealed.
pub const PLAIN_LINK: &str = "For the harbour";

/// The page with comments on words: its title, and its text while the comments were written.
pub const TALKED_ABOUT: (&str, [&str; 2]) = (
    "Boat rules",
    [
        "Everybody wears a life jacket on deck",
        "The dog sleeps in the engine room",
    ],
);

/// Words of its first line, and what the owner says about them.
pub const ON_WORDS: (&str, &str) = ("a life jacket", "Also below in a storm.");

/// Words of its second line, and what the owner says about them. That line was deleted since.
pub const ON_LOST_WORDS: (&str, &str) = ("the engine room", "It is too loud there.");

/// What the owner has called the copy of that page which came with an export of it: its threads came along.
pub const COPY: &str = "Boat rules for guests";

// From here on: what no data file up to 0.3.1 has.

/// What the member asked in [`CONVERSATION`]. The assistant answered with [`PLAN`], and named the page that says so.
pub const QUESTION: &str = "cabin lake";

/// A database: its title, and its two rows.
pub const GARDEN: (&str, [&str; 2]) = ("Garden", ["Order seeds", "Dig the beds"]);

/// Its select, with the three options that it was made with. The first row has the third of them, which a program has put in
/// the place of the second. The second row had the first one, which was deleted since.
pub const STATUS: (&str, [&str; 3]) = ("Status", ["To do", "Doing", "Done"]);

/// The name of a view of it, a board.
pub const BOARD: &str = "By status";

/// A note that the owner imported from a folder with Markdown, what it says, and a name with a number that stood at its
/// beginning.
pub const ANCHOR: (&str, &str, (&str, f64)) = (
    "Dropping the anchor",
    "Let out five times as much chain as it is deep.",
    ("depth", 12.5),
);

/// What the owner wrote below `Notes for Gus`, before a mention of the guest, who was told of it.
pub const ASKED_FOR: &str = "The boat is ready for";

// From here on: what no data file up to 0.3.2 has.

/// The connection to the model that the admin of the server has chosen for search by meaning. It has no key.
pub const AT_HOME: &str = "At home";

// From here on: what no data file up to 0.3.3 has.

/// The page with each kind of block that is new since: its title, and its two headings, which a list of them names.
pub const LOGBOOK: (&str, [&str; 2]) = ("Logbook", ["Speed", "On the way"]);

/// The formula in a line of it, and the one that stands on its own.
pub const FORMULAS: [&str; 2] = ["v = \\frac{s}{t}", "s = \\int_0^t v \\, dt"];

/// The video on it, as much of one as says what it is, and the sound.
pub const VIDEO: (&str, &[u8]) = ("harbour.mp4", b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom");
pub const SOUND: (&str, &[u8]) = ("foghorn.mp3", b"ID3\x04\0\0\0\0\0\0");

/// The name of the public link to [`GARDEN`] that shows what its rows have.
pub const VALUES_LINK: &str = "For the allotment";

/// Who was a member of the first workspace, and deleted their account.
pub const LEFT: &str = "ines@example.org";

/// The page that they left in the space of the team, and the private one, which is in the trash.
pub const LEFT_BEHIND: [&str; 2] = ["Harbour map", "Thoughts at sea"];

/// The workspace that had nobody else in it.
pub const LEFT_ALONE: &str = "Alone at sea";

/// What the owner imported from Notion: a page, and a database with a row, its column and the number in it.
pub const PANTRY: &str = "Pantry";
pub const SPICES: (&str, &str, (&str, f64)) = ("Spices", "Saffron", ("Jars", 3.0));

/// A file that the page links to, and that the export does not have. The report of the import names it.
pub const NOT_THERE: &str = "Cellar";
