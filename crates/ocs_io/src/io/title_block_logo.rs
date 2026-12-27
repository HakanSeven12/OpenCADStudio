//! Reads the file of a logo for a title block: an SVG of plain shapes becomes
//! lines and filled areas, and all else becomes a picture in the drawing.

use std::path::Path;

use document::types::Vector3;
use document::EntityType;
use ocs_model::title_block::block::{Logo, Shape};
use resvg::usvg;

use super::ole_embed::{build_embedded_ole, EmbeddedImage};
use crate::{t, tf};

const MOST_BYTES: u64 = 20 * 1024 * 1024;
const MOST_PIXELS: u32 = 8000;
/// An SVG with more points stays a picture: a hatch of so many is slow.
const MOST_POINTS: usize = 5000;
/// The long side of the picture made of such an SVG.
const PICTURE: f32 = 2000.0;

/// A logo with what the window shows of it.
#[derive(Clone, Debug, PartialEq)]
pub struct LogoFile {
    pub logo: Logo,
    /// A PNG or JPEG of it.
    pub preview: Vec<u8>,
    /// What the user should know.
    pub note: Option<String>,
}

pub fn read(path: &Path) -> Result<LogoFile, String> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let unread = |error: String| tf!("Cannot read \"{}\": {}", name, error).into_owned();
    let size = std::fs::metadata(path)
        .map_err(|error| unread(error.to_string()))?
        .len();
    if size > MOST_BYTES {
        return Err(t!("The logo file is larger than 20 MB. Use a smaller one.").into_owned());
    }
    let bytes = std::fs::read(path).map_err(|error| unread(error.to_string()))?;
    from_bytes(&name, bytes).map_err(unread)
}

pub fn from_bytes(name: &str, bytes: Vec<u8>) -> Result<LogoFile, String> {
    let is_svg = name
        .rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("svg"));
    if !is_svg {
        return picture(name, bytes, None);
    }
    let options = usvg::Options {
        fontdb: ocs_model::text::sysfont::fontdb_snapshot(),
        ..Default::default()
    };
    let tree = usvg::Tree::from_data(&bytes, &options).map_err(|error| error.to_string())?;
    let preview = raster(&tree)?;
    let size = tree.size();
    let size = (f64::from(size.width()), f64::from(size.height()));
    let mut found = Shapes {
        height: size.1,
        // 0.2 % of the width of the logo.
        error: (size.0.max(size.1) * 0.002) as f32,
        points: 0,
        shapes: Vec::new(),
    };
    if found.group(tree.root()).is_some() && !found.shapes.is_empty() {
        return Ok(LogoFile {
            logo: Logo::from_shapes(&found.shapes, size),
            preview,
            note: None,
        });
    }
    let note = t!("This logo has effects that lines cannot show. It becomes a picture.");
    picture(name, preview, Some(note.into_owned()))
}

fn picture(name: &str, bytes: Vec<u8>, note: Option<String>) -> Result<LogoFile, String> {
    // The size is in the header: a huge picture is refused before it is read.
    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let (w, h) = reader
        .into_dimensions()
        .map_err(|error| error.to_string())?;
    if w.max(h) > MOST_PIXELS {
        return Err(tf!("the picture has more than {} pixels on a side", MOST_PIXELS).into_owned());
    }
    let image = EmbeddedImage::from_bytes(name.to_string(), bytes)?;
    let size = (f64::from(image.pixel_width), f64::from(image.pixel_height));
    if size.0 < 1.0 || size.1 < 1.0 {
        return Err(t!("the picture is empty").into_owned());
    }
    let frame = build_embedded_ole(
        &image,
        Vector3::new(0.0, size.1, 0.0),
        Vector3::new(size.0, 0.0, 0.0),
    );
    Ok(LogoFile {
        logo: Logo {
            entities: vec![EntityType::Ole2Frame(Box::new(frame))],
            size,
        },
        preview: image.bytes,
        note,
    })
}

