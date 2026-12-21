pub trait ExtractId {
    fn extract_id(&self) -> Option<(u32, ImageFormat)>;
}

impl ExtractId for String {
    /// parses an image file name such as `42.webp` into its id and format.
    fn extract_id(&self) -> Option<(u32, ImageFormat)> {
        let (id, extension) = self.split_once('.')?;
        let format = match extension {
            "png" => ImageFormat::Png,
            "webp" => ImageFormat::WebP,
            _ => return None,
        };
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some((id.parse().ok()?, format))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    WebP,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_id_and_format() {
        assert_eq!(
            "42.webp".to_string().extract_id(),
            Some((42, ImageFormat::WebP))
        );
        assert_eq!(
            "7.png".to_string().extract_id(),
            Some((7, ImageFormat::Png))
        );
    }

    #[test]
    fn rejects_other_names() {
        for name in [
            "42",
            "42.jpg",
            "42xwebp",
            "+42.webp",
            ".webp",
            "a.webp",
            "1.webp.webp",
        ] {
            assert_eq!(name.to_string().extract_id(), None, "{name}");
        }
    }
}
