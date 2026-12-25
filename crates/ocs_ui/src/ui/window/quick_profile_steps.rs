//! Quick Profile across an alignment: the previous and next buttons with the
//! chainage between them (in sight with the settings closed), the interval
//! and the two widths in the settings, and a new step keeping the chart's
//! scale. The section itself is cut by the host
//! (`quick_profile_steps::across`): only it can read the drawing.

use super::{msg, Place, Profile, QuickProfileMsg, QuickProfilePalette};
use crate::modules::civil::quick_profile::Section;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use iced::widget::{row, text, text_input};
use iced::{Element, Fill};

/// The interval and the widths last used, as typed: a new cross section
/// starts with them (they belong to the job, so they are kept).
#[derive(Debug, Clone, PartialEq)]
pub struct Steps {
    pub interval: String,
    pub left: String,
    pub right: String,
}

impl Default for Steps {
    fn default() -> Self {
        Self { interval: "10".into(), left: "10".into(), right: "10".into() }
    }
}

/// A typed length more than zero (a width may be zero).
fn length(text: &str, zero: bool) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite() && (*v > 0.0 || zero && *v == 0.0))
}

impl Steps {
    /// At least a centimetre: a mistyped tiny interval would list millions
    /// of steps along a long alignment.
    pub fn interval(&self) -> Option<f64> {
        length(&self.interval, false).map(|v| v.max(0.01))
    }

    /// Left and right widths; none unless both read and they are not both 0.
    pub fn widths(&self) -> Option<(f64, f64)> {
        let (l, r) = (length(&self.left, true)?, length(&self.right, true)?);
        (l + r > 0.0).then_some((l, r))
    }
}

/// How far an offset is from the section's own chainage: its left width
/// across an alignment, 0 along a line.
pub fn shift(section: &Section) -> f64 {
    section.across.as_ref().map_or(0.0, |a| a.left)
}

/// The word for the chart's axis: offset across an alignment, chainage along
/// a line.
pub fn axis_word(section: &Section) -> String {
    if section.across.is_some() { crate::tr!("quick-profile", "offset") } else { crate::tr!("quick-profile", "chainage") }
}

/// A station as the prompts write it: `1+040.00`.
pub fn station_text(station: f64) -> String {
    crate::modules::civil::grading_tools::station_text(station, "m").trim_end_matches('m').to_string()
}

/// A typed station: `1040`, `1+040` or `1+040.00`.
pub fn read_station(text: &str) -> Option<f64> {
    crate::modules::civil::grading_tools::read_station(text, "m")
}

/// What a printed page says of where a cross section stands: the
/// alignment and the chainage, and at a kink which way it is square.
/// Nothing for a section along a line.
pub fn page_where(section: &Section) -> String {
    let Some(a) = section.across.as_ref() else { return String::new() };
    let mut said = format!("    {}", crate::tr!("quick-profile", "across-at", name = a.name.clone(), station = station_text(a.station)));
    if a.kink {
        said += &format!("  {}", crate::tr!("quick-profile", "kink"));
    }
    // The page draws text as it is: no direction marks round the names.
    said.replace(['\u{2068}', '\u{2069}'], "")
}

/// The row under the tools across an alignment: previous, the chainage (to
/// type), next, and the alignment's name.
pub fn steps_row<'a>(profile: &'a Profile) -> Option<Element<'a, Message>> {
    let a = profile.section.across.as_ref()?;
    let shown = profile.typed.clone().unwrap_or_else(|| station_text(a.station));
    let back = kit::tooltip(kit::text_button("◀", Some(msg(QuickProfileMsg::Step(false))), false), crate::tr!("quick-profile", "previous-step"), kit::TipPosition::Bottom);
    let ahead = kit::tooltip(kit::text_button("▶", Some(msg(QuickProfileMsg::Step(true))), false), crate::tr!("quick-profile", "next-step"), kit::TipPosition::Bottom);
    let field = text_input("", &shown).on_input(|v| msg(QuickProfileMsg::StationTyped(v))).on_submit(msg(QuickProfileMsg::StationGo)).padding([2, 6]).size(12).width(96);
    let field = kit::tooltip(field, crate::tr!("quick-profile", "station-tip"), kit::TipPosition::Bottom);
    Some(row![back, field, ahead, text(a.name.clone()).size(12).width(Fill)].spacing(km::TOOL_GAP).align_y(iced::Center).into())
}

