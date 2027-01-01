//! EXTENDGRADE's command line: what its panel writes and a script types.
//!
//! `EXTENDGRADE START "<string>" [ALIGNMENT "<name>"] [REVERSE YES]
//! (GRADE <%> | GRADEFROM "<string>" GRADETO "<string>")
//! (DISTANCE <d> | TARGET "<string>" [PAST <d>] | FACE1 "<string>" FACE2
//! "<string>" PAST <d> | GROUND "<surface>" REACH <d>) [SIDE
//! LEFT|RIGHT|BOTH] [SQUARE ALIGNMENT|START] [FROM <ch>] [TO <ch>]
//! [SPACING <d>] [GAP <d>] [CHECK <d>] [MOST <n>] [LONGEST <times>] [NAME "<name>"]
//! [LEFTNAME "<name>"] [RIGHTNAME "<name>"] [LAYER "<layer>"] [STRIP YES]
//! [BATTER "<surface>" CUT <1 in X> FILL <1 in X> BATTERREACH <d>] [FILE "<table.csv>"]
//! [REPORT YES]`
//!
//! The start string is a feature line's or survey figure's name, or the
//! handle of a 3D polyline or a polyline with levels. Without ALIGNMENT
//! the start string is the baseline: chainage 0 at its start, left and
//! right seen along it (REVERSE YES turns it round); LONGEST is how far an
//! outside corner of it may reach straight out, in times the distance out,
//! before it is cut off square. Distances are in
//! drawing units; there are no built-in distances or slopes: what is not
//! typed is not used. REPORT YES works it out and says what it would make,
//! and draws nothing.

use super::conform::{number, plain, quoted, words};

pub const NAME: &str = "EXTENDGRADE";

/// Which side of the start string to work on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Both,
}

impl Side {
    pub fn word(self) -> &'static str {
        match self {
            Side::Left => "LEFT",
            Side::Right => "RIGHT",
            Side::Both => "BOTH",
        }
    }
}

/// The way out: square to the alignment or to the start string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Square {
    Alignment,
    Start,
}

impl Square {
    pub fn word(self) -> &'static str {
        match self {
            Square::Alignment => "ALIGNMENT",
            Square::Start => "START",
        }
    }
}

/// How far to go.
#[derive(Clone, Debug, PartialEq)]
pub enum Goal {
    /// A distance, measured level.
    Distance(f64),
    /// To a string.
    ToString(String),
    /// Past a string by a distance.
    PastString(String, f64),
    /// Past the face of two strings by a distance.
    PastFace(String, String, f64),
    /// To a surface, no further than a distance.
    Ground(String, f64),
}

/// Where the grade comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum GradeFrom {
    Percent(f64),
    Between(String, String),
}

/// What an EXTENDGRADE line asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub start: Option<String>,
    pub alignment: Option<String>,
    /// Without an alignment: run along the start string the other way.
    pub reverse: bool,
    /// Percent; down is negative.
    pub grade: Option<f64>,
    pub grade_from: Option<String>,
    pub grade_to: Option<String>,
    pub distance: Option<f64>,
    pub target: Option<String>,
    pub past: Option<f64>,
    pub face1: Option<String>,
    pub face2: Option<String>,
    /// The surface the grade runs to.
    pub ground: Option<String>,
    /// The furthest distance to the ground.
    pub reach: Option<f64>,
    pub side: Option<Side>,
    pub square: Option<Square>,
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub spacing: Option<f64>,
    /// No two chainages closer together than this.
    pub gap: Option<f64>,
    /// The checking step between two chainages.
    pub check: Option<f64>,
    /// The most chainages the job may have.
    pub most: Option<usize>,
    /// Without an alignment: how far an outside corner may reach, in
    /// times the distance out (1 or more); none is no limit.
    pub longest: Option<f64>,
    /// The name of the new string (one side), or of both with L and R.
    pub name: Option<String>,
    pub left_name: Option<String>,
    pub right_name: Option<String>,
    pub layer: Option<String>,
    pub strip: bool,
    /// The surface the batter runs to.
    pub batter: Option<String>,
    /// Cut and fill slopes, 1 in X.
    pub cut: Option<f64>,
    pub fill: Option<f64>,
    /// How far out in plan the batter is followed.
    pub batter_reach: Option<f64>,
    pub file: Option<String>,
    pub report_only: bool,
}

