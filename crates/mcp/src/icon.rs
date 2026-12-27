//! Zettel's icon, for a client that shows one beside the name of the server.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rmcp::model::Icon;

/// `mise run gen:icons` makes it from the drawing of the UI.
const PNG: &[u8] = include_bytes!("icon-64x64.png");
const SIZE: &str = "64x64";

/// The picture itself and no address of one. A client that speaks to `ztl mcp` knows no server to fetch
/// it from, and one that does would have to decide whether it trusts the address.
pub(crate) fn icons() -> Vec<Icon> {
    let picture = format!("data:image/png;base64,{}", STANDARD.encode(PNG));
    let icon = Icon::new(picture)
        .with_mime_type("image/png")
        .with_sizes(vec![SIZE.to_owned()]);
    vec![icon]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG says how wide and how high it is in the eight bytes after its first sixteen.
    #[test]
    fn the_picture_is_a_png_of_the_size_that_is_said() {
        let side = 64_u32.to_be_bytes();
        assert_eq!(&PNG[1..4], b"PNG");
        assert_eq!(PNG[16..24], [side, side].concat());
        assert_eq!(SIZE, "64x64");
    }
}