fn raster(tree: &usvg::Tree) -> Result<Vec<u8>, String> {
    let size = tree.size();
    let scale = PICTURE / size.width().max(size.height());
    let side = |length: f32| ((length * scale).ceil() as u32).max(1);
    let mut pixels = resvg::tiny_skia::Pixmap::new(side(size.width()), side(size.height()))
        .ok_or_else(|| t!("the picture is empty").into_owned())?;
    resvg::render(
        tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    pixels.encode_png().map_err(|error| error.to_string())
}

struct Shapes {
    /// Of the SVG, whose y goes down.
    height: f64,
    error: f32,
    points: usize,
    shapes: Vec<Shape>,
}

type Point = usvg::tiny_skia_path::Point;
/// Points in a row, and whether they close.
type Run = (Vec<(f64, f64)>, bool);

impl Shapes {
    /// Adds the shapes of `group`, or stops at one that lines cannot show.
    fn group(&mut self, group: &usvg::Group) -> Option<()> {
        let plain = group.opacity().get() >= 1.0
            && group.blend_mode() == usvg::BlendMode::Normal
            && group.clip_path().is_none()
            && group.mask().is_none()
            && group.filters().is_empty();
        if !plain {
            return None;
        }
        for node in group.children() {
            match node {
                usvg::Node::Group(group) => self.group(group)?,
                usvg::Node::Path(path) if path.is_visible() => self.path(path)?,
                usvg::Node::Path(_) => {}
                usvg::Node::Text(text) => self.group(text.flattened())?,
                usvg::Node::Image(_) => return None,
            }
        }
        Some(())
    }

    fn path(&mut self, path: &usvg::Path) -> Option<()> {
        let solid = |paint: &usvg::Paint, opacity: usvg::Opacity| match paint {
            usvg::Paint::Color(c) if opacity.get() >= 1.0 => Some([c.red, c.green, c.blue]),
            _ => None,
        };
        let runs = self.outlines(path)?;
        if let Some(fill) = path.fill() {
            let colour = solid(fill.paint(), fill.opacity())?;
            let outlines: Vec<_> = runs
                .iter()
                .map(|(run, _)| run.clone())
                .filter(|run| run.len() > 2)
                .collect();
            // A hatch leaves a hole wherever one outline is in another.
            if fill.rule() == usvg::FillRule::NonZero && !holes_only(&outlines) {
                return None;
            }
            if !outlines.is_empty() {
                self.shapes.push(Shape {
                    outlines,
                    fill: Some(colour),
                    stroke: None,
                });
            }
        }
        if let Some(stroke) = path.stroke() {
            let colour = solid(stroke.paint(), stroke.opacity())?;
            if stroke.dasharray().is_some() {
                return None;
            }
            let transform = path.abs_transform();
            let scale = (transform.sx * transform.sy - transform.kx * transform.ky)
                .abs()
                .sqrt();
            let width = f64::from(stroke.width().get() * scale);
            for closed in [true, false] {
                let outlines: Vec<_> = runs
                    .iter()
                    .filter(|(run, own)| *own == closed && run.len() > 1)
                    .map(|(run, _)| run.clone())
                    .collect();
                if !outlines.is_empty() {
                    self.shapes.push(Shape {
                        outlines,
                        fill: None,
                        stroke: Some((colour, width, closed)),
                    });
                }
            }
        }
        Some(())
    }

    /// The runs of `path` as points, with y up, and whether each closes.
    fn outlines(&mut self, path: &usvg::Path) -> Option<Vec<Run>> {
        use usvg::tiny_skia_path::PathSegment as Segment;
        let data = path.data().clone().transform(path.abs_transform())?;
        let mut runs: Vec<(Vec<Point>, bool)> = Vec::new();
        for segment in data.segments() {
            if let Segment::MoveTo(p) = segment {
                runs.push((vec![p], false));
                continue;
            }
            // A run after a closed one starts where that one did.
            if let Some((run, true)) = runs.last() {
                let start = run[0];
                runs.push((vec![start], false));
            }
            let (run, closed) = runs.last_mut()?;
            let from = *run.last()?;
            match segment {
                Segment::MoveTo(_) => {}
                Segment::LineTo(p) => run.push(p),
                Segment::QuadTo(c, p) => {
                    let mix = |a: Point, b: Point| {
                        Point::from_xy(a.x + (b.x - a.x) * 2. / 3., a.y + (b.y - a.y) * 2. / 3.)
                    };
                    curve(run, [from, mix(from, c), mix(p, c), p], self.error);
                }
                Segment::CubicTo(a, b, p) => curve(run, [from, a, b, p], self.error),
                Segment::Close => *closed = true,
            }
            if self.points + run.len() > MOST_POINTS {
                return None;
            }
        }
        self.points += runs.iter().map(|(run, _)| run.len()).sum::<usize>();
        if self.points > MOST_POINTS {
            return None;
        }
        let height = self.height;
        Some(
            runs.into_iter()
                .map(|(run, closed)| {
                    let mut run: Vec<(f64, f64)> = run
                        .into_iter()
                        .map(|p| (f64::from(p.x), height - f64::from(p.y)))
                        .collect();
                    run.dedup();
                    if closed && run.len() > 1 && run.first() == run.last() {
                        run.pop();
                    }
                    (run, closed)
                })
                .collect(),
        )
    }
}

/// Adds the curve `p` to `run` in steps no further from it than `error`.
fn curve(run: &mut Vec<Point>, p: [Point; 4], error: f32) {
    // The second differences bound how far a chord is from a cubic.
    let bend = |a: Point, b: Point, c: Point| (a.x - 2.0 * b.x + c.x).hypot(a.y - 2.0 * b.y + c.y);
    let most = bend(p[0], p[1], p[2]).max(bend(p[1], p[2], p[3]));
    let steps = (0.75 * most / error).sqrt().ceil().clamp(1.0, 200.0) as usize;
    for n in 1..=steps {
        let t = n as f32 / steps as f32;
        let s = 1.0 - t;
        let weights = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
        let sum = |of: fn(Point) -> f32| weights.iter().zip(p).map(|(w, p)| w * of(p)).sum();
        run.push(Point::from_xy(sum(|p| p.x), sum(|p| p.y)));
    }
}

/// Whether outlines that may lie in one another turn the other way, so that
/// the inner one is a hole by either fill rule.
fn holes_only(outlines: &[Vec<(f64, f64)>]) -> bool {
    let turn = |run: &[(f64, f64)]| -> f64 {
        let next = run.iter().skip(1).chain(run.first());
        run.iter()
            .zip(next)
            .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
            .sum()
    };
    let range = |run: &[(f64, f64)]| {
        run.iter()
            .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, p| {
                [r[0].min(p.0), r[1].min(p.1), r[2].max(p.0), r[3].max(p.1)]
            })
    };
    let runs: Vec<_> = outlines.iter().map(|run| (turn(run), range(run))).collect();
    runs.iter().enumerate().all(|(n, (a, ra))| {
        runs[n + 1..].iter().all(|(b, rb)| {
            let apart = ra[2] <= rb[0] || rb[2] <= ra[0] || ra[3] <= rb[1] || rb[3] <= ra[1];
            apart || (*a > 0.0) != (*b > 0.0)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(body: &str) -> Vec<u8> {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40">{body}</svg>"#)
            .into_bytes()
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(w, h, image::Rgb([200, 20, 20]))
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn outlines(logo: &Logo) -> (usize, usize) {
        let hatches = logo
            .entities
            .iter()
            .filter(|e| matches!(e, EntityType::Hatch(_)));
        let lines = logo
            .entities
            .iter()
            .filter(|e| matches!(e, EntityType::LwPolyline(_)));
        (hatches.count(), lines.count())
    }

    #[test]
    fn plain_shapes_become_areas_and_lines_the_right_way_up() {
        let file = svg(
            r##"<rect x="10" y="0" width="20" height="10" fill="#c80a0a"/>
            <g transform="scale(2)"><path d="M0 0 L10 10" stroke="black" stroke-width="1"/></g>"##,
        );
        let read = from_bytes("a.SVG", file).unwrap();
        assert_eq!((read.logo.size, read.note), ((80.0, 40.0), None));
        assert_eq!(outlines(&read.logo), (1, 1));
        let EntityType::LwPolyline(line) = &read.logo.entities[1] else {
            panic!("a line");
        };
        assert!((line.constant_width - 2.0).abs() < 1e-5);
        assert!(!line.is_closed);
        let ends: Vec<_> = line
            .vertices
            .iter()
            .map(|v| (v.location.x, v.location.y))
            .collect();
        assert_eq!(ends, [(0.0, 40.0), (20.0, 20.0)]);
        let EntityType::Hatch(hatch) = &read.logo.entities[0] else {
            panic!("an area");
        };
        let document::entities::BoundaryEdge::Polyline(edge) = &hatch.paths[0].edges[0] else {
            panic!("an outline");
        };
        let low = edge.vertices.iter().map(|v| v.y).fold(f64::MAX, f64::min);
        assert_eq!((edge.vertices.len(), low), (4, 30.0));
    }

    #[test]
    fn a_circle_keeps_to_its_curve() {
        let read = from_bytes("a.svg", svg(r#"<circle cx="40" cy="20" r="15"/>"#)).unwrap();
        let EntityType::Hatch(hatch) = &read.logo.entities[0] else {
            panic!("an area");
        };
        let document::entities::BoundaryEdge::Polyline(edge) = &hatch.paths[0].edges[0] else {
            panic!("an outline");
        };
        let points = &edge.vertices;
        for (a, b) in points.iter().zip(points.iter().skip(1)) {
            let middle = ((a.x + b.x) / 2.0 - 40.0).hypot((a.y + b.y) / 2.0 - 20.0);
            assert!((middle - 15.0).abs() < 0.17, "{middle}");
        }
    }

    #[test]
    fn what_lines_cannot_show_becomes_a_picture_with_a_note() {
        let many: String = (0..6000)
            .map(|n| format!("L{} {}", n % 80, n % 39))
            .collect();
        for body in [
            r#"<rect width="9" height="9" opacity="0.5"/>"#.to_string(),
            r#"<rect width="9" height="9" stroke="red" stroke-dasharray="2"/>"#.to_string(),
            r#"<linearGradient id="g"><stop stop-color="red"/><stop offset="1"/></linearGradient>
            <rect width="30" height="30" fill="url(#g)"/>"#
                .to_string(),
            // One square in another, turned the same way: no hole.
            r#"<path d="M0 0H30V30H0Z M5 5H20V20H5Z"/>"#.to_string(),
            format!(r#"<path d="M0 0{many}"/>"#),
            String::new(),
        ] {
            let read = from_bytes("a.svg", svg(&body)).unwrap();
            assert!(read.note.is_some(), "{}", &body[..body.len().min(80)]);
            assert!(matches!(read.logo.entities[..], [EntityType::Ole2Frame(_)]));
            assert_eq!(read.logo.size, (2000.0, 1000.0));
        }
        let hole = from_bytes("a.svg", svg(r#"<path d="M0 0H30V30H0Z M5 5V20H20V5Z"/>"#));
        assert_eq!(outlines(&hole.unwrap().logo), (1, 0));
    }

    #[test]
    fn a_picture_keeps_its_size_and_a_bad_file_says_why() {
        let read = from_bytes("a.png", png(30, 10)).unwrap();
        assert_eq!((read.logo.size, read.note), ((30.0, 10.0), None));
        assert!(from_bytes("a.png", b"no picture".to_vec()).is_err());
        assert!(from_bytes("a.svg", b"no picture".to_vec()).is_err());
        assert!(from_bytes("a.png", png(8001, 1)).is_err());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Büro logo.png");
        assert!(read_error(&path).contains("Büro logo.png"));
        std::fs::write(&path, png(4, 4)).unwrap();
        assert!(super::read(&path).is_ok());
    }

    fn read_error(path: &Path) -> String {
        super::read(path).unwrap_err()
    }
}
