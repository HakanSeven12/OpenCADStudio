//! Numbered texts a fill continues: "Pump 3", "Pump 4" go on with "Pump 5".

/// The number that changes from one picked text to the next.
pub(super) struct NumberedText {
    before: String,
    after: String,
    last: i64,
    step: i64,
    /// Digits a number written with leading zeros keeps ("07" → "08").
    pad: usize,
}

/// A text in runs of digits and of everything else.
fn runs(text: &str) -> Vec<&str> {
    let mut runs = Vec::new();
    let mut start = 0;
    let mut digits = None;
    for (at, ch) in text.char_indices() {
        let is_digit = ch.is_ascii_digit();
        if digits.is_some_and(|was| was != is_digit) {
            runs.push(&text[start..at]);
            start = at;
        }
        digits = Some(is_digit);
    }
    if start < text.len() {
        runs.push(&text[start..]);
    }
    runs
}

impl NumberedText {
    /// The series `texts` form: alike but for one whole number that changes
    /// by the same step each time. `None` when they do not; a single text
    /// never does, as its number may be part of a name.
    pub(super) fn read(texts: &[&str]) -> Option<Self> {
        let split: Vec<Vec<&str>> = texts.iter().map(|text| runs(text)).collect();
        let (first, rest) = split.split_first()?;
        if rest.is_empty() || rest.iter().any(|runs| runs.len() != first.len()) {
            return None;
        }
        let mut changing = (0..first.len()).filter(|&at| rest.iter().any(|runs| runs[at] != first[at]));
        let at = changing.next()?;
        if changing.next().is_some() {
            return None;
        }
        let values: Vec<i64> = split
            .iter()
            .map(|runs| runs[at].parse().ok())
            .collect::<Option<_>>()?;
        let step = values[1].checked_sub(values[0])?;
        if step == 0 || values.windows(2).any(|pair| pair[1].checked_sub(pair[0]) != Some(step)) {
            return None;
        }
        let pad = split
            .iter()
            .map(|runs| runs[at])
            .filter(|run| run.len() > 1 && run.starts_with('0'))
            .map(str::len)
            .max()
            .unwrap_or(0);
        Some(Self {
            before: first[..at].concat(),
            after: first[at + 1..].concat(),
            last: *values.last()?,
            step,
            pad,
        })
    }

    /// The text `steps` after the last one; `None` below zero.
    pub(super) fn text(&self, steps: usize) -> Option<String> {
        let moved = self.step.checked_mul(i64::try_from(steps).ok()?)?;
        let value = self.last.checked_add(moved).filter(|value| *value >= 0)?;
        Some(format!("{}{value:0pad$}{}", self.before, self.after, pad = self.pad))
    }
}

#[cfg(test)]
mod tests {
    use super::NumberedText;

    fn next(texts: &[&str]) -> Option<[String; 2]> {
        let series = NumberedText::read(texts)?;
        Some([series.text(1)?, series.text(2)?])
    }

    #[test]
    fn the_changing_number_goes_on_and_the_others_stay() {
        assert_eq!(next(&["Pump 3", "Pump 4"]).unwrap(), ["Pump 5", "Pump 6"]);
        assert_eq!(next(&["P08", "P09"]).unwrap(), ["P10", "P11"]);
        assert_eq!(
            next(&["Row 2 - 100 kW", "Row 4 - 100 kW"]).unwrap(),
            ["Row 6 - 100 kW", "Row 8 - 100 kW"]
        );
        assert_eq!(next(&["Pump 6", "Pump 5"]).unwrap(), ["Pump 4", "Pump 3"]);
    }

    #[test]
    fn other_texts_are_no_series() {
        assert!(next(&["Pump 3"]).is_none());
        assert!(next(&["X200-M2", "X200-M2"]).is_none());
        assert!(next(&["133.56", "131.04"]).is_none());
        assert!(next(&["Pump 1", "Fan 2"]).is_none());
        assert!(next(&["Pump 1", "Pump 2", "Pump 4"]).is_none());
        assert!(next(&["Pump 1", "Pump 0"]).is_none(), "never below zero");
    }
}
