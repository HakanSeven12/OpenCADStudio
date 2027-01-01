//! ISO 286-1 limits and fits: the tolerance zone of a hole (`H7`) or a shaft
//! (`g6`) for a nominal size up to 500 mm, as the standard's tables give it.

/// Upper limits of the nominal size ranges of the IT grade table, in mm.
const RANGES: [f64; 13] = [3.0, 6.0, 10.0, 18.0, 30.0, 50.0, 80.0, 120.0, 180.0, 250.0, 315.0, 400.0, 500.0];

/// Standard tolerance grades IT1..IT18 by range, in µm.
const IT: [[f64; 13]; 18] = [
    [0.8, 1.0, 1.0, 1.2, 1.5, 1.5, 2.0, 2.5, 3.5, 4.5, 6.0, 7.0, 8.0],
    [1.2, 1.5, 1.5, 2.0, 2.5, 2.5, 3.0, 4.0, 5.0, 7.0, 8.0, 9.0, 10.0],
    [2.0, 2.5, 2.5, 3.0, 4.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 13.0, 15.0],
    [3.0, 4.0, 4.0, 5.0, 6.0, 7.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0],
    [4.0, 5.0, 6.0, 8.0, 9.0, 11.0, 13.0, 15.0, 18.0, 20.0, 23.0, 25.0, 27.0],
    [6.0, 8.0, 9.0, 11.0, 13.0, 16.0, 19.0, 22.0, 25.0, 29.0, 32.0, 36.0, 40.0],
    [10.0, 12.0, 15.0, 18.0, 21.0, 25.0, 30.0, 35.0, 40.0, 46.0, 52.0, 57.0, 63.0],
    [14.0, 18.0, 22.0, 27.0, 33.0, 39.0, 46.0, 54.0, 63.0, 72.0, 81.0, 89.0, 97.0],
    [25.0, 30.0, 36.0, 43.0, 52.0, 62.0, 74.0, 87.0, 100.0, 115.0, 130.0, 140.0, 155.0],
    [40.0, 48.0, 58.0, 70.0, 84.0, 100.0, 120.0, 140.0, 160.0, 185.0, 210.0, 230.0, 250.0],
    [60.0, 75.0, 90.0, 110.0, 130.0, 160.0, 190.0, 220.0, 250.0, 290.0, 320.0, 360.0, 400.0],
    [100.0, 120.0, 150.0, 180.0, 210.0, 250.0, 300.0, 350.0, 400.0, 460.0, 520.0, 570.0, 630.0],
    [140.0, 180.0, 220.0, 270.0, 330.0, 390.0, 460.0, 540.0, 630.0, 720.0, 810.0, 890.0, 970.0],
    [250.0, 300.0, 360.0, 430.0, 520.0, 620.0, 740.0, 870.0, 1000.0, 1150.0, 1300.0, 1400.0, 1550.0],
    [400.0, 480.0, 580.0, 700.0, 840.0, 1000.0, 1200.0, 1400.0, 1600.0, 1850.0, 2100.0, 2300.0, 2500.0],
    [600.0, 750.0, 900.0, 1100.0, 1300.0, 1600.0, 1900.0, 2200.0, 2500.0, 2900.0, 3200.0, 3600.0, 4000.0],
    [1000.0, 1200.0, 1500.0, 1800.0, 2100.0, 2500.0, 3000.0, 3500.0, 4000.0, 4600.0, 5200.0, 5700.0, 6300.0],
    [1400.0, 1800.0, 2200.0, 2700.0, 3300.0, 3900.0, 4600.0, 5400.0, 6300.0, 7200.0, 8100.0, 8900.0, 9700.0],
];

/// Upper limits of the finer ranges some fundamental deviations split into.
const FINE: [f64; 24] = [
    3.0, 6.0, 10.0, 14.0, 18.0, 24.0, 30.0, 40.0, 50.0, 65.0, 80.0, 100.0, 120.0, 140.0, 160.0, 180.0, 200.0,
    225.0, 250.0, 280.0, 315.0, 355.0, 400.0, 450.0,
];

/// A fundamental deviation by fine range (24 ranges up to 450, then 450–500).
type Fine = [f64; 25];

/// Expands a deviation given by the 13 main ranges to the fine ranges.
const fn by_main(v: [f64; 13]) -> Fine {
    // Fine range k lies in main range MAIN_OF[k].
    const MAIN_OF: [usize; 25] = [0, 1, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 8, 9, 9, 9, 10, 10, 11, 11, 12, 12];
    let mut out = [0.0; 25];
    let mut k = 0;
    while k < 25 {
        out[k] = v[MAIN_OF[k]];
        k += 1;
    }
    out
}

