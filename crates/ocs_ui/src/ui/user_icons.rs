//! The pictures of the user's commands: copies in the settings folder, named
//! by their content, so a picture used twice is kept once and the original
//! may move.

use iced::widget::{image, svg};
use iced::{ContentFit, Element, Length};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};


/// The file types a picture may have.
pub const TYPES: &[&str] = &["svg", "png", "bmp"];

/// Largest file of a picture.
pub const MAX_BYTES: usize = 256 * 1024;

/// Largest width and height of a picture.
pub const MAX_PIXELS: u32 = 512;

/// Why a file cannot be a command's picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    /// Over [`MAX_BYTES`].
    TooBig,
    /// Over [`MAX_PIXELS`].
    TooLarge,
    /// Not an SVG, PNG or BMP that can be read.
    Unreadable,
    /// The copy could not be written.
    NotSaved,
}

impl Refused {
    /// What to tell the user.
    pub fn text(self) -> String {
        match self {
            Refused::TooBig => {
                crate::tr!("user-commands", "picture-too-big", kb = (MAX_BYTES / 1024))
            }
            Refused::TooLarge => {
                crate::tr!("user-commands", "picture-too-large", pixels = MAX_PIXELS)
            }
            Refused::Unreadable => crate::tr!("user-commands", "picture-unreadable"),
            Refused::NotSaved => crate::tr!("user-commands", "picture-not-saved"),
        }
    }
}

/// A picture ready to draw.
#[derive(Clone, Debug)]
pub enum Picture {
    Vector(svg::Handle),
    Pixels(image::Handle),
}

/// A file's picture as it was read.
enum Read {
    /// An SVG and its own size.
    Vector(Vec<u8>, iced::Size),
    Pixels(::image::RgbaImage),
}

impl Read {
    /// What a file's bytes hold, or why they are no picture.
    fn from_bytes(bytes: &[u8]) -> Result<Read, Refused> {
        if bytes.len() > MAX_BYTES {
            return Err(Refused::TooBig);
        }
        let format = ::image::guess_format(bytes).ok();
        if let Some(format @ (::image::ImageFormat::Png | ::image::ImageFormat::Bmp)) = format {
            let reader = || ::image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
            // The size is read first: a small file may unpack to a huge one.
            let (width, height) = reader()
                .into_dimensions()
                .map_err(|_| Refused::Unreadable)?;
            if width > MAX_PIXELS || height > MAX_PIXELS {
                return Err(Refused::TooLarge);
            }
            let pixels = reader()
                .decode()
                .map_err(|_| Refused::Unreadable)?
                .into_rgba8();
            return Ok(Read::Pixels(pixels));
        }
        let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default())
            .map_err(|_| Refused::Unreadable)?;
        let size = iced::Size::new(tree.size().width(), tree.size().height());
        Ok(Read::Vector(bytes.to_vec(), size))
    }

    fn picture(self) -> Picture {
        match self {
            Read::Vector(bytes, _) => Picture::Vector(svg::Handle::from_memory(bytes)),
            Read::Pixels(pixels) => {
                let (width, height) = pixels.dimensions();
                Picture::Pixels(image::Handle::from_rgba(width, height, pixels.into_raw()))
            }
        }
    }
}

/// The sides, in pixels, a picture with pixels is also kept at: buttons are
/// 16 and 32 wide, each drawn from a picture twice its side, so it stays
/// sharp on a display at 200 %.
const KEPT_SIDES: [u32; 2] = [32, 64];

/// A picture ready for each size it is drawn at. The GPU draws a large
/// picture small by skipping pixels, which looks rough, so a picture with
/// pixels is made smaller once, with a good filter, when it is loaded.
#[derive(Clone, Debug)]
pub struct Sizes {
    /// By their longest side.
    sizes: Vec<(u32, Picture)>,
    /// The picture's own size.
    natural: iced::Size,
}

