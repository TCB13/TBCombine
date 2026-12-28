use std::{fmt, io};

use rust_i18n::t;

#[derive(Debug)]
pub enum Error {
    NoImages,
    /// The canvas would need too much memory.
    CanvasTooLarge { w: u64, h: u64 },
    /// The canvas exceeds what the chosen file format can store.
    FormatLimit { format: &'static str, max: u32 },
    UnsupportedFormat,
    Resize(String),
    Image(image::ImageError),
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoImages => f.write_str(&t!("There are no images to combine")),
            Self::CanvasTooLarge { w, h } => {
                f.write_str(&t!("The combined image (%{w} x %{h}) is too large; lower the resize ratio", w = w, h = h))
            }
            Self::FormatLimit { format, max } => {
                f.write_str(&t!("%{format} images cannot be larger than %{max} pixels per side", format = format, max = max))
            }
            Self::UnsupportedFormat => {
                f.write_str(&t!("Unsupported file type; use %{formats}", formats = "JPG, PNG, GIF, BMP, TIFF, WebP"))
            }
            Self::Resize(e) => f.write_str(&t!("Could not resize an image: %{error}", error = e)),
            Self::Image(e) => e.fmt(f),
            Self::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<image::ImageError> for Error {
    fn from(e: image::ImageError) -> Self {
        Self::Image(e)
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