// Shafts a–h: the upper deviation es, µm.
const C: Fine = [
    -60.0, -70.0, -80.0, -95.0, -95.0, -110.0, -110.0, -120.0, -130.0, -140.0, -150.0, -170.0, -180.0, -200.0,
    -210.0, -230.0, -240.0, -260.0, -280.0, -300.0, -330.0, -360.0, -400.0, -440.0, -480.0,
];
const D: Fine = by_main([-20.0, -30.0, -40.0, -50.0, -65.0, -80.0, -100.0, -120.0, -145.0, -170.0, -190.0, -210.0, -230.0]);
const E: Fine = by_main([-14.0, -20.0, -25.0, -32.0, -40.0, -50.0, -60.0, -72.0, -85.0, -100.0, -110.0, -125.0, -135.0]);
const F: Fine = by_main([-6.0, -10.0, -13.0, -16.0, -20.0, -25.0, -30.0, -36.0, -43.0, -50.0, -56.0, -62.0, -68.0]);
const G: Fine = by_main([-2.0, -4.0, -5.0, -6.0, -7.0, -9.0, -10.0, -12.0, -14.0, -15.0, -17.0, -18.0, -20.0]);

// Shafts k–u: the lower deviation ei, µm. `k` is for grades 4 to 7 (0 else).
const K: Fine = by_main([0.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 3.0, 3.0, 4.0, 4.0, 4.0, 5.0]);
const M: Fine = by_main([2.0, 4.0, 6.0, 7.0, 8.0, 9.0, 11.0, 13.0, 15.0, 17.0, 20.0, 21.0, 23.0]);
const N: Fine = by_main([4.0, 8.0, 10.0, 12.0, 15.0, 17.0, 20.0, 23.0, 27.0, 31.0, 34.0, 37.0, 40.0]);
const P: Fine = by_main([6.0, 12.0, 15.0, 18.0, 22.0, 26.0, 32.0, 37.0, 43.0, 50.0, 56.0, 62.0, 68.0]);
const R: Fine = [
    10.0, 15.0, 19.0, 23.0, 23.0, 28.0, 28.0, 34.0, 34.0, 41.0, 43.0, 51.0, 54.0, 63.0, 65.0, 68.0, 77.0, 80.0,
    84.0, 94.0, 98.0, 108.0, 114.0, 126.0, 132.0,
];
const S: Fine = [
    14.0, 19.0, 23.0, 28.0, 28.0, 35.0, 35.0, 43.0, 43.0, 53.0, 59.0, 71.0, 79.0, 92.0, 100.0, 108.0, 122.0, 130.0,
    140.0, 158.0, 170.0, 190.0, 208.0, 232.0, 252.0,
];
/// `t` starts above 24 mm; NaN marks the sizes it has no value for.
const T: Fine = [
    f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, f64::NAN, 41.0, 48.0, 54.0, 66.0, 75.0, 91.0, 104.0, 122.0,
    134.0, 146.0, 166.0, 180.0, 196.0, 218.0, 240.0, 268.0, 294.0, 330.0, 360.0,
];
const U: Fine = [
    18.0, 23.0, 28.0, 33.0, 33.0, 41.0, 48.0, 60.0, 70.0, 87.0, 102.0, 124.0, 144.0, 170.0, 190.0, 210.0, 236.0,
    258.0, 284.0, 315.0, 350.0, 390.0, 435.0, 490.0, 540.0,
];

/// The letters this table knows, lower case (shafts).
const LETTERS: [&str; 15] = ["c", "d", "e", "f", "g", "h", "js", "k", "m", "n", "p", "r", "s", "t", "u"];

/// A tolerance zone: a fundamental deviation letter and an IT grade. Upper
/// case letters are holes, lower case shafts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    pub letter: String,
    pub grade: u8,
}

