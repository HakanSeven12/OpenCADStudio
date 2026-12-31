//! FILLETRAD, CHAMFERA to CHAMFERD, CHAMMODE, TRIMMODE, OFFSETDIST, POLYSIDES
//! and CIRCLERAD: the values FILLET, CHAMFER, OFFSET, POLYGON and CIRCLE start
//! with. Each command changes the same value from its own prompt.

use crate::app::OpenCADStudio;
use crate::entities::prompt_values::{decimal, length};
use crate::modules::draw::defaults;
use crate::modules::draw::modify::offset;

/// One of these variables: how `getvar` reads it, how a typed number sets it
/// (or what it takes instead), and how SETVAR shows the value read.
struct DefaultVar {
    name: &'static str,
    read: fn() -> f64,
    write: fn(f64) -> Result<(), &'static str>,
    show: fn(f64) -> String,
}

const VARS: [DefaultVar; 10] = [
    DefaultVar {
        name: "FILLETRAD",
        read: defaults::get_fillet_radius,
        write: |value| not_negative(value, defaults::set_fillet_radius),
        show: length,
    },
    DefaultVar {
        name: "CHAMFERA",
        read: defaults::get_chamfer_dist1,
        write: |value| not_negative(value, defaults::set_chamfer_dist1),
        show: length,
    },
    DefaultVar {
        name: "CHAMFERB",
        read: defaults::get_chamfer_dist2,
        write: |value| not_negative(value, defaults::set_chamfer_dist2),
        show: length,
    },
    DefaultVar {
        name: "CHAMFERC",
        read: defaults::get_chamfer_length,
        write: |value| not_negative(value, defaults::set_chamfer_length),
        show: length,
    },
    // Read in radians, typed and shown in degrees.
    DefaultVar {
        name: "CHAMFERD",
        read: defaults::get_chamfer_angle,
        write: |value| {
            if !(0.0..180.0).contains(&value) {
                return Err("an angle from 0 up to 180 degrees");
            }
            defaults::set_chamfer_angle(value.to_radians());
            Ok(())
        },
        show: |value| decimal(value.to_degrees()),
    },
    DefaultVar {
        name: "CHAMMODE",
        read: || f64::from(u8::from(defaults::get_chamfer_by_angle())),
        write: |value| on_off(value, defaults::set_chamfer_by_angle),
        show: whole,
    },
    DefaultVar {
        name: "TRIMMODE",
        read: || f64::from(u8::from(defaults::get_fillet_trim())),
        write: |value| on_off(value, defaults::set_fillet_trim),
        show: whole,
    },
    // A negative value means Through.
    DefaultVar {
        name: "OFFSETDIST",
        read: || {
            if offset::through_mode() {
                -1.0
            } else {
                defaults::get_offset_dist()
            }
        },
        write: |value| {
            if value == 0.0 {
                return Err("a distance larger than zero, or a negative number for Through");
            }
            offset::set_through_mode(value < 0.0);
            if value > 0.0 {
                defaults::set_offset_dist(value);
            }
            Ok(())
        },
        show: |value| {
            if value < 0.0 {
                "-1".to_string()
            } else {
                length(value)
            }
        },
    },
    DefaultVar {
        name: "POLYSIDES",
        read: defaults::get_polygon_sides,
        write: |value| {
            if !(3.0..=1024.0).contains(&value) || value.fract() != 0.0 {
                return Err("a whole number from 3 to 1024");
            }
            defaults::set_polygon_sides(value);
            Ok(())
        },
        show: whole,
    },
    DefaultVar {
        name: "CIRCLERAD",
        read: defaults::get_circle_radius,
        write: |value| {
            if value > 0.0 {
                defaults::set_circle_radius(value);
                Ok(())
            } else {
                Err("a number larger than zero")
            }
        },
        show: length,
    },
];

pub(crate) const NAMES: [&str; VARS.len()] = {
    let mut names = [""; VARS.len()];
    let mut k = 0;
    while k < names.len() {
        names[k] = VARS[k].name;
        k += 1;
    }
    names
};

fn not_negative(value: f64, set: fn(f64)) -> Result<(), &'static str> {
    if value >= 0.0 {
        set(value);
        Ok(())
    } else {
        Err("a number that is zero or larger")
    }
}

fn on_off(value: f64, set: fn(bool)) -> Result<(), &'static str> {
    if value == 0.0 || value == 1.0 {
        set(value == 1.0);
        Ok(())
    } else {
        Err("0 or 1")
    }
}

fn whole(value: f64) -> String {
    format!("{value:.0}")
}

fn variable(name: &str) -> Option<DefaultVar> {
    VARS.into_iter().find(|variable| variable.name == name)
}

/// The value of `name` as `getvar` reads it: CHAMFERD is in radians, a
/// negative OFFSETDIST means Through.
pub(crate) fn read(name: &str) -> Option<f64> {
    variable(name).map(|variable| (variable.read)())
}

