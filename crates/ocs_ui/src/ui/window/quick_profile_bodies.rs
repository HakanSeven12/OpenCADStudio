//! The IFC objects and 3D bodies of a Quick Profile: the tick box's state,
//! the line under the Settings bar, the outlines drawn with their labels,
//! and the corners and edges measuring snaps to.

use super::*;
use crate::modules::civil::quick_profile_bodies::{BodyCut, Ring};
use glam::DVec2;

/// The IFC objects of one profile: shown or not, and what the last cut
/// found.
#[derive(Debug, Clone, Default)]
pub struct Bodies {
    /// The tick box: IFC objects and 3D bodies are cut and shown.
    pub on: bool,
    pub state: BodyState,
    /// Set to stop the cut under way.
    pub stop: Option<Arc<AtomicBool>>,
    /// The number of the last cut started: only its result is taken.
    pub job: u64,
}

impl Bodies {
    /// The outlines shown: the last cut's while the box is ticked.
    pub fn shown(&self) -> Option<&BodyCut> {
        match &self.state {
            BodyState::Done(cut) if self.on => Some(cut),
            _ => None,
        }
    }

    /// Stops the cut under way, if any.
    pub(super) fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

/// Where the cut of the bodies stands.
#[derive(Debug, Clone, Default)]
pub enum BodyState {
    /// Nothing cut: the box is not ticked.
    #[default]
    Idle,
    /// The IFC files being read and cut in the background.
    Reading,
    Done(Arc<BodyCut>),
}

/// A cut of the bodies to start, for the host.
#[derive(Debug, Clone)]
pub struct BodyJob {
    pub profile: u32,
    pub job: u64,
    pub path: Vec<[f64; 2]>,
    pub stop: Arc<AtomicBool>,
}

/// A finished cut of the bodies: equal when it is the same one.
#[derive(Debug, Clone)]
pub struct BodiesDone(pub Arc<BodyCut>);

impl PartialEq for BodiesDone {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Stands for a corner or an edge of a body where a [`Spot`] names its
/// surface.
pub const BODY_POINT: u64 = u64::MAX;

/// What the line under the Settings bar says of the bodies while the box
/// is ticked: that the IFC files are being read, how many bodies the line
/// cuts or that none crosses it, any file not read, and outlines that do
/// not close.
pub fn body_status(profile: &Profile) -> Option<String> {
    let bodies = &profile.bodies;
    if !bodies.on {
        return None;
    }
    let BodyState::Done(cut) = &bodies.state else {
        return Some(crate::tr!("quick-profile", "ifc-reading"));
    };
    let mut said = if cut.sources == 0 {
        crate::tr!("quick-profile", "no-ifc")
    } else if cut.bodies.is_empty() {
        crate::tr!("quick-profile", "no-ifc-crossed")
    } else {
        crate::tr!("quick-profile", "ifc-cut", count = cut.bodies.len().to_string())
    };
    if cut.bodies.iter().flat_map(|b| &b.rings).any(|r| !r.closed) {
        said = format!("{said}  {}", crate::tr!("quick-profile", "ifc-open"));
    }
    if !cut.unread.is_empty() {
        said = format!("{said}  {}", crate::tr!("quick-profile", "ifc-unread", names = cut.unread.join(", ")));
    }
    Some(said.replace(['\u{2068}', '\u{2069}'], ""))
}

/// A ring's points as pixels, round to its first point when it closes.
fn ring_pixels(ring: &Ring, f: &Frame) -> Vec<[f64; 2]> {
    let mut points: Vec<[f64; 2]> = ring.points.iter().map(|p| f.pixel(p[0], p[1])).collect();
    if ring.closed {
        points.extend(points.first().copied());
    }
    points
}

/// The outlines of the bodies the chart of `size` shows through `f`, in
/// `ink`, each body labelled once: above it, else below it, else in its
/// middle, at the first place that covers no other label and, where there
/// is one, no other body. A label with no place free of labels is left out.
pub fn body_marks(profile: &Profile, f: &Frame, size: iced::Size, ink: [f32; 4], text_size: f32) -> Vec<Mark> {
    let Some(cut) = profile.bodies.shown() else { return Vec::new() };
    let plot = Rectangle::new(Point::new(f.left, TOP), iced::Size::new((size.width - RIGHT - f.left).max(0.0), (f.bottom - TOP).max(0.0)));
    let mut marks = Vec::new();
    // Each body's box on the chart, as pixels.
    let mut boxes: Vec<Option<Rectangle>> = Vec::new();
    for body in &cut.bodies {
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for ring in &body.rings {
            let points = ring_pixels(ring, f);
            for p in &points {
                low = [low[0].min(p[0] as f32), low[1].min(p[1] as f32)];
                high = [high[0].max(p[0] as f32), high[1].max(p[1] as f32)];
            }
            marks.extend(clip(points, plot).into_iter().map(|piece| Mark::Line { points: piece.iter().map(|p| [p.x, p.y]).collect(), color: ink, width: 1.2 }));
        }
        boxes.push((low[0] <= high[0]).then(|| Rectangle::new(Point::new(low[0], low[1]), iced::Size::new(high[0] - low[0], high[1] - low[1]))));
    }
    let mut taken: Vec<Rectangle> = Vec::new();
    for (k, body) in cut.bodies.iter().enumerate() {
        let Some(own) = boxes[k] else { continue };
        let w = crate::output::profile_print::text_width(&body.label, text_size);
        let h = text_size + 2.0;
        let middle = own.center_x();
        let places: Vec<Rectangle> = [own.y - h - 1.0, own.y + own.height + 1.0, own.center_y() - h / 2.0]
            .into_iter()
            .map(|y| Rectangle::new(Point::new(middle - w / 2.0, y), iced::Size::new(w, h)))
            .filter(|r| r.x >= plot.x && r.x + r.width <= plot.x + plot.width && r.y >= plot.y && r.y + r.height <= plot.y + plot.height && !taken.iter().any(|t| t.intersects(r)))
            .collect();
        let clear = |r: &&Rectangle| boxes.iter().enumerate().all(|(j, b)| j == k || b.is_none_or(|b| !b.intersects(r)));
        if let Some(r) = places.iter().find(clear).or(places.first()).copied() {
            taken.push(r);
            marks.push(Mark::Text { at: [middle, r.y + h / 2.0], text: body.label.clone(), size: text_size, color: ink, align: Align::Center });
        }
    }
    marks
}

/// A turn sharper than this at a point of an outline makes it a corner; a
/// curve's many small turns are not.
const CORNER_TURN: f64 = 0.25;

/// A spot with its distance in pixels, if one is near.
type Near = Option<(Spot, f32)>;

/// The nearest corner of a body within the snap distance of `at`, else the
/// nearest point on an edge, with its distance in pixels.
pub(super) fn body_spot(profile: &Profile, f: &Frame, at: Point) -> (Near, Near) {
    let Some(cut) = profile.bodies.shown() else { return (None, None) };
    let spot = |p: [f64; 2]| Spot { chainage: p[0], elevation: p[1], surface: Some(BODY_POINT) };
    let near = |best: &mut Near, s: Spot, d: f32| {
        if d <= SNAP && best.is_none_or(|(_, b)| d < b) {
            *best = Some((s, d));
        }
    };
    let (mut corner, mut edge) = (None, None);
    for ring in cut.bodies.iter().flat_map(|b| &b.rings) {
        let n = ring.points.len();
        for k in 0..n {
            let p = ring.points[k];
            let turn = (k > 0 || ring.closed) && (k + 1 < n || ring.closed) && {
                let (a, c) = (DVec2::from(ring.points[(k + n - 1) % n]), DVec2::from(ring.points[(k + 1) % n]));
                let (u, v) = ((DVec2::from(p) - a).normalize_or_zero(), (c - DVec2::from(p)).normalize_or_zero());
                u.perp_dot(v).atan2(u.dot(v)).abs() > CORNER_TURN
            };
            // The two ends of a run that does not close are corners too.
            if turn || (!ring.closed && (k == 0 || k + 1 == n)) {
                near(&mut corner, spot(p), f.point(p[0], p[1]).distance(at));
            }
            if k + 1 < n || ring.closed {
                let q = ring.points[(k + 1) % n];
                let (a, b) = (f.point(p[0], p[1]), f.point(q[0], q[1]));
                let ab = b - a;
                let t = if ab.x == 0.0 && ab.y == 0.0 { 0.0 } else { (((at.x - a.x) * ab.x + (at.y - a.y) * ab.y) / (ab.x * ab.x + ab.y * ab.y)).clamp(0.0, 1.0) };
                let on = Point::new(a.x + ab.x * t, a.y + ab.y * t);
                let t = t as f64;
                near(&mut edge, spot([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]), on.distance(at));
            }
        }
    }
    (corner, edge)
}

/// The lowest and highest level of the outlines shown.
pub(super) fn body_z(profile: &Profile) -> impl Iterator<Item = f64> + '_ {
    profile.bodies.shown().and_then(|cut| cut.z).into_iter().flat_map(|(lo, hi)| [lo, hi])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::civil::quick_profile::SurfaceCut;
    use crate::modules::civil::quick_profile_bodies::BodyOutline;
    use document::Handle;
    use iced_test::simulator::Simulator;

