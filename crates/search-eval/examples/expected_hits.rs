//! Writes what the browser file has to find: `tests/expected-hits.tsv`, or the same for a workspace of
//! another size.

use std::io::Write as _;

fn main() -> anyhow::Result<()> {
    let size = std::env::args().nth(1);
    let size = size.map_or(Ok(2_000), |size| size.parse())?;
    let hits = zettel_search_eval::titles::expected_hits(size)?;
    std::io::stdout().write_all(hits.as_bytes())?;
    Ok(())
}
