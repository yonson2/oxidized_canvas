use std::io::Cursor;

use image::ImageFormat;

/// The longest side of a backoffice thumbnail, in pixels: two grid columns on
/// a phone at 3x density.
pub const THUMBNAIL_SIZE: u32 = 480;

/// `jpeg` scales an encoded image down to a JPEG thumbnail. It returns `None`
/// when the bytes are not an image the `image` crate can decode.
#[must_use]
pub fn jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory(bytes).ok()?;
    let thumbnail = image.thumbnail(THUMBNAIL_SIZE, THUMBNAIL_SIZE).into_rgb8();

    let mut buffer = Cursor::new(Vec::new());
    thumbnail.write_to(&mut buffer, ImageFormat::Jpeg).ok()?;
    Some(buffer.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_an_image_down_to_a_jpeg() {
        let mut png = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(1200, 600, image::Rgb([40, 120, 110]))
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();

        let thumbnail = jpeg(png.get_ref()).expect("a thumbnail");
        let decoded = image::load_from_memory(&thumbnail).unwrap();

        assert_eq!(image::guess_format(&thumbnail).unwrap(), ImageFormat::Jpeg);
        assert_eq!((decoded.width(), decoded.height()), (480, 240));
    }

    #[test]
    fn rejects_bytes_that_are_not_an_image() {
        assert!(jpeg(b"fake-image-bytes").is_none());
    }
}
