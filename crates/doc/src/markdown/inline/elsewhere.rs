//! Links of a text from elsewhere, which names nothing by our ids.

use pulldown_cmark::CowStr;
use zettel_api::{ImageWidth, LinkHref};

use super::super::OURS;
use super::{OpenLink, Piece, Title};

impl OpenLink<'_> {
    /// To something that has an address here.
    pub(in super::super) fn to(href: &LinkHref) -> Self {
        Self {
            is_image: false,
            address: href.as_str().to_owned().into(),
            title: Title::None,
            width: None,
        }
    }

    pub(in super::super) fn into_picture(self, width: Option<ImageWidth>) -> Self {
        Self {
            is_image: true,
            width,
            ..self
        }
    }
}

impl Piece<'_> {
    /// Takes the address off a link that names something by an id, in a text whose ids are not ours.
    pub(in super::super) fn forget_ids(&mut self) {
        if let Self::OpenLink(link) = self
            && let Some(scheme) = link.address.get(..OURS.len())
            && scheme.eq_ignore_ascii_case(OURS)
        {
            link.address = CowStr::Borrowed("?");
        }
    }
}
