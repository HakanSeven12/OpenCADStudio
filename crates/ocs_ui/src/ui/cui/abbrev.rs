//! A tool's picture made of 1 to 3 letters (an abbreviation, `(LOL)` in
//! the file): drawn with a small pixel font as an SVG, so it stays sharp
//! at 16 px and shows wherever a picture does.

/// The longest abbreviation.
pub const MAX: usize = 3;

/// The letters' colour: the icon set's geometry colour, which the icon
/// drawing turns into the theme's text colour.
const INK: &str = "#ffffff";

/// The glyphs, 3 × 5 cells each, top row first, `#` filled.
fn glyph(c: char) -> Option<[&'static str; 5]> {
    Some(match c {
        'A' => ["###", "#.#", "###", "#.#", "#.#"],
        'B' => ["##.", "#.#", "##.", "#.#", "##."],
        'C' => ["###", "#..", "#..", "#..", "###"],
        'D' => ["##.", "#.#", "#.#", "#.#", "##."],
        'E' => ["###", "#..", "##.", "#..", "###"],
        'F' => ["###", "#..", "##.", "#..", "#.."],
        'G' => ["###", "#..", "#.#", "#.#", "###"],
        'H' => ["#.#", "#.#", "###", "#.#", "#.#"],
        'I' => ["###", ".#.", ".#.", ".#.", "###"],
        'J' => ["..#", "..#", "..#", "#.#", "###"],
        'K' => ["#.#", "#.#", "##.", "#.#", "#.#"],
        'L' => ["#..", "#..", "#..", "#..", "###"],
        'M' => ["#.#", "###", "###", "#.#", "#.#"],
        'N' => ["##.", "#.#", "#.#", "#.#", "#.#"],
        'O' => ["###", "#.#", "#.#", "#.#", "###"],
        'P' => ["###", "#.#", "###", "#..", "#.."],
        'Q' => ["###", "#.#", "#.#", "###", "..#"],
        'R' => ["##.", "#.#", "##.", "#.#", "#.#"],
        'S' => ["###", "#..", "###", "..#", "###"],
        'T' => ["###", ".#.", ".#.", ".#.", ".#."],
        'U' => ["#.#", "#.#", "#.#", "#.#", "###"],
        'V' => ["#.#", "#.#", "#.#", "#.#", ".#."],
        'W' => ["#.#", "#.#", "###", "###", "#.#"],
        'X' => ["#.#", "#.#", ".#.", "#.#", "#.#"],
        'Y' => ["#.#", "#.#", ".#.", ".#.", ".#."],
        'Z' => ["###", "..#", ".#.", "#..", "###"],
        '0' => ["###", "#.#", "#.#", "#.#", "###"],
        '1' => [".#.", "##.", ".#.", ".#.", "###"],
        '2' => ["###", "..#", "###", "#..", "###"],
        '3' => ["###", "..#", "###", "..#", "###"],
        '4' => ["#.#", "#.#", "###", "..#", "..#"],
        '5' => ["###", "#..", "###", "..#", "###"],
        '6' => ["###", "#..", "###", "#.#", "###"],
        '7' => ["###", "..#", "..#", "..#", "..#"],
        '8' => ["###", "#.#", "###", "#.#", "###"],
        '9' => ["###", "#.#", "###", "..#", "###"],
        '+' => ["...", ".#.", "###", ".#.", "..."],
        '-' => ["...", "...", "###", "...", "..."],
        '.' => ["...", "...", "...", "...", ".#."],
        '/' => ["..#", "..#", ".#.", "#..", "#.."],
        '?' => ["###", "..#", ".##", "...", ".#."],
        '!' => [".#.", ".#.", ".#.", "...", ".#."],
        _ => return None,
    })
}

/// `text` as it is kept: trimmed, upper case, at most [`MAX`] letters the
/// font has. Empty when none is left.
pub fn clean(text: &str) -> String {
    text.trim()
        .chars()
        .flat_map(char::to_uppercase)
        .filter(|c| glyph(*c).is_some())
        .take(MAX)
        .collect()
}

/// The SVG of `text` (cleaned): its letters centred in a 16 × 16 box on
/// whole pixels, so they stay sharp: a cell 2 px wide for one or two
/// letters, 1 px for three, and 2 px high.
pub fn svg(text: &str) -> String {
    let text = clean(text);
    let n = text.chars().count().max(1) as i32;
    let units = 4 * n - 1;
    let w = (14 / units).clamp(1, 2);
    let h = 2;
    let x0 = (16 - units * w) / 2;
    let y0 = (16 - 5 * h) / 2;
    let mut path = String::new();
    for (i, c) in text.chars().enumerate() {
        let Some(rows) = glyph(c) else { continue };
        let left = x0 + i as i32 * 4 * w;
        for (y, line) in rows.iter().enumerate() {
            // Each run of filled cells as one rectangle: no seams.
            let cells: Vec<bool> = line.chars().map(|c| c == '#').collect();
            let mut x = 0;
            while x < cells.len() {
                if !cells[x] {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < cells.len() && cells[x] {
                    x += 1;
                }
                let run = (x - start) as i32 * w;
                path.push_str(&format!(
                    "M{} {}h{run}v{h}h-{run}z",
                    left + start as i32 * w,
                    y0 + y as i32 * h,
                ));
            }
        }
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\" \
         viewBox=\"0 0 16 16\"><path fill=\"{INK}\" d=\"{path}\"/></svg>"
    )
}

/// The picture of abbreviation `text`; `None` when it has no letter the
/// font draws.
pub fn picture(text: &str) -> Option<&'static [u8]> {
    let key = clean(text);
    if key.is_empty() {
        return None;
    }
    Some(crate::ui::user_commands::letters_picture(&key, || {
        svg(&key)
    }))
}