fn yes(key: &str, value: &str) -> Result<bool, String> {
    match value.to_ascii_uppercase().as_str() {
        "YES" | "Y" | "ON" | "1" => Ok(true),
        "NO" | "N" | "OFF" | "0" => Ok(false),
        _ => Err(format!("{key} is YES or NO, not \"{value}\".")),
    }
}

/// Reads an EXTENDGRADE line (its first word the command).
pub fn parse(command_text: &str) -> Result<Request, String> {
    let words = words(command_text)?;
    let mut r = Request::default();
    let mut rest = words.into_iter().skip(1);
    while let Some(keyword) = rest.next() {
        let key = keyword.to_ascii_uppercase();
        let Some(value) = rest.next() else {
            return Err(format!("{key} needs a value."));
        };
        let positive = |key: &str, value: &str| -> Result<f64, String> {
            let v = number(key, value)?;
            if v < 0.0 {
                return Err(format!("{key} is 0 or more."));
            }
            Ok(v)
        };
        let above = |key: &str, value: &str| -> Result<f64, String> {
            let v = number(key, value)?;
            if v <= 0.0 {
                return Err(format!("{key} is more than 0."));
            }
            Ok(v)
        };
        match key.as_str() {
            "START" => r.start = Some(value),
            "ALIGNMENT" => r.alignment = Some(value),
            "REVERSE" => r.reverse = yes(&key, &value)?,
            "GRADE" => r.grade = Some(number(&key, &value)?),
            "GRADEFROM" => r.grade_from = Some(value),
            "GRADETO" => r.grade_to = Some(value),
            "DISTANCE" => r.distance = Some(positive(&key, &value)?),
            "TARGET" => r.target = Some(value),
            "PAST" => r.past = Some(positive(&key, &value)?),
            "FACE1" => r.face1 = Some(value),
            "FACE2" => r.face2 = Some(value),
            "GROUND" => r.ground = Some(value),
            "REACH" => r.reach = Some(above(&key, &value)?),
            "SIDE" => {
                r.side = Some(match value.to_ascii_uppercase().as_str() {
                    "LEFT" | "L" => Side::Left,
                    "RIGHT" | "R" => Side::Right,
                    "BOTH" | "B" => Side::Both,
                    _ => return Err(format!("SIDE is LEFT, RIGHT or BOTH, not \"{value}\".")),
                })
            }
            "SQUARE" => {
                r.square = Some(match value.to_ascii_uppercase().as_str() {
                    "ALIGNMENT" | "A" => Square::Alignment,
                    "START" | "S" => Square::Start,
                    _ => return Err(format!("SQUARE is ALIGNMENT or START, not \"{value}\".")),
                })
            }
            "FROM" => r.from = Some(number(&key, &value)?),
            "TO" => r.to = Some(number(&key, &value)?),
            "SPACING" => r.spacing = Some(above(&key, &value)?),
            "GAP" => r.gap = Some(positive(&key, &value)?),
            "CHECK" => r.check = Some(above(&key, &value)?),
            "MOST" => {
                let v = above(&key, &value)?;
                if v.fract() != 0.0 {
                    return Err(format!("{key} is a whole number."));
                }
                r.most = Some(v as usize);
            }
            "LONGEST" => {
                let v = number(&key, &value)?;
                if v < 1.0 || v.is_nan() {
                    return Err(format!("{key} is 1 or more: times the distance out."));
                }
                r.longest = Some(v);
            }
            "NAME" => r.name = Some(value),
            "LEFTNAME" => r.left_name = Some(value),
            "RIGHTNAME" => r.right_name = Some(value),
            "LAYER" => r.layer = Some(value),
            "STRIP" => r.strip = yes(&key, &value)?,
            "BATTER" => r.batter = Some(value),
            "CUT" => r.cut = Some(above(&key, &value)?),
            "FILL" => r.fill = Some(above(&key, &value)?),
            "BATTERREACH" => r.batter_reach = Some(above(&key, &value)?),
            "FILE" => r.file = Some(value),
            "REPORT" => r.report_only = yes(&key, &value)?,
            _ => {
                return Err(format!(
                    "Unknown option \"{keyword}\": START, ALIGNMENT, REVERSE, GRADE, GRADEFROM, GRADETO, DISTANCE, TARGET, PAST, FACE1, FACE2, GROUND, REACH, SIDE, SQUARE, FROM, TO, SPACING, GAP, CHECK, MOST, LONGEST, NAME, LEFTNAME, RIGHTNAME, LAYER, STRIP, BATTER, CUT, FILL, BATTERREACH, FILE or REPORT."
                ))
            }
        }
    }
    if let (Some(a), Some(b)) = (r.from, r.to) {
        if b < a {
            return Err("TO is a chainage after FROM.".to_string());
        }
    }
    Ok(r)
}

