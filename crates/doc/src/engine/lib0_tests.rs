use super::{MAX_SAFE_INTEGER, Reader, WireError, write_buffer, write_uint};

#[test]
fn numbers_survive_a_round_trip() {
    for value in [0, 1, 127, 128, 16_383, 16_384, 1 << 32, MAX_SAFE_INTEGER] {
        let mut bytes = Vec::new();
        write_uint(&mut bytes, value);
        let mut reader = Reader::new(&bytes);
        assert_eq!(reader.uint(), Ok(value));
        assert_eq!(reader.finish(), Ok(()));
    }
}

#[test]
fn a_number_javascript_cannot_hold_is_refused() {
    for value in [MAX_SAFE_INTEGER + 1, u64::MAX] {
        let mut bytes = Vec::new();
        write_uint(&mut bytes, value);
        assert_eq!(Reader::new(&bytes).uint(), Err(WireError::NumberTooLarge));
    }
    assert_eq!(
        Reader::new(&[0xff; 64]).uint(),
        Err(WireError::NumberTooLarge)
    );
}

#[test]
fn a_length_past_the_end_reads_nothing() {
    let mut bytes = Vec::new();
    write_uint(&mut bytes, MAX_SAFE_INTEGER);
    bytes.push(b'x');
    assert_eq!(Reader::new(&bytes).buffer(), Err(WireError::UnexpectedEnd));
    assert_eq!(Reader::new(&[]).uint(), Err(WireError::UnexpectedEnd));
    assert_eq!(Reader::new(&[0x80]).uint(), Err(WireError::UnexpectedEnd));
}

#[test]
fn strings_must_be_utf8() {
    let mut bytes = Vec::new();
    write_buffer(&mut bytes, "🔥é".as_bytes());
    assert_eq!(Reader::new(&bytes).string(), Ok("🔥é"));
    assert!(matches!(
        Reader::new(&[1, 0xff]).string(),
        Err(WireError::InvalidUtf8(_))
    ));
}

#[test]
fn signed_numbers_keep_their_sign() {
    // lib0 `writeVarInt`: the second highest bit of the first byte is the sign.
    for (bytes, negative) in [
        (&[0x00][..], false),
        (&[0x41], true),
        (&[0xc0, 0x01], true),
        (&[0x80, 0x01], false),
    ] {
        let mut reader = Reader::new(bytes);
        assert_eq!(reader.int_is_negative(), Ok(negative));
        assert_eq!(reader.finish(), Ok(()));
    }
}