impl Sizes {
    fn new(read: Read) -> Sizes {
        let pixels = match read {
            Read::Vector(_, natural) => {
                return Sizes {
                    natural,
                    sizes: vec![(u32::MAX, read.picture())],
                }
            }
            Read::Pixels(pixels) => pixels,
        };
        let (width, height) = pixels.dimensions();
        let side = width.max(height);
        let mut sizes: Vec<(u32, Picture)> = KEPT_SIDES
            .into_iter()
            .filter(|kept| *kept < side)
            .map(|kept| {
                let scaled = ::image::imageops::resize(
                    &pixels,
                    (width * kept / side).max(1),
                    (height * kept / side).max(1),
                    ::image::imageops::FilterType::Lanczos3,
                );
                (kept, Read::Pixels(scaled).picture())
            })
            .collect();
        sizes.push((side, Read::Pixels(pixels).picture()));
        Sizes {
            sizes,
            natural: iced::Size::new(width as f32, height as f32),
        }
    }

    /// The picture to draw `size` wide: the smallest one at least twice
    /// that, or the largest there is.
    pub fn for_size(&self, size: f32) -> &Picture {
        let wanted = (2.0 * size).ceil() as u32;
        let (_, picture) = self
            .sizes
            .iter()
            .find(|(side, _)| *side >= wanted)
            .unwrap_or_else(|| self.sizes.last().expect("a picture has one size at least"));
        picture
    }

    /// Draws the picture on a canvas, fitted in `square`, in its own colours.
    pub fn draw(&self, frame: &mut iced::widget::canvas::Frame, square: iced::Rectangle) {
        let fitted = ContentFit::Contain.fit(self.natural, square.size());
        let bounds = iced::Rectangle::new(
            iced::Point::new(
                square.center_x() - fitted.width / 2.0,
                square.center_y() - fitted.height / 2.0,
            ),
            fitted,
        );
        match self.for_size(square.width) {
            Picture::Vector(handle) => frame.draw_svg(bounds, handle),
            Picture::Pixels(handle) => frame.draw_image(bounds, handle),
        }
    }
}

impl Picture {
    /// The picture in a file's bytes.
    pub fn read(bytes: &[u8]) -> Result<Picture, Refused> {
        Read::from_bytes(bytes).map(Read::picture)
    }

    /// The picture, fitted in `size` × `size`, in its own colours.
    pub fn view<'a, M: 'a>(&self, size: f32, opacity: f32) -> Element<'a, M> {
        let side = Length::Fixed(size);
        match self {
            Picture::Vector(handle) => svg(handle.clone())
                .width(side)
                .height(side)
                .content_fit(ContentFit::Contain)
                .opacity(opacity)
                .into(),
            Picture::Pixels(handle) => image(handle.clone())
                .width(side)
                .height(side)
                .content_fit(ContentFit::Contain)
                .opacity(opacity)
                .into(),
        }
    }
}

/// Where the copies are.
#[cfg(not(target_arch = "wasm32"))]
fn folder() -> Option<PathBuf> {
    Some(crate::config::config_dir()?.join("user-icons"))
}

#[cfg(target_arch = "wasm32")]
fn folder() -> Option<PathBuf> {
    None
}

/// The path of the copy `file`; `None` for a name that is not a copy's, so
/// an edited settings file reaches nothing else.
fn path_of(folder: &Path, file: &str) -> Option<PathBuf> {
    let (name, kind) = file.split_once('.')?;
    (name.len() == 32 && name.chars().all(|c| c.is_ascii_hexdigit()) && TYPES.contains(&kind))
        .then(|| folder.join(file))
}

/// Keep a copy of a picture. Returns the copy's file name.
pub fn store(bytes: &[u8]) -> Result<String, Refused> {
    let kind = match Picture::read(bytes)? {
        Picture::Vector(_) => "svg",
        Picture::Pixels(_) if bytes.starts_with(b"BM") => "bmp",
        Picture::Pixels(_) => "png",
    };
    let hash: String = Sha256::digest(bytes)
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let file = format!("{hash}.{kind}");
    let folder = folder().ok_or(Refused::NotSaved)?;
    let path = folder.join(&file);
    if std::fs::read(&path).is_ok_and(|kept| kept == bytes) {
        return Ok(file);
    }
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&path, bytes))
        .map_err(|_| Refused::NotSaved)?;
    Ok(file)
}