impl Request {
    /// Where the grade comes from: a typed percent or two strings.
    pub fn grade_source(&self) -> Result<GradeFrom, String> {
        match (self.grade, &self.grade_from, &self.grade_to) {
            (Some(g), None, None) => Ok(GradeFrom::Percent(g)),
            (None, Some(a), Some(b)) => Ok(GradeFrom::Between(a.clone(), b.clone())),
            (None, None, None) => Err("give the grade: GRADE <%>, or GRADEFROM \"<string>\" GRADETO \"<string>\".".into()),
            (Some(_), _, _) => Err("give GRADE or GRADEFROM and GRADETO, not both.".into()),
            _ => Err("the grade between two strings needs both GRADEFROM and GRADETO.".into()),
        }
    }

    /// How far to go: exactly one of the targets.
    pub fn goal(&self) -> Result<Goal, String> {
        let face = self.face1.is_some() || self.face2.is_some();
        let given = [self.distance.is_some(), self.target.is_some(), face, self.ground.is_some()].iter().filter(|b| **b).count();
        if given == 0 {
            return Err("say how far to go: DISTANCE, TARGET (and PAST), FACE1 and FACE2 with PAST, or GROUND with REACH.".into());
        }
        if given > 1 {
            return Err("give one of DISTANCE, TARGET, FACE1/FACE2 or GROUND.".into());
        }
        if self.past.is_some() && (self.distance.is_some() || self.ground.is_some()) {
            return Err("PAST goes with TARGET or with FACE1 and FACE2.".into());
        }
        if self.reach.is_some() && self.ground.is_none() {
            return Err("REACH goes with GROUND.".into());
        }
        if let Some(d) = self.distance {
            return Ok(Goal::Distance(d));
        }
        if let Some(t) = &self.target {
            return Ok(match self.past {
                Some(p) => Goal::PastString(t.clone(), p),
                None => Goal::ToString(t.clone()),
            });
        }
        if face {
            let (Some(a), Some(b)) = (&self.face1, &self.face2) else {
                return Err("the face needs both FACE1 and FACE2.".into());
            };
            let Some(p) = self.past else {
                return Err("give the distance past the face (PAST <d>; 0 for the face itself).".into());
            };
            return Ok(Goal::PastFace(a.clone(), b.clone(), p));
        }
        let Some(reach) = self.reach else {
            return Err("give the furthest distance to the ground (REACH <d>).".into());
        };
        Ok(Goal::Ground(self.ground.clone().unwrap_or_default(), reach))
    }

    /// The side asked for; one side is needed for one name.
    pub fn side(&self) -> Side {
        self.side.unwrap_or(Side::Right)
    }

    /// The names of the new strings on the left and the right.
    pub fn names(&self, start: &str) -> (String, String) {
        let base = self.name.clone().unwrap_or_else(|| format!("{start} EXT"));
        let one = self.side() != Side::Both && self.name.is_some();
        let left = self.left_name.clone().unwrap_or_else(|| if one { base.clone() } else { format!("{base} L") });
        let right = self.right_name.clone().unwrap_or_else(|| if one { base.clone() } else { format!("{base} R") });
        (left, right)
    }

