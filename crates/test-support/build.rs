//! `sqlx::migrate!` embeds `migrations/` at compile time, but the compiler only
//! tracks the files that existed during the last build, so a newly added
//! migration would be missed until something else forced a rebuild.

use std::io::{self, Write as _};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "cargo:rerun-if-changed=../../migrations")
}