impl Zone {
    /// Reads `H7`, `g6`, `JS8`, `js6` … Refused: a letter this table does not
    /// know, mixed case, or a grade outside 1..=18.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let split = text.find(|c: char| c.is_ascii_digit())?;
        let (letter, grade) = text.split_at(split);
        let grade: u8 = grade.parse().ok().filter(|g| (1..=18).contains(g))?;
        let hole = letter.chars().all(|c| c.is_ascii_uppercase());
        let shaft = letter.chars().all(|c| c.is_ascii_lowercase());
        if letter.is_empty() || !(hole || shaft) || !LETTERS.contains(&letter.to_ascii_lowercase().as_str()) {
            return None;
        }
        Some(Self { letter: letter.to_string(), grade })
    }

    fn is_hole(&self) -> bool {
        self.letter.chars().all(|c| c.is_ascii_uppercase())
    }

    /// The (upper, lower) deviations for `size` mm, in mm. `None` when the
    /// size is outside 0–500 mm or the zone has no value there.
    pub fn deviations(&self, size: f64) -> Option<(f64, f64)> {
        let main = RANGES.iter().position(|upper| size <= *upper).filter(|_| size > 0.0)?;
        let fine = FINE.iter().position(|upper| size <= *upper).unwrap_or(FINE.len());
        let it = |grade: u8| IT[usize::from(grade) - 1][main];
        let tolerance = it(self.grade);
        let letter = self.letter.to_ascii_lowercase();
        let grade = self.grade;
        // The shaft's fundamental deviation: Some(es) for a–h, Err(ei) for
        // js–u (js is handled apart).
        let upper_of = |table: &Fine| table[fine];
        let shaft = |letter: &str| -> Option<Result<f64, f64>> {
            Some(match letter {
                "c" => Ok(upper_of(&C)),
                "d" => Ok(upper_of(&D)),
                "e" => Ok(upper_of(&E)),
                "f" => Ok(upper_of(&F)),
                "g" => Ok(upper_of(&G)),
                "h" => Ok(0.0),
                "k" => Err(if (4..=7).contains(&grade) { upper_of(&K) } else { 0.0 }),
                "m" => Err(upper_of(&M)),
                "n" => Err(upper_of(&N)),
                "p" => Err(upper_of(&P)),
                "r" => Err(upper_of(&R)),
                "s" => Err(upper_of(&S)),
                "t" => Err(upper_of(&T)),
                "u" => Err(upper_of(&U)),
                _ => return None,
            })
        };
        let (upper, lower) = if letter == "js" {
            (tolerance / 2.0, -tolerance / 2.0)
        } else if !self.is_hole() {
            match shaft(&letter)? {
                Ok(es) => (es, es - tolerance),
                Err(ei) => (ei + tolerance, ei),
            }
        } else {
            match shaft(&letter)? {
                // A–H: EI = -es.
                Ok(es) => (-es + tolerance, -es),
                Err(ei) => {
                    // Δ = ITn − IT(n−1), none at or below 3 mm.
                    let delta = if main == 0 || grade < 2 { 0.0 } else { tolerance - it(grade - 1) };
                    let es = match letter.as_str() {
                        "k" if grade <= 8 && main > 0 => -upper_of(&K) + delta,
                        "k" => 0.0,
                        "m" if grade <= 8 => -ei + delta,
                        "m" => -ei,
                        "n" if grade <= 8 => -ei + delta,
                        "n" => 0.0,
                        _ if grade <= 7 => -ei + delta,
                        _ => -ei,
                    };
                    (es, es - tolerance)
                }
            }
        };
        (upper.is_finite() && lower.is_finite()).then_some((upper / 1000.0, lower / 1000.0))
    }
}

impl std::fmt::Display for Zone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.letter, self.grade)
    }
}

/// What a dimension shows of its tolerance zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    /// `Ø25H7`
    Zone,
    /// `Ø25` with the deviations stacked after it.
    Deviations,
    /// `Ø25H7` with the deviations stacked after it.
    Both,
    /// The upper and lower limit sizes stacked.
    Limits,
}

/// The text override of a dimension measuring `size` mm with `zone`, as
/// `display` asks; `None` when the zone has no value at that size.
pub fn dimension_text(zone: &Zone, display: Display, size: f64) -> Option<String> {
    let (upper, lower) = zone.deviations(size)?;
    let stack = format!("{{\\H0.7x;\\S{}^{};}}", deviation_text(upper), deviation_text(lower));
    Some(match display {
        Display::Zone => format!("<>{zone}"),
        Display::Deviations => format!("<>{stack}"),
        Display::Both => format!("<>{zone}{stack}"),
        Display::Limits => format!("\\S{:.3}^{:.3};", size + upper, size + lower),
    })
}

/// A deviation in mm as a dimension shows it: `+0.025`, `0`, `-0.012`.
pub fn deviation_text(value: f64) -> String {
    if value.abs() < 5.0e-7 {
        "0".to_string()
    } else {
        format!("{value:+.3}")
    }
}

#[cfg(test)]
mod tests {
    use super::Zone;

    fn zone(text: &str, size: f64) -> (f64, f64) {
        let (upper, lower) = Zone::parse(text).unwrap().deviations(size).unwrap();
        ((upper * 1000.0).round(), (lower * 1000.0).round())
    }

    /// Values from the standard's tables.
    #[test]
    fn zones_match_the_tables() {
        assert_eq!(zone("H7", 25.0), (21.0, 0.0));
        assert_eq!(zone("g6", 25.0), (-7.0, -20.0));
        assert_eq!(zone("K7", 25.0), (6.0, -15.0));
        assert_eq!(zone("P7", 25.0), (-14.0, -35.0));
        assert_eq!(zone("N7", 25.0), (-7.0, -28.0));
        assert_eq!(zone("M7", 25.0), (0.0, -21.0));
        assert_eq!(zone("s6", 45.0), (59.0, 43.0));
        assert_eq!(zone("F8", 100.0), (90.0, 36.0));
        assert_eq!(zone("js6", 10.0), (5.0, -5.0));
        assert_eq!(zone("u6", 60.0), (106.0, 87.0));
        assert!(Zone::parse("t6").unwrap().deviations(20.0).is_none());
        assert!(Zone::parse("Hg7").is_none() && Zone::parse("H19").is_none() && Zone::parse("Js7").is_none());
    }
}