/// The bytes of the copy `file`.
pub fn bytes(file: &str) -> Option<Vec<u8>> {
    std::fs::read(path_of(&folder()?, file)?).ok()
}

/// The copy `file`, ready to draw; `None` when it is gone or broken.
pub fn load(file: &str) -> Option<Picture> {
    Picture::read(&bytes(file)?).ok()
}

/// The copy `file`, ready to draw at each size; `None` when it is gone or
/// broken.
pub fn load_sizes(file: &str) -> Option<Sizes> {
    Read::from_bytes(&bytes(file)?).ok().map(Sizes::new)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A PNG or BMP of one colour.
    pub(crate) fn pixels(side: u32, colour: [u8; 4], format: ::image::ImageFormat) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        ::image::RgbaImage::from_pixel(side, side, ::image::Rgba(colour))
            .write_to(&mut bytes, format)
            .unwrap();
        bytes.into_inner()
    }

    /// A large picture is drawn from a copy made smaller with a good filter,
    /// at twice the size it is drawn; a small one as it is.
    #[test]
    fn a_large_picture_is_kept_smaller_too() {
        let width = |sizes: &Sizes, size: f32| match sizes.for_size(size) {
            Picture::Pixels(image::Handle::Rgba { width, .. }) => *width,
            other => panic!("{other:?}"),
        };
        let large = load_sizes(&store(&pixels(512, [9, 9, 9, 255], ::image::ImageFormat::Png)).unwrap()).unwrap();
        assert_eq!(width(&large, 16.0), 32);
        assert_eq!(width(&large, 32.0), 64);
        assert_eq!(width(&large, 300.0), 512);
        let small = load_sizes(&store(&pixels(20, [9, 9, 8, 255], ::image::ImageFormat::Png)).unwrap()).unwrap();
        assert_eq!(width(&small, 16.0), 20);
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="4" height="4"/></svg>"#;
        let vector = load_sizes(&store(svg).unwrap()).unwrap();
        assert!(matches!(vector.for_size(16.0), Picture::Vector(_)));
    }

    #[test]
    fn a_picture_is_kept_by_its_content() {
        let png = pixels(16, [10, 200, 30, 255], ::image::ImageFormat::Png);
        let first = store(&png).expect("kept");
        assert!(first.ends_with(".png"));
        assert_eq!(store(&png), Ok(first.clone()));
        assert_eq!(bytes(&first), Some(png));
        let other = store(&pixels(16, [11, 200, 30, 255], ::image::ImageFormat::Bmp)).unwrap();
        assert!(other.ends_with(".bmp"));
        assert_ne!(first, other);
        assert!(load(&first).is_some() && load(&other).is_some());
    }

    #[test]
    fn only_a_small_svg_png_or_bmp_is_a_picture() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="9" height="9"/></svg>"#;
        assert!(store(svg).is_ok_and(|file| file.ends_with(".svg")));
        assert_eq!(store(b"not a picture"), Err(Refused::Unreadable));
        assert_eq!(store(b"\x89PNG\r\n\x1a\nbroken"), Err(Refused::Unreadable));
        assert_eq!(store(&vec![b' '; MAX_BYTES + 1]), Err(Refused::TooBig));
        let wide = pixels(MAX_PIXELS + 1, [0; 4], ::image::ImageFormat::Png);
        assert_eq!(store(&wide), Err(Refused::TooLarge));
    }

    #[test]
    fn a_name_that_is_no_copys_reaches_no_file() {
        for file in [
            "../settings.json",
            "settings.json",
            "",
            "0123.png",
            "C:/x.png",
        ] {
            assert!(bytes(file).is_none(), "{file}");
            assert!(path_of(Path::new("icons"), file).is_none(), "{file}");
        }
    }
}
