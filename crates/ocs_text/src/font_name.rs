//! Which font draws for the name a drawing gives.
//!
//! A text style and the `\f` and `\F` codes of an MTEXT name a font in one of
//! two ways. A typeface (`Arial`) is the installed family of that very name. A
//! font file (`romans`, `arial.ttf`) is an SHX file first, then an installed
//! TrueType file; never a font of a similar name. (Measured with some nine
//! hundred names, each in a drawing of its own.) [`Face::resolve`] tells what
//! draws for a font that is nowhere.

use std::path::{Path, PathBuf};

use document::tables::TextStyle;
use document::Document;

use super::font_face::Face;
use super::{font_repo, known_fonts, lff, shx, sysfont};

/// The TrueType files that took the place of the PostScript fonts of older
/// drawings, by the name of those fonts without the `_` that fill it up to
/// eight letters (`sasb____.pfb`).
const POSTSCRIPT: &[(&str, &str)] = &[
    ("cibt", "cityb___.ttf"),
    ("cobt", "counb___.ttf"),
    ("eur", "eurr____.ttf"),
    ("euro", "eurro___.ttf"),
    ("par", "panroman.ttf"),
    ("rom", "romantic.ttf"),
    ("romb", "romab___.ttf"),
    ("romi", "romai___.ttf"),
    ("sas", "sanss___.ttf"),
    ("sasb", "sanssb__.ttf"),
    ("sasbo", "sanssbo_.ttf"),
    ("saso", "sansso__.ttf"),
    ("suf", "supef___.ttf"),
    ("te", "technic_.ttf"),
    ("teb", "techb___.ttf"),
    ("tel", "techl___.ttf"),
];

/// Where the font files a drawing names are looked for first, and the code
/// page its SHX letters are numbered in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontFiles {
    folder: Option<PathBuf>,
    code_page: String,
    /// Whether the text style names a big font that is nowhere.
    pub lacks_big: bool,
    /// The drawing's style of that name.
    pub standard: Option<Box<TextStyle>>,
}

impl FontFiles {
    /// For a text of no drawing: its font files are next to `folder`'s files,
    /// and `code_page` is a drawing's (`ANSI_1252`).
    pub fn in_folder(folder: &Path, code_page: &str) -> Self {
        Self {
            folder: Some(folder.to_path_buf()),
            code_page: code_page.to_string(),
            ..Self::default()
        }
    }

    pub fn of(document: &Document) -> Self {
        let path = document.source_path.as_deref().map(Path::new);
        Self {
            folder: path.and_then(Path::parent).map(Path::to_path_buf),
            code_page: document.header.code_page.clone(),
            lacks_big: false,
            standard: document.text_styles.get("Standard").cloned().map(Box::new),
        }
    }

    /// The font, as [`Face::resolve`] takes it, of the typeface `name`.
    pub fn typeface(&self, name: &str) -> String {
        let name = clean(name);
        if lff::is_shx_name(name) {
            return self.file(name);
        }
        let family = match sysfont::canonical_family_name(name) {
            Some(family) if family.eq_ignore_ascii_case(name) => Some(family),
            // The stroke font of a family that is not installed stands in.
            _ if lff::is_builtin(stem(name)) => None,
            _ => self.installed(name),
        };
        match family {
            Some(family) if name.starts_with('@') => sysfont::for_columns(&family),
            Some(family) => true_type(family),
            None => true_type(stem(name).to_string()),
        }
    }

    /// The font, as [`Face::resolve`] takes it, of the font file `name`.
    pub fn file(&self, name: &str) -> String {
        let name = clean(name);
        if let Some(path) = self.shx(name) {
            return path;
        }
        // A missing `.shx` file draws in the stroke font of its name, never in
        // a TrueType face.
        if lff::is_shx_name(name) {
            return file_name(name).to_string();
        }
        if !is_true_type(name) && lff::is_builtin(stem(name)) {
            return stem(name).to_string();
        }
        match self.true_type_file(name) {
            Some(family) if name.starts_with('@') => sysfont::for_columns(&family),
            Some(family) => true_type(family),
            None => stem(postscript(name).unwrap_or(name)).to_string(),
        }
    }

    /// The installed family of the TrueType font file `name`, which may leave
    /// its extension out, or else the family called so.
    pub fn true_type_file(&self, name: &str) -> Option<String> {
        let name = clean(name);
        if let Some(family) = postscript(name).and_then(sysfont::family_for_file) {
            return Some(family);
        }
        if !is_true_type(name) {
            let file = |extension| format!("{}.{extension}", file_name(name));
            let mut files = ["ttf", "ttc", "otf"].into_iter().map(file);
            if let Some(family) = files.find_map(|file| sysfont::family_for_file(&file)) {
                return Some(family);
            }
        }
        self.installed(name)
    }

