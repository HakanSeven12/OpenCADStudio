//! GROUPDISPLAYMODE, a profile setting: how a group picked whole shows
//! its grips — 0 each member's own, 1 one grip at the centre of the group's
//! extents, 2 that grip and a box round the extents.

use crate::app::OpenCADStudio;

impl OpenCADStudio {
    /// GROUPDISPLAYMODE; the ribbon shows whether the box is on.
    pub(crate) fn set_group_display_mode(&mut self, mode: i16) {
        self.prefs.group_display_mode = mode;
        self.ribbon.group_box = mode == 2;
    }

    /// `GROUPDISPLAYMODE [value]`: a value outside 0–2 is refused and
    /// asked for again. Grips already shown keep their look until the
    /// selection is next made, as in the reference.
    pub(crate) fn group_display_setvar(&mut self, value: Option<&str>) {
        let ask = |app: &mut Self| {
            app.command_line
                .push_output(&crate::ui::command_line::value_prompt(
                    "GROUPDISPLAYMODE",
                    &app.prefs.group_display_mode,
                ));
            app.pending.pending_setvar = Some("GROUPDISPLAYMODE".to_string());
        };
        let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            ask(self);
            return;
        };
        // The ribbon's button: the box on, or the centre grip by itself. A
        // picked group shows it at once.
        if value.eq_ignore_ascii_case("TOGGLE") {
            let mode = if self.prefs.group_display_mode == 2 {
                1
            } else {
                2
            };
            self.set_group_display_mode(mode);
            self.save_config();
            self.refresh_selected_grips();
            return;
        }
        match value.parse::<i16>() {
            Ok(mode @ 0..=2) => {
                if mode != self.prefs.group_display_mode {
                    self.set_group_display_mode(mode);
                    self.save_config();
                }
            }
            _ => {
                self.command_line
                    .push_rejection(crate::t!("Requires an integer between 0 and 2.").as_ref());
                ask(self);
            }
        }
    }
}

impl OpenCADStudio {
    /// `MATCHMODE [value]`: the properties MATCHPROP transfers, a profile
    /// value. Any whole number from 0 is kept as given; anything else is
    /// refused and asked for again.
    pub(crate) fn match_mode_setvar(&mut self, value: Option<&str>) {
        use crate::entities::match_props::{match_mode, set_match_mode};
        let ask = |app: &mut Self| {
            let (name, current) = ("MATCHMODE", match_mode());
            app.command_line
                .push_output(&crate::tf!("Enter new value for {name} <{current}>:"));
            app.pending.pending_setvar = Some("MATCHMODE".to_string());
        };
        let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            ask(self);
            return;
        };
        // A larger whole number keeps its low 32 bits, as the reference does
        // (4294967296 → 0, 99999999999 → 1215752191).
        let wrapped = value
            .parse::<u128>()
            .ok()
            .map(|v| (v % (1u128 << 32)) as u32);
        match wrapped.ok_or(()) {
            Ok(mode) => {
                if mode != match_mode() {
                    self.prefs.match_mode = mode;
                    set_match_mode(mode);
                    self.save_config();
                }
            }
            Err(_) => {
                self.command_line
                    .push_rejection(crate::t!("Requires an integer value.").as_ref());
                ask(self);
            }
        }
    }

    /// `MEASUREMODE [value]`, a profile setting: 1 starts MEASUREGEOM in
    /// quick measure (its Mode answer). Anything but 0 or 1 is refused and
    /// asked for again.
    pub(crate) fn measure_mode_setvar(&mut self, value: Option<&str>) {
        use crate::modules::draw::inquiry::measuregeom::{quick_default, set_quick_default};
        let ask = |app: &mut Self| {
            let (name, current) = ("MEASUREMODE", u8::from(quick_default()));
            app.command_line
                .push_output(&crate::tf!("Enter new value for {name} <{current}>:"));
            app.pending.pending_setvar = Some("MEASUREMODE".to_string());
        };
        let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            ask(self);
            return;
        };
        match value {
            "0" | "1" => {
                let quick = value == "1";
                if quick != quick_default() {
                    set_quick_default(quick);
                    self.prefs.measuregeom_quick = quick;
                    self.save_config();
                }
            }
            _ => {
                self.command_line
                    .push_rejection(crate::t!("Requires 0 or 1 only.").as_ref());
                ask(self);
            }
        }
    }

    /// `OFFSETGAPTYPE [value]`, a profile setting: 0 extends, 1 fillets and
    /// 2 chamfers the corners of a polyline offset outward. A value outside
    /// 0–2 is refused and asked for again.
    pub(crate) fn offset_gap_setvar(&mut self, value: Option<&str>) {
        use crate::modules::draw::modify::offset::{gap_type, set_gap_type};
        let ask = |app: &mut Self| {
            let (name, current) = ("OFFSETGAPTYPE", gap_type());
            app.command_line
                .push_output(&crate::tf!("Enter new value for {name} <{current}>:"));
            app.pending.pending_setvar = Some("OFFSETGAPTYPE".to_string());
        };
        let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            ask(self);
            return;
        };
        match value.parse::<u8>() {
            Ok(gap @ 0..=2) => {
                if gap != gap_type() {
                    self.prefs.offset_gap_type = gap;
                    set_gap_type(gap);
                    self.save_config();
                }
            }
            _ => {
                self.command_line
                    .push_rejection(crate::t!("Requires an integer between 0 and 2.").as_ref());
                ask(self);
            }
        }
    }
}