/// The interval and the two widths, in the settings, across an alignment.
pub fn steps_settings<'a>(palette: &'a QuickProfilePalette, field: impl Fn(String, &'a str, fn(String) -> QuickProfileMsg) -> iced::widget::Row<'a, Message>) -> Vec<Element<'a, Message>> {
    vec![
        field(crate::tr!("quick-profile", "interval"), &palette.steps.interval, QuickProfileMsg::Interval).into(),
        field(crate::tr!("quick-profile", "left-width"), &palette.steps.left, QuickProfileMsg::LeftWidth).into(),
        field(crate::tr!("quick-profile", "right-width"), &palette.steps.right, QuickProfileMsg::RightWidth).into(),
    ]
}

impl QuickProfilePalette {
    /// Puts `section`, the next step across the same alignment, in place of
    /// the one in front in drawing tab `tab`. Everything about how it is
    /// looked at stays; the scale stays too, the middle moving to the new
    /// section's levels, so the picture does not jump. What was measured
    /// was on the old section and goes.
    pub fn step_to(&mut self, tab: u64, section: Section) {
        let Some(p) = self.profile_mut(tab) else { return };
        let before = p.chart_size.and_then(|size| Some((p.frame(size)?, size)));
        p.section = section;
        p.typed = None;
        p.cursor = None;
        p.first = None;
        p.measures.clear();
        let Some((f, size)) = before else { return };
        let Some((z_lo, z_hi)) = super::z_range(p) else { return };
        let (w, _) = super::plot_size(size);
        p.view.place = Some(Place { chainage: f.c0 + w / 2.0 / f.scale, elevation: (z_lo + z_hi) / 2.0, scale: f.scale });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::civil::quick_profile::SurfaceCut;
    use crate::modules::civil::quick_profile_steps::Across;
    use document::Handle;

    fn section(chainage: f64, z: f64) -> Section {
        Section {
            path: vec![[500_000.0, 6_900_000.0], [500_000.0, 6_900_020.0]],
            length: 20.0,
            surfaces: vec![SurfaceCut { handle: Handle::new(0x10), name: "Ground".into(), runs: vec![vec![[0.0, z], [10.0, z + 0.5], [20.0, z]]] }],
            crossings: Vec::new(),
            alignment: None,
            across: Some(Across { alignment: Handle::new(0x20), name: "AL-1".into(), chainage, station: chainage, left: 10.0, right: 10.0, kink: false }),
        }
    }

    #[test]
    fn widths_and_interval_read_as_typed() {
        let mut s = Steps::default();
        assert_eq!((s.interval(), s.widths()), (Some(10.0), Some((10.0, 10.0))));
        s.left = "0".into();
        assert_eq!(s.widths(), Some((0.0, 10.0)));
        s.right = "0".into();
        assert_eq!(s.widths(), None, "not both nothing");
        s.interval = "-5".into();
        assert_eq!(s.interval(), None);
        s.interval = "0.0000001".into();
        assert_eq!(s.interval(), Some(0.01));
    }

    #[test]
    fn a_station_reads_in_thousands() {
        assert_eq!(station_text(1040.0), "1+040.00");
        assert_eq!(station_text(5.25), "0+005.25");
        assert_eq!((read_station("1+040"), read_station("1040.5"), read_station("x")), (Some(1040.0), Some(1040.5), None));
    }

    #[test]
    fn a_step_keeps_the_scale_and_follows_the_levels() {
        let mut p = QuickProfilePalette::default();
        p.open(1, section(100.0, 20.0));
        let size = iced::Size::new(400.0, 300.0);
        p.update(1, QuickProfileMsg::ChartSize(size));
        p.update(1, QuickProfileMsg::Exaggeration("2".into()));
        let before = p.profile(1).unwrap().frame(size).unwrap();
        p.update(1, QuickProfileMsg::Cursor(Some(4.0)));
        p.step_to(1, section(110.0, 23.0));
        let profile = p.profile(1).unwrap();
        let after = profile.frame(size).unwrap();
        assert!((after.scale - before.scale).abs() < 1e-9, "the scale stays");
        assert_eq!(profile.view.exaggeration, "2");
        assert!((after.elevation(150.0 + 5.0) - before.elevation(150.0 + 5.0) - 3.0).abs() < 0.05, "it follows the levels up 3");
        assert_eq!((profile.cursor, profile.section.across.as_ref().unwrap().chainage), (None, 110.0));
    }

    #[test]
    fn the_axis_speaks_of_offset_across_an_alignment() {
        let s = section(100.0, 20.0);
        assert_eq!((shift(&s), axis_word(&s)), (10.0, "Offset".to_string()));
        let mut along = s.clone();
        along.across = None;
        assert_eq!((shift(&along), axis_word(&along)), (0.0, "Ch".to_string()));
    }

    const CHROME: crate::ui::dock::Chrome = crate::ui::dock::Chrome { auto_collapse: false, floating: false, title_hovered: false };

    /// The steps and the chainage are in sight with the settings closed, at
    /// the pallet's normal width, and the buttons step both ways.
    #[test]
    fn the_steps_are_in_sight_with_the_settings_closed() {
        use iced_test::simulator::Simulator;
        let mut p = QuickProfilePalette::default();
        p.open(1, section(1040.0, 20.0));
        assert!(!p.settings_open);
        for width in [420.0, 340.0] {
            let mut ui = Simulator::with_size(iced::Settings::default(), (width, 700.0), super::super::view(&p, 1, width, CHROME));
            assert!(ui.find("1+040.00").is_ok(), "the chainage at {width}");
            assert!(ui.find("AL-1").is_ok());
            ui.click("▶").unwrap();
            ui.click("◀").unwrap();
            let said: Vec<Message> = ui.into_messages().collect();
            assert!(said.iter().any(|m| matches!(m, Message::QuickProfile(QuickProfileMsg::Step(true)))), "next at {width}");
            assert!(said.iter().any(|m| matches!(m, Message::QuickProfile(QuickProfileMsg::Step(false)))), "previous at {width}");
        }
        // Along a line there are none.
        let mut along = section(0.0, 20.0);
        along.across = None;
        p.open(1, along);
        let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 700.0), super::super::view(&p, 1, 420.0, CHROME));
        assert!(ui.find("▶").is_err());
    }

    /// The interval and widths are in the settings across an alignment, and
    /// what is typed is kept for the next cross section.
    #[test]
    fn the_interval_and_widths_are_set_in_the_settings_and_kept() {
        use iced_test::simulator::Simulator;
        let mut p = QuickProfilePalette::default();
        p.open(1, section(100.0, 20.0));
        p.update(1, QuickProfileMsg::Settings);
        {
            let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 900.0), super::super::view(&p, 1, 420.0, CHROME));
            for word in [crate::tr!("quick-profile", "interval"), crate::tr!("quick-profile", "left-width"), crate::tr!("quick-profile", "right-width")] {
                assert!(ui.find(word.as_str()).is_ok(), "{word}");
            }
        }
        p.update(1, QuickProfileMsg::Interval("20".into()));
        p.update(1, QuickProfileMsg::LeftWidth("7.5".into()));
        p.open(1, section(120.0, 20.0));
        assert_eq!((p.steps.interval(), p.steps.widths()), (Some(20.0), Some((7.5, 10.0))));
    }

    /// Keep makes profiles along an alignment: across one it is greyed, and
    /// says why.
    #[test]
    fn keep_is_greyed_across_an_alignment_and_says_why() {
        use iced_test::simulator::Simulator;
        let mut p = QuickProfilePalette::default();
        p.open(1, section(100.0, 20.0));
        let keep = crate::tr!("quick-profile", "keep-section");
        let mut ui = Simulator::with_size(iced::Settings::default(), (420.0, 700.0), super::super::view(&p, 1, 420.0, CHROME));
        let _ = ui.click(keep.as_str());
        assert!(!ui.into_messages().any(|m| matches!(m, Message::QuickProfile(QuickProfileMsg::Keep))), "greyed");
        assert!(!crate::tr!("quick-profile", "keep-across-tip").is_empty());
        // The page names the alignment and the chainage.
        let said = page_where(&p.profile(1).unwrap().section);
        assert!(said.contains("AL-1 at 0+100.00"), "{said:?}");
    }

}
