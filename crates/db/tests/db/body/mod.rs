//! What is on a page, as it is stored.

mod catching_up;
mod copying;
// `cfg(test)` tells clippy that these may print.
#[cfg(test)]
mod cost;
mod fixtures;
#[cfg(test)]
mod full_disk;
mod history;
mod inspecting;
mod links;
mod marking;
mod may_write;
mod mention_entries;
mod mentioning;
mod migration;
mod notes;
mod opening;
mod own_text;
mod projected_links;
mod projecting;
#[cfg(test)]
mod random;
mod salvaging;
mod saving;
mod settling;
mod starting_over;
#[cfg(test)]
mod storm;
mod support;
#[cfg(test)]
mod thinning;
mod words;