    const CHROME: crate::ui::dock::Chrome = crate::ui::dock::Chrome { auto_collapse: false, floating: false, title_hovered: false };

    fn section() -> Section {
        Section {
            path: vec![[500_010.0, 6_900_030.0], [500_090.0, 6_900_030.0]],
            length: 80.0,
            surfaces: vec![SurfaceCut { handle: Handle::new(0x10), name: "Design".into(), runs: vec![vec![[0.0, 20.0], [80.0, 20.5]]] }],
            crossings: Vec::new(),
            alignment: None,
            across: None,
        }
    }

    /// A body cut as a rectangle `c0`..`c1` by `z0`..`z1`.
    fn square(label: &str, c0: f64, c1: f64, z0: f64, z1: f64) -> BodyOutline {
        BodyOutline { label: label.into(), rings: vec![Ring { points: vec![[c0, z0], [c1, z0], [c1, z1], [c0, z1]], closed: true }] }
    }

    fn found(bodies: Vec<BodyOutline>) -> BodyCut {
        let zs = bodies.iter().flat_map(|b| &b.rings).flat_map(|r| &r.points).map(|p| p[1]);
        let z = zs.fold(None, |r: Option<(f64, f64)>, z| Some(r.map_or((z, z), |(lo, hi)| (lo.min(z), hi.max(z)))));
        BodyCut { sources: 1, bodies, unread: Vec::new(), z }
    }

