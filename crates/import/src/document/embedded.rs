//! Pictures written into a note as `data:` addresses.

/// A raster image in Base64.
///
/// Only formats that cannot carry scripts are accepted, which leaves out SVG. The content is not
/// decoded here, so treat it like any upload: check that it is what it claims to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedImage {
    format: RasterFormat,
    base64: String,
}

/// The formats an [`EmbeddedImage`] can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RasterFormat {
    /// `image/png`
    Png,
    /// `image/jpeg`
    Jpeg,
    /// `image/gif`
    Gif,
    /// `image/webp`
    Webp,
    /// `image/avif`
    Avif,
    /// `image/bmp`
    Bmp,
}

/// The address is not a Base64 image in an accepted format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not an embedded raster image")]
pub struct InvalidImage;

impl RasterFormat {
    /// The MIME type.
    #[must_use]
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Avif => "image/avif",
            Self::Bmp => "image/bmp",
        }
    }

    fn from_mime(mime: &str) -> Option<Self> {
        match mime.to_ascii_lowercase().as_str() {
            "image/png" | "image/apng" => Some(Self::Png),
            "image/jpeg" | "image/jpg" => Some(Self::Jpeg),
            "image/gif" => Some(Self::Gif),
            "image/webp" => Some(Self::Webp),
            "image/avif" => Some(Self::Avif),
            "image/bmp" => Some(Self::Bmp),
            _ => None,
        }
    }
}

impl EmbeddedImage {
    /// Reads a `data:image/…;base64,…` address.
    ///
    /// # Errors
    /// [`InvalidImage`] for other formats, SVG among them, and for content that is not Base64.
    pub fn parse(address: &str) -> Result<Self, InvalidImage> {
        let (header, content) = address.split_once(',').ok_or(InvalidImage)?;
        Self::from_parts(header, content)
    }

    /// The same, for an address already split at its comma.
    pub(crate) fn from_parts(header: &str, content: &str) -> Result<Self, InvalidImage> {
        let (scheme, header) = header.trim().split_once(':').ok_or(InvalidImage)?;
        let mut parameters = header.split(';');
        let format = parameters
            .next()
            .and_then(RasterFormat::from_mime)
            .ok_or(InvalidImage)?;
        let is_base64 = parameters.any(|parameter| parameter.eq_ignore_ascii_case("base64"));
        let base64: String = content
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        let is_valid = scheme.eq_ignore_ascii_case("data") && is_base64 && is_base64_text(&base64);
        match is_valid {
            true => Ok(Self { format, base64 }),
            false => Err(InvalidImage),
        }
    }

    /// The format the image claims to have.
    #[must_use]
    pub fn format(&self) -> RasterFormat {
        self.format
    }

    /// The content in standard Base64.
    #[must_use]
    pub fn base64(&self) -> &str {
        &self.base64
    }
}

fn is_base64_text(text: &str) -> bool {
    let digits = text.trim_end_matches('=');
    !digits.is_empty() && text.len() - digits.len() <= 2 && digits.bytes().all(is_base64_digit)
}

pub(crate) fn is_base64_digit(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_raster_images_in_base64() {
        let image = EmbeddedImage::parse("data:image/JPG;charset=x;base64,AA /+\n==").unwrap();
        assert_eq!(image.format(), RasterFormat::Jpeg);
        assert_eq!(image.base64(), "AA/+==");
        for bad in [
            "data:image/svg+xml;base64,AAAA",
            "data:image/svg+xml,<svg/>",
            "data:text/html;base64,AAAA",
            "data:image/png,AAAA",
            "data:image/png;base64,",
            "data:image/png;base64,\"><script>",
            "https://a.example/image/png;base64,AAAA",
            "",
        ] {
            assert_eq!(EmbeddedImage::parse(bad), Err(InvalidImage), "{bad}");
        }
    }
}
