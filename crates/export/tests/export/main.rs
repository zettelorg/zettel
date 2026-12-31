//! An archive as whoever exports makes it, opened again by another program.

// `cfg(test)` tells clippy that all of it is test code.
#[cfg(test)]
mod archive;
#[cfg(test)]
mod databases;
#[cfg(test)]
mod every_kind;
#[cfg(test)]
mod front_matter;
#[cfg(test)]
mod hostile;
#[cfg(test)]
mod memory;
#[cfg(test)]
mod read_back;
#[cfg(test)]
mod reliable;
#[cfg(test)]
mod support;
#[cfg(test)]
mod threads;
