//! What works no more as it did in the last release, and why. Each is a line that the test prints, or its beginning: the
//! name of a type stands for all that is in it. Once a release is out, nothing is left here.

pub(crate) const ACCEPTED: &[(&[&str], &str)] = &[
    (
        &["MovePage", "NewPage", "RestorePage"],
        "The place of a page is said in plain fields, such as `parent_page_id`, which a model and a person get right at once.",
    ),
    (
        &["PageEdit"],
        "Several changes of a page go in one request, in plain fields. The old body for a title is still taken.",
    ),
    (
        &["WriteBody", "WriteMarkdown"],
        "What to do with a text is said in plain fields, and `expected` can be left out.",
    ),
    (
        &["TokenReach(kind=workspace).mcp"],
        "What a token may do over MCP is its scope alone, so there is nothing to say about it any more.",
    ),
];
