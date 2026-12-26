//! New secrets.

/// 32 bytes from the operating system, for every secret the server makes:
/// `SessionSecret::from_bytes(&random_bytes()?)`.
///
/// # Errors
///
/// Fails if the operating system has no randomness to give.
pub fn random_bytes() -> Result<[u8; 32], getrandom::Error> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_bytes_differ() {
        assert_ne!(random_bytes().unwrap(), random_bytes().unwrap());
    }
}
