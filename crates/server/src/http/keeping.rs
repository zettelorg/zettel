//! Bytes on their way to somebody, with what they keep from others meanwhile.

use bytes::Bytes;

/// The bytes and what they keep. That is given back when the last piece of them is dropped: written, or given up with
/// its connection. Nothing else gives it back, so nobody can forget to.
struct Keeping<B, K> {
    bytes: B,
    _kept: K,
}

impl<B: AsRef<[u8]>, K> AsRef<[u8]> for Keeping<B, K> {
    fn as_ref(&self) -> &[u8] {
        self.bytes.as_ref()
    }
}

/// `bytes`, every piece of which holds on to `kept`.
pub(crate) fn keeping<B, K>(bytes: B, kept: K) -> Bytes
where
    B: AsRef<[u8]> + Send + 'static,
    K: Send + 'static,
{
    Bytes::from_owner(Keeping { bytes, _kept: kept })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn what_is_kept_is_given_back_with_the_last_piece() {
        let kept = Arc::new(());
        let mut bytes = keeping(vec![1, 2, 3, 4], Arc::clone(&kept));
        assert_eq!(bytes, [1, 2, 3, 4][..]);
        let piece = bytes.split_to(2);
        drop(bytes);
        assert_eq!(Arc::strong_count(&kept), 2);
        drop(piece);
        assert_eq!(Arc::strong_count(&kept), 1);
    }
}