    /// The installed family that a typeface or a font file names, but not one
    /// that only looks like it: [`Face::resolve`] knows that one by the name.
    fn installed(&self, name: &str) -> Option<String> {
        sysfont::family_for_reference_at(name, self.folder.as_deref())
            .filter(|_| !sysfont::is_look_alike(name) || sysfont::family_for_file(name).is_some())
    }

    /// `font` paired with the big font file `big`, which supplies the
    /// double-byte characters; `font` alone without that file, or when it is a
    /// typeface, which takes nothing from a big font, not even its blank
    /// (measured).
    pub fn with_big_font(&self, font: String, big: &str) -> String {
        let Some(big) = font_repo::style_shx_file(clean(big)) else {
            return font;
        };
        let find = |file: &str| font_repo::font_file_path(file, self.folder.as_deref());
        let mut path = find(&big);
        // `chinese.shx` was a file of shapes; its characters are in the
        // standard Big5 font.
        if !path.as_deref().is_some_and(shx::is_bigfont)
            && file_name(&big).eq_ignore_ascii_case("chinese.shx")
        {
            path = find("chineset.shx")
                .filter(|path| shx::is_bigfont(path))
                .or(path);
        }
        match path.filter(|_| !Face::resolve(&font).is_typeface()) {
            Some(path) => Face::with_big_font(&font, &path),
            None => font,
        }
    }

    /// The SHX file `name`. Legacy SHX glyphs are numbered in the drawing's
    /// code page, not necessarily in Unicode: the page rides along in the
    /// font's name, so every text renderer and the SDF cache use the right
    /// shape (a Unicode font ignores it).
    fn shx(&self, name: &str) -> Option<String> {
        let file = font_repo::style_shx_file(name)?;
        let path = font_repo::font_file_path(&file, self.folder.as_deref())?;
        if shx::file_on_disk(&path) && shx::font_metrics(&path).is_some() {
            Some(Face::with_code_page(&path, &self.code_page))
        } else {
            Some(path)
        }
    }
}

/// A `family` told from the stroke font of its name: `RomanS` is the family of
/// `romans__.ttf` too, and a name that means the TrueType face means that one.
/// An empty style suffix tells them apart.
fn true_type(family: String) -> String {
    if lff::is_builtin(&family) || known_fonts::shx(&family).is_some() {
        format!("{family}{}", sysfont::STYLE_SEP)
    } else {
        family
    }
}

/// `name` up to the zero that ends it in some files, blanks left out.
fn clean(name: &str) -> &str {
    name.split('\0').next().unwrap_or_default().trim()
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path).trim()
}

fn extension(path: &str) -> Option<String> {
    let (_, extension) = file_name(path).rsplit_once('.')?;
    Some(extension.to_ascii_lowercase())
}

pub(super) fn is_true_type(path: &str) -> bool {
    matches!(extension(path).as_deref(), Some("ttf" | "ttc" | "otf"))
}

pub(super) fn is_postscript(path: &str) -> bool {
    extension(path).as_deref() == Some("pfb") || postscript(path).is_some()
}

/// The file name without the extension of a TrueType or PostScript font.
fn stem(path: &str) -> &str {
    let file = file_name(path);
    match (file.rsplit_once('.'), extension(file).as_deref()) {
        (Some((stem, _)), Some("ttf" | "ttc" | "otf" | "pfb")) => stem,
        _ => file,
    }
}