    /// The batter's surface, cut and fill slopes (1 in X) and how far out
    /// it is followed, when a batter is asked for.
    pub fn batter_slopes(&self) -> Result<Option<(String, f64, f64, f64)>, String> {
        match (&self.batter, self.cut, self.fill, self.batter_reach) {
            (None, None, None, None) => Ok(None),
            (Some(s), Some(c), Some(f), Some(d)) => Ok(Some((s.clone(), c, f, d))),
            (None, _, _, _) => Err("CUT, FILL and BATTERREACH go with BATTER \"<surface>\".".into()),
            (_, Some(_), Some(_), None) => Err("give how far out the batter is followed: BATTERREACH <d>.".into()),
            _ => Err("the batter needs its cut and fill slopes: CUT <1 in X> FILL <1 in X>.".into()),
        }
    }
}

/// The EXTENDGRADE line that asks for `r`.
pub fn command_line(r: &Request) -> String {
    let mut line = NAME.to_string();
    let mut push = |key: &str, value: String| {
        line.push(' ');
        line.push_str(key);
        line.push(' ');
        line.push_str(&value);
    };
    let text = |v: &Option<String>| v.as_ref().map(|s| quoted(s));
    let num = |v: Option<f64>| v.map(plain);
    let fields: [(&str, Option<String>); 33] = [
        ("START", text(&r.start)),
        ("ALIGNMENT", text(&r.alignment)),
        ("REVERSE", r.reverse.then(|| "YES".to_string())),
        ("GRADE", num(r.grade)),
        ("GRADEFROM", text(&r.grade_from)),
        ("GRADETO", text(&r.grade_to)),
        ("DISTANCE", num(r.distance)),
        ("TARGET", text(&r.target)),
        ("FACE1", text(&r.face1)),
        ("FACE2", text(&r.face2)),
        ("PAST", num(r.past)),
        ("GROUND", text(&r.ground)),
        ("REACH", num(r.reach)),
        ("SIDE", r.side.map(|s| s.word().to_string())),
        ("SQUARE", r.square.map(|s| s.word().to_string())),
        ("FROM", num(r.from)),
        ("TO", num(r.to)),
        ("SPACING", num(r.spacing)),
        ("GAP", num(r.gap)),
        ("CHECK", num(r.check)),
        ("MOST", r.most.map(|m| m.to_string())),
        ("LONGEST", num(r.longest)),
        ("NAME", text(&r.name)),
        ("LEFTNAME", text(&r.left_name)),
        ("RIGHTNAME", text(&r.right_name)),
        ("LAYER", text(&r.layer)),
        ("STRIP", r.strip.then(|| "YES".to_string())),
        ("BATTER", text(&r.batter)),
        ("CUT", num(r.cut)),
        ("FILL", num(r.fill)),
        ("BATTERREACH", num(r.batter_reach)),
        ("FILE", text(&r.file)),
        ("REPORT", r.report_only.then(|| "YES".to_string())),
    ];
    for (key, value) in fields {
        if let Some(v) = value {
            push(key, v);
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Request {
        Request {
            start: Some("SG EDGE".into()),
            alignment: Some("MC01".into()),
            reverse: false,
            grade: None,
            grade_from: Some("CL".into()),
            grade_to: Some("SG EDGE".into()),
            distance: None,
            target: Some("KB BACK".into()),
            past: Some(0.3),
            face1: None,
            face2: None,
            ground: None,
            reach: None,
            side: Some(Side::Both),
            square: Some(Square::Start),
            from: Some(120.0),
            to: Some(480.5),
            spacing: Some(5.0),
            gap: Some(0.5),
            check: Some(1.0),
            most: Some(20000),
            longest: Some(2.5),
            name: Some("SG EXT".into()),
            left_name: None,
            right_name: Some("SG EXT RIGHT".into()),
            layer: Some("SG-EXT".into()),
            strip: true,
            batter: Some("Ground".into()),
            cut: Some(2.0),
            fill: Some(4.0),
            batter_reach: Some(30.0),
            file: Some(r"C:\jobs\lot 1\sg.csv".into()),
            report_only: true,
        }
    }

    #[test]
    fn a_line_reads_back() {
        let r = full();
        let line = command_line(&r);
        assert_eq!(
            line,
            r#"EXTENDGRADE START "SG EDGE" ALIGNMENT "MC01" GRADEFROM "CL" GRADETO "SG EDGE" TARGET "KB BACK" PAST 0.3 SIDE BOTH SQUARE START FROM 120 TO 480.5 SPACING 5 GAP 0.5 CHECK 1 MOST 20000 LONGEST 2.5 NAME "SG EXT" RIGHTNAME "SG EXT RIGHT" LAYER "SG-EXT" STRIP YES BATTER "Ground" CUT 2 FILL 4 BATTERREACH 30 FILE "C:\jobs\lot 1\sg.csv" REPORT YES"#
        );
        assert_eq!(parse(&line), Ok(r));
    }

    #[test]
    fn the_targets_and_the_grade_are_read() {
        let r = parse("extendgrade start 2F1 grade -3 distance 2.5").unwrap();
        assert_eq!(r.grade_source(), Ok(GradeFrom::Percent(-3.0)));
        assert_eq!(r.goal(), Ok(Goal::Distance(2.5)));
        let r = parse(r#"EXTENDGRADE START A GRADE 2 TARGET "KB" "#).unwrap();
        assert_eq!(r.goal(), Ok(Goal::ToString("KB".into())));
        let r = parse("EXTENDGRADE START A GRADE 2 FACE1 B1 FACE2 B2 PAST 0").unwrap();
        assert_eq!(r.goal(), Ok(Goal::PastFace("B1".into(), "B2".into(), 0.0)));
        let r = parse(r#"EXTENDGRADE START A GRADE 2 GROUND "Natural" REACH 40"#).unwrap();
        assert_eq!(r.goal(), Ok(Goal::Ground("Natural".into(), 40.0)));
    }

    #[test]
    fn nothing_is_built_in() {
        // No grade, no distance: refused in plain words, not guessed.
        let r = parse("EXTENDGRADE START A").unwrap();
        assert!(r.grade_source().unwrap_err().contains("give the grade"));
        assert!(r.goal().unwrap_err().contains("how far to go"));
        let r = parse("EXTENDGRADE START A GRADE 1 GROUND G").unwrap();
        assert!(r.goal().unwrap_err().contains("REACH"));
        let r = parse("EXTENDGRADE START A GRADE 1 FACE1 B1 FACE2 B2").unwrap();
        assert!(r.goal().unwrap_err().contains("PAST"));
        let r = parse("EXTENDGRADE START A GRADE 1 DISTANCE 1 BATTER G CUT 2").unwrap();
        assert!(r.batter_slopes().unwrap_err().contains("FILL"));
        assert_eq!(r.spacing, None);
        assert_eq!(r.gap, None);
        assert_eq!(r.longest, None);
    }

    #[test]
    fn names_follow_the_side() {
        let r = parse("EXTENDGRADE START KB SIDE LEFT NAME \"SG L\"").unwrap();
        assert_eq!(r.names("KB").0, "SG L");
        let r = parse("EXTENDGRADE START KB SIDE BOTH").unwrap();
        assert_eq!(r.names("KB"), ("KB EXT L".into(), "KB EXT R".into()));
    }

    #[test]
    fn bad_lines_say_why() {
        assert!(parse("EXTENDGRADE DISTANCE").unwrap_err().contains("needs a value"));
        assert!(parse("EXTENDGRADE DISTANCE x").unwrap_err().contains("needs a number"));
        assert!(parse("EXTENDGRADE DISTANCE -1").unwrap_err().contains("0 or more"));
        assert!(parse("EXTENDGRADE SPACING 0").unwrap_err().contains("more than 0"));
        assert!(parse("EXTENDGRADE SIDE up").unwrap_err().contains("LEFT, RIGHT or BOTH"));
        assert!(parse("EXTENDGRADE FROM 50 TO 10").unwrap_err().contains("after FROM"));
        assert!(parse("EXTENDGRADE MOST 2.5").unwrap_err().contains("whole number"));
        assert!(parse("EXTENDGRADE LONGEST 0.5").unwrap_err().contains("1 or more"));
        assert_eq!(parse("EXTENDGRADE LONGEST 1").unwrap().longest, Some(1.0));
        assert!(parse("EXTENDGRADE COLOUR red").unwrap_err().contains("Unknown option"));
        let both = parse("EXTENDGRADE GRADE 1 GRADEFROM A GRADETO B DISTANCE 1 TARGET K").unwrap();
        assert!(both.grade_source().unwrap_err().contains("not both"));
        assert!(both.goal().unwrap_err().contains("one of"));
    }
}
