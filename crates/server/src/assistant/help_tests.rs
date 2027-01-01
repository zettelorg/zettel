use super::*;

#[test]
fn nobody_is_shown_half_of_a_link() {
    for (text, shown) in [
        (
            "the [plan](https://link.invalid/1) is",
            "the [plan](https://link.invalid/1) is",
        ),
        ("the [plan](https://li", "the "),
        ("the [plan]", "the "),
        ("the [pl", "the "),
        ("- [ ] milk", "- [ ] milk"),
        ("a [note] is", "a [note] is"),
        ("an [open one\nand on", "an [open one\nand on"),
        ("no link", "no link"),
    ] {
        assert_eq!(without_half_a_link(text), shown);
    }
}

/// While more comes nobody is shown the beginning of an address, and at the end all is there as it was written.
#[test]
fn what_is_suggested_so_far_has_no_half_of_a_link() -> Result<(), Box<dyn std::error::Error>> {
    let source = Source {
        masked: Masked::new(&[])?,
        read_as: ReadAs::Beside,
        fence: BareFence::Code,
    };
    let standing = |state| Standing {
        id: TextHelpId::generate(),
        state,
        source: Arc::new(source.clone()),
    };
    let shown = |state| {
        let blocks = standing(state).blocks("See the [plan](https://li")?;
        Ok::<_, Box<dyn std::error::Error>>(serde_json::to_string(&blocks)?)
    };
    let running = shown(TextHelpState::Running)?;
    assert!(
        running.contains("See the") && !running.contains("plan"),
        "{running}"
    );
    let done = shown(TextHelpState::Done)?;
    assert!(done.contains("[plan](https://li"), "{done}");
    assert!(
        standing(TextHelpState::Declined)
            .blocks("I will not.")?
            .is_empty()
    );
    Ok(())
}