/// The TrueType file that draws for the PostScript font `name`.
fn postscript(name: &str) -> Option<&'static str> {
    let stem = stem(name).to_ascii_lowercase();
    let short = (stem.len() == 8).then(|| stem.trim_end_matches('_'))?;
    let (_, file) = POSTSCRIPT.iter().find(|(name, _)| *name == short)?;
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_font::{bar_font, Letter, TestFont};
    use rstest::rstest;

    /// Registers a one-letter font called `family` in the font file `file`.
    fn install(family: &str, file: &str) {
        let letters = vec![
            Letter::bar(None, (0, 0), (100, 700)),
            Letter::bar('A', (100, 0), (500, 700)),
        ];
        TestFont::new(family, letters).register(file);
    }

    /// The fonts of a drawing in a folder of its own, which holds `files`.
    fn drawing(tag: &str, files: &[(&str, Vec<u8>)]) -> (FontFiles, PathBuf) {
        let dir = std::env::temp_dir().join(format!("ocs-font-name-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, data) in files {
            std::fs::write(dir.join(name), data).unwrap();
        }
        let mut doc = Document::new();
        doc.source_path = Some(dir.join("drawing.dwg").to_string_lossy().into_owned());
        (FontFiles::of(&doc), dir)
    }

    /// A typeface is the family of that name in any case, never one that only
    /// shares the start of it.
    #[test]
    fn a_typeface_is_the_family_of_its_very_name() {
        install("Ocs Named Heavy", "ocs-named-heavy.ttf");
        let files = FontFiles::default();
        for name in [
            "Ocs Named Heavy",
            "OCS NAMED HEAVY",
            " ocs named heavy\0",
            "ocs-named-heavy.ttf",
        ] {
            assert_eq!(files.typeface(name), "Ocs Named Heavy", "{name}");
        }
        for name in ["Ocs Named", "Ocs Named Heavy Wide"] {
            assert_eq!(files.typeface(name), name);
            assert!(Face::resolve(name).ttf_family().is_none(), "{name}");
        }
    }

    /// Windows holds a typeface name to 31 characters, and so does a drawing
    /// made there.
    #[test]
    fn a_long_typeface_is_found_by_its_first_31_characters() {
        let whole = "Ocs Typeface Of A Long Name SemiCondensed";
        install(whole, "ocs-long-name.ttf");
        let files = FontFiles::default();
        assert_eq!(files.typeface(&whole[..31]), whole);
        for name in [&whole[..30], &whole[..32]] {
            assert_eq!(files.typeface(name), name);
        }
    }

    /// A typeface that is not here is not the stroke font of its name.
    #[test]
    fn a_typeface_is_told_from_the_stroke_font_of_its_name() {
        let files = FontFiles::default();
        for name in ["RomanS", "GENISO"] {
            let (typeface, file) = (files.typeface(name), files.file(&format!("{name}.shx")));
            assert!(Face::resolve(&typeface).is_typeface(), "{typeface}");
            assert!(!Face::resolve(&file).is_typeface(), "{file}");
        }
    }

    #[rstest]
    #[case::bare("ocs-file-name")]
    #[case::other_case("OCS-FILE-NAME.TTF")]
    #[case::folder_of_another_computer(r"D:\OLD\FONTS\ocs-file-name.ttf")]
    #[case::family("Ocs Of File")]
    fn a_font_file_finds_its_face(#[case] name: &str) {
        install("Ocs Of File", "ocs-file-name.ttf");
        assert_eq!(FontFiles::default().file(name), "Ocs Of File");
    }

    /// The names of the PostScript fonts, filled up to eight letters.
    #[test]
    fn a_postscript_font_draws_in_the_file_that_took_its_place() {
        install("Ocs City", "cityb___.ttf");
        let files = FontFiles::default();
        for name in ["cibt____.pfb", "CIBT____", r"C:\OLD\cibt____.PFB"] {
            assert_eq!(files.file(name), "Ocs City", "{name}");
        }
        assert_eq!(files.file("cibt.pfb"), "cibt");
    }

    /// A bare name and one with an extension of no font are an SHX file first,
    /// next to the drawing whatever folder they name.
    #[test]
    fn an_shx_file_is_found_by_its_stem() {
        let font = shx::tests::synthetic_shapes(&[0x41]);
        let (files, dir) = drawing("stem", &[("ocs-stem.shx", font)]);
        install("Ocs Stem", "ocs-stem.ttf");
        for name in [
            "ocs-stem.shx",
            "OCS-STEM",
            "ocs-stem.shp",
            "ocs-stem.",
            r"C:\OLD\FONTS\ocs-stem",
        ] {
            let font = files.file(name);
            assert!(
                font.to_lowercase().contains("ocs-stem.shx"),
                "{name}: {font}"
            );
        }
        assert_eq!(files.file("ocs-stem.ttf"), "Ocs Stem");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_big_font_rides_with_a_stroke_font_when_it_is_there() {
        let big = shx::tests::synthetic_bigfont();
        let (files, dir) = drawing("big", &[("ocs-big.shx", big)]);
        let font = files.with_big_font("txt".into(), "ocs-big");
        assert!(
            matches!(Face::resolve(&font), Face::WithBig { .. }),
            "{font}"
        );
        assert_eq!(files.with_big_font("txt".into(), "ocs-no-big.shx"), "txt");
        let typeface = bar_font("Beside a big font");
        assert_eq!(files.with_big_font(typeface.clone(), "ocs-big"), typeface);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Not in the strokes of the `standard` font.
    #[test]
    fn a_font_that_is_nowhere_draws_in_simplex() {
        let files = FontFiles::default();
        let advance = |font: String| Face::resolve(&font).glyph('M').unwrap().advance;
        let simplex = advance(files.file("simplex.shx"));
        for font in [
            files.file("ocs-nowhere.shx"),
            files.file("ocs-nowhere"),
            files.typeface("Ocs Nowhere"),
        ] {
            assert_eq!(advance(font), simplex);
        }
        assert_ne!(advance("standard".into()), simplex);
    }
}