impl OpenCADStudio {
    /// SETVAR of one of [`NAMES`].
    pub(crate) fn command_default_setvar(&mut self, name: &str, value: Option<&str>) {
        let Some(variable) = variable(name) else {
            return;
        };
        let shown = || (variable.show)((variable.read)());
        let Some(value) = value else {
            let current = shown();
            self.command_line
                .push_output(crate::tf!("Enter new value for {name} <{current}>:").as_ref());
            self.pending.pending_setvar = Some(name.to_string());
            return;
        };
        let number = value
            .trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite());
        let result = match number {
            Some(number) => (variable.write)(number),
            None => Err("a number"),
        };
        match result {
            Ok(()) => self
                .command_line
                .push_output(&format!("{name} = {}", shown())),
            Err(needs) => self
                .command_line
                .push_rejection(&format!("SETVAR: {name} needs {needs}.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(app: &mut OpenCADStudio, line: &str) -> serde_json::Value {
        let request = serde_json::json!({ "op": "run", "cmd": line }).to_string();
        app.automation_op(&request)
    }

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app
    }

    #[test]
    fn every_variable_takes_a_value_and_reads_it_back() {
        let mut app = app();
        for (name, typed, stored) in [
            ("FILLETRAD", "5", 5.0),
            ("CHAMFERA", "2", 2.0),
            ("CHAMFERB", "3", 3.0),
            ("CHAMFERC", "4", 4.0),
            ("CHAMFERD", "30", 30f64.to_radians()),
            ("CHAMMODE", "1", 1.0),
            ("TRIMMODE", "0", 0.0),
            ("OFFSETDIST", "7.5", 7.5),
            ("OFFSETDIST", "-1", -1.0),
            ("POLYSIDES", "8", 8.0),
            ("CIRCLERAD", "12", 12.0),
        ] {
            let reply = run(&mut app, &format!("SETVAR {name} {typed}"));
            assert_eq!(reply["ok"], true, "{name}: {reply}");
            let value = read(name).unwrap();
            assert!((value - stored).abs() < 1e-9, "{name} = {value}");
            let read = crate::app::quick_calc::sysvars(&app.tabs[app.active_tab]);
            match (read.0)(&name.to_ascii_lowercase()) {
                Some(crate::calc::SysVar::Number(n)) => {
                    assert!((n - stored).abs() < 1e-9, "getvar {name} = {n}")
                }
                _ => panic!("getvar does not know {name}"),
            }
        }
    }

    #[test]
    fn a_variable_typed_as_a_command_sets_its_value() {
        let mut app = app();
        let reply = run(&mut app, "FILLETRAD 6");
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(read("FILLETRAD"), Some(6.0));
    }

    #[test]
    fn a_value_the_command_cannot_use_is_refused_and_changes_nothing() {
        let mut app = app();
        for (name, typed) in [
            ("FILLETRAD", "-1"),
            ("CHAMFERA", "abc"),
            ("CHAMFERD", "200"),
            ("TRIMMODE", "2"),
            ("OFFSETDIST", "0"),
            ("POLYSIDES", "2"),
            ("CIRCLERAD", "0"),
        ] {
            let before = read(name);
            let reply = run(&mut app, &format!("SETVAR {name} {typed}"));
            assert_eq!(reply["ok"], false, "{name} {typed}: {reply}");
            assert_eq!(read(name), before, "{name}");
        }
    }

    #[test]
    fn fillet_uses_the_radius_and_trim_mode_set_before_it() {
        use crate::command::StepInput;
        use document::EntityType;
        let mut app = app();
        run(&mut app, "LINE 0,0 100,0");
        run(&mut app, "LINE 0,0 0,100");
        run(&mut app, "SETVAR FILLETRAD 10");
        run(&mut app, "SETVAR TRIMMODE 0");
        let i = app.active_tab;
        let lines: Vec<_> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter(|e| matches!(e, EntityType::Line(_)))
            .map(|e| e.common().handle)
            .collect();
        let task = app.dispatch_command("FILLET");
        app.drive_headless_task(task).unwrap();
        for (handle, point) in lines.into_iter().zip([
            glam::DVec3::new(50.0, 0.0, 0.0),
            glam::DVec3::new(0.0, 50.0, 0.0),
        ]) {
            let task = app.feed_command(StepInput::EntityPick(handle, point));
            app.drive_headless_task(task).unwrap();
        }
        let document = &app.tabs[i].scene.session.document;
        let radii: Vec<f64> = document
            .entities()
            .filter_map(|e| match e {
                EntityType::Arc(arc) => Some(arc.radius),
                _ => None,
            })
            .collect();
        assert_eq!(radii, [10.0]);
        let from_corner = document
            .entities()
            .filter(|e| match e {
                EntityType::Line(line) => line.start.x.abs() + line.start.y.abs() < 1e-9,
                _ => false,
            })
            .count();
        assert_eq!(from_corner, 2, "No trim leaves the lines whole");
    }
}
