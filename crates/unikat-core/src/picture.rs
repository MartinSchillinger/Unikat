//! Small pictures of files, to look at and never to decide by.
//!
//! What is decoded here comes from anywhere, so it can be broken or made to
//! fill the memory. Whatever goes wrong, there is just no picture.

use std::io::Cursor;

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

/// The largest file that is read for its picture.
pub(crate) const LARGEST_FILE: u64 = 256 * 1024 * 1024;

/// How much memory a picture may take while it is decoded: enough for 100
/// megapixels.
const LARGEST_PICTURE: u64 = 512 * 1024 * 1024;

/// How large a picture is to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PictureSize {
    /// For lists.
    Small,
    /// For looking at it closely.
    Large,
}

impl PictureSize {
    /// The longest a side may be, in pixels.
    pub fn longest(self) -> u32 {
        match self {
            PictureSize::Small => 176,
            PictureSize::Large => 1600,
        }
    }
}

/// A picture as it is to be shown, turned the right way.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Red, green, blue and alpha of every pixel, row by row.
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({} x {})", self.width, self.height)
    }
}

/// Whether a file of this name can be a picture that [`decode`] understands.
/// Others need not be read.
pub(crate) fn is_known(name: &str) -> bool {
    let format = name.rsplit_once('.').and_then(|(_, ending)| ImageFormat::from_extension(ending));
    format.is_some_and(|format| format.reading_enabled())
}

/// The picture in the content of a file. `None` if there is none that Unikat
/// understands.
pub(crate) fn decode(content: &[u8], size: PictureSize) -> Option<Picture> {
    let mut reader = ImageReader::new(Cursor::new(content)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(LARGEST_PICTURE);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > LARGEST_PICTURE {
        return None;
    }
    // Cameras save pictures as the sensor sees them and note how they were
    // held. A picture without such a note is right as it is.
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    let longest = size.longest();
    if image.width() > longest || image.height() > longest {
        image = image.thumbnail(longest, longest);
    }
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    (width > 0 && height > 0).then(|| Picture { width, height, pixels: image.into_raw() })
}

/// Pictures for tests.
#[cfg(any(test, feature = "test-support"))]
pub mod samples {
    use super::*;

    /// A PNG file in one color.
    pub fn png(width: u32, height: u32, color: [u8; 3]) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(width, height, image::Rgb(color));
        let mut content = Cursor::new(Vec::new());
        image.write_to(&mut content, ImageFormat::Png).expect("it is written to the memory");
        content.into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_pictures_are_made_smaller_and_small_ones_stay() {
        let picture = decode(&samples::png(2000, 1000, [200, 10, 20]), PictureSize::Large).unwrap();
        assert_eq!((picture.width, picture.height), (1600, 800));
        assert_eq!(picture.pixels.len(), 1600 * 800 * 4);
        assert_eq!(picture.pixels[..4], [200, 10, 20, 255]);
        let picture = decode(&samples::png(30, 20, [0; 3]), PictureSize::Small).unwrap();
        assert_eq!((picture.width, picture.height), (30, 20));
        // Never without any pixels, however narrow.
        let picture = decode(&samples::png(4000, 2, [0; 3]), PictureSize::Small).unwrap();
        assert_eq!((picture.width, picture.height), (176, 1));
    }

    /// A JPEG file, 40 wide and 20 high, whose camera was held upright.
    fn upright() -> Vec<u8> {
        let mut content = Cursor::new(Vec::new());
        image::RgbImage::new(40, 20).write_to(&mut content, ImageFormat::Jpeg).unwrap();
        let content = content.into_inner();
        // One entry, 0x0112 with the value 6: turn it by 90 degrees.
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01".to_vec();
        exif.extend([0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0]);
        let length = u16::try_from(exif.len() + 2).unwrap().to_be_bytes();
        [&content[..2], &[0xff, 0xe1], &length, &exif, &content[2..]].concat()
    }

    #[test]
    fn pictures_are_turned_as_the_camera_was_held() {
        let picture = decode(&upright(), PictureSize::Large).unwrap();
        assert_eq!((picture.width, picture.height), (20, 40));
    }

    #[test]
    fn broken_and_huge_pictures_are_none() {
        let png = samples::png(100, 100, [1, 2, 3]);
        assert_eq!(decode(&png[..png.len() / 2], PictureSize::Small), None);
        assert_eq!(decode(b"sand", PictureSize::Small), None);
        assert_eq!(decode(b"", PictureSize::Small), None);
        // A header that promises 60000 x 60000 pixels.
        let mut bmp = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
        bmp.extend(60_000u32.to_le_bytes());
        bmp.extend(60_000u32.to_le_bytes());
        bmp.extend([1, 0, 24, 0]);
        bmp.extend([0; 1000]);
        assert_eq!(decode(&bmp, PictureSize::Small), None);
    }

    #[test]
    fn the_ending_tells_what_is_worth_reading() {
        for name in ["a.jpg", "a.b.JPEG", "a.png", "a.tif", "a.webp", "a.gif", "a.bmp"] {
            assert!(is_known(name), "{name}");
        }
        for name in ["jpg", "a.heic", "a.mov", "a.psd", "a", ""] {
            assert!(!is_known(name), "{name}");
        }
    }
}