    fn ticked(cut: BodyCut) -> QuickProfilePalette {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        p.update(1, QuickProfileMsg::Bodies);
        let job = p.start_bodies(1).unwrap();
        p.update(1, QuickProfileMsg::BodiesCut { profile: job.profile, job: job.job, cut: BodiesDone(Arc::new(cut)) });
        p
    }

    /// The tick box is in the settings, off at first, and ticking it asks
    /// for the cut.
    #[test]
    fn the_ifc_box_is_in_the_settings_and_off_at_first() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        assert!(!p.profile(1).unwrap().bodies.on);
        assert!(p.start_bodies(1).is_none(), "nothing to cut unticked");
        let label = crate::tr!("quick-profile", "ifc-objects");
        {
            let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 700.0), view(&p, 1, 420.0, CHROME));
            assert!(ui.find(label.as_str()).is_err(), "folded away with the settings");
        }
        p.update(1, QuickProfileMsg::Settings);
        let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 700.0), view(&p, 1, 420.0, CHROME));
        ui.click(label.as_str()).unwrap();
        assert!(ui.into_messages().any(|m| matches!(m, Message::QuickProfile(QuickProfileMsg::Bodies))));
        assert!(crate::tr!("quick-profile", "ifc-objects-tip").contains("3D solids"));
    }

    /// With the settings closed, the line says the file is being read, what
    /// was cut, that nothing crosses, and which file was not read.
    #[test]
    fn what_the_bodies_say_is_read_with_the_settings_closed() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section());
        p.update(1, QuickProfileMsg::Bodies);
        let job = p.start_bodies(1).unwrap();
        let shows = |p: &QuickProfilePalette, said: &str| Simulator::with_size(iced::Settings::default(), (420.0, 700.0), view(p, 1, 420.0, CHROME)).find(said).is_ok();
        assert!(!p.settings_open);
        let reading = crate::tr!("quick-profile", "ifc-reading");
        assert_eq!(body_status(p.profile(1).unwrap()).as_deref(), Some(reading.as_str()));
        assert!(shows(&p, &reading));
        let mut cut = found(Vec::new());
        cut.unread = vec!["gone.ifc (missing)".into()];
        p.update(1, QuickProfileMsg::BodiesCut { profile: job.profile, job: job.job, cut: BodiesDone(Arc::new(cut)) });
        let said = body_status(p.profile(1).unwrap()).unwrap();
        assert!(said.starts_with(&crate::tr!("quick-profile", "no-ifc-crossed")), "{said}");
        assert!(said.contains("gone.ifc (missing)"), "{said}");
        assert!(shows(&p, &said));
        let p = ticked(found(vec![square("Pipe 1", 10., 11., 19., 20.), BodyOutline { label: "Slab".into(), rings: vec![Ring { points: vec![[1., 1.], [2., 1.], [2., 2.]], closed: false }] }]));
        let said = body_status(p.profile(1).unwrap()).unwrap();
        assert!(said.contains("Objects cut: 2.") && said.contains(&crate::tr!("quick-profile", "ifc-open")), "{said}");
        assert!(shows(&p, &said));
    }

    /// Each tab keeps its own tick; a new tab starts with the last one used.
    /// Unticking, a closed tab and a new cut stop the one under way.
    #[test]
    fn the_tick_is_kept_per_tab_and_a_cut_is_stopped() {
        let mut p = QuickProfilePalette::default();
        let first = p.open(1, section());
        p.update(1, QuickProfileMsg::Bodies);
        let one = p.start_bodies(1).unwrap();
        let two = p.start_bodies(1).unwrap();
        assert!(one.stop.load(Ordering::Relaxed), "a new cut stops the last");
        // The stopped cut's result is not taken.
        p.update(1, QuickProfileMsg::BodiesCut { profile: one.profile, job: one.job, cut: BodiesDone(Arc::new(found(vec![square("Old", 0., 1., 0., 1.)]))) });
        assert!(matches!(p.profile(1).unwrap().bodies.state, BodyState::Reading));
        let second = p.open(1, section());
        assert!(p.profile(1).unwrap().bodies.on, "the last used");
        p.update(1, QuickProfileMsg::Bodies);
        assert!(!p.profile(1).unwrap().bodies.on);
        p.update(1, QuickProfileMsg::Select(first));
        assert!(p.profile(1).unwrap().bodies.on, "the first tab kept its own");
        assert!(p.needs_bodies());
        p.update(1, QuickProfileMsg::Close(first));
        assert!(two.stop.load(Ordering::Relaxed), "closing the tab stops its cut");
        assert!(!p.needs_bodies(), "no tab needs the files");
        assert_eq!(p.profile(1).unwrap().id, second);
        let p3 = p.open(1, section());
        assert!(!p.profile(1).unwrap().bodies.on, "the last used is now off: {p3}");
    }

    fn texts(marks: &[Mark]) -> Vec<Rectangle> {
        marks
            .iter()
            .filter_map(|m| match m {
                Mark::Text { at, text, size, .. } => {
                    let w = crate::output::profile_print::text_width(text, *size);
                    Some(Rectangle::new(Point::new(at[0] - w / 2.0, at[1] - size / 2.0), iced::Size::new(w, *size)))
                }
                _ => None,
            })
            .collect()
    }

    /// Bodies drawn side by side and on top of each other: each outline is
    /// drawn, and no label covers another.
    #[test]
    fn labels_never_cover_each_other() {
        let p = ticked(found(vec![
            square("Pipe 1", 10., 10.6, 19.0, 19.6),
            square("Pipe 2", 10.2, 10.8, 19.0, 19.6),
            square("Pit 1", 10.1, 10.9, 18.0, 20.0),
            square("Slab 1", 40., 60., 19.7, 20.0),
        ]));
        let profile = p.profile(1).unwrap();
        let size = iced::Size::new(600.0, 300.0);
        let f = profile.frame(size).unwrap();
        let marks = body_marks(profile, &f, size, [0., 0., 0., 1.], 10.0);
        assert_eq!(marks.iter().filter(|m| matches!(m, Mark::Line { .. })).count(), 4);
        let labels = texts(&marks);
        assert!(labels.len() >= 2, "{marks:?}");
        for (k, a) in labels.iter().enumerate() {
            for b in &labels[k + 1..] {
                assert!(!a.intersects(b), "{a:?} {b:?}");
            }
        }
        // A body right under another is labelled below itself, off the other.
        let p = ticked(found(vec![square("Pipe 1", 10., 30., 19.2, 19.3), square("Block", 18., 22., 18.5, 19.2)]));
        let profile = p.profile(1).unwrap();
        let g = profile.frame(size).unwrap();
        let marks = body_marks(profile, &g, size, [0., 0., 0., 1.], 10.0);
        let at = |label: &str| marks.iter().find_map(|m| match m { Mark::Text { at, text, .. } if text == label => Some(at[1]), _ => None }).unwrap();
        assert!(at("Block") > g.point(20., 18.5).y, "below its bottom");
        // The chart's height takes the bodies in.
        assert!(f.elevation(f.bottom) <= 18.0 && f.elevation(TOP) >= 20.0);
    }

    /// A click near a corner takes the corner; near an edge, the point on the
    /// edge; a body is named in the measurement.
    #[test]
    fn measuring_snaps_to_corners_then_edges() {
        let p = ticked(found(vec![square("Pit 1", 30., 40., 18., 20.)]));
        let profile = p.profile(1).unwrap();
        let size = iced::Size::new(600.0, 300.0);
        let f = profile.frame(size).unwrap();
        let corner = f.point(30., 20.);
        let got = snap(profile, &f, Point::new(corner.x + 4.0, corner.y + 3.0), None, false);
        assert_eq!((got.chainage, got.elevation, got.surface), (30., 20., Some(BODY_POINT)));
        let edge = f.point(35., 18.);
        let got = snap(profile, &f, Point::new(edge.x, edge.y - 3.0), None, false);
        assert_eq!(got.surface, Some(BODY_POINT));
        assert!((got.chainage - 35.).abs() < 0.05 && (got.elevation - 18.).abs() < 1e-9, "{got:?}");
        let m = Measure { from: got, to: Spot { chainage: 30., elevation: 20., surface: Some(BODY_POINT) } };
        assert!(measure_text(profile, &m).contains(&crate::tr!("quick-profile", "body-point")));
    }

    /// The page shows the outlines and says what was cut in the legend;
    /// unticked, the page is as it was.
    #[test]
    fn the_page_shows_the_outlines_and_the_legend() {
        let mut p = ticked(found(vec![square("Pit 1", 30., 40., 18., 20.)]));
        let page = print_page(&p, p.profile(1).unwrap(), Paper::A4, "2026-12-25");
        let said = body_status(p.profile(1).unwrap()).unwrap();
        assert!(page.iter().any(|m| matches!(m, Mark::Text { text, .. } if text.contains(&said))));
        assert!(page.iter().any(|m| matches!(m, Mark::Text { text, .. } if text == "Pit 1")));
        let ring = page.iter().filter(|m| matches!(m, Mark::Line { points, .. } if points.len() == 5)).count();
        assert!(ring >= 1, "the outline, closed");
        p.update(1, QuickProfileMsg::Bodies);
        let unticked = print_page(&p, p.profile(1).unwrap(), Paper::A4, "2026-12-25");
        assert!(!unticked.iter().any(|m| matches!(m, Mark::Text { text, .. } if text == "Pit 1")));
    }
}
