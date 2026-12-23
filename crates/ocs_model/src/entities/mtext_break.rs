//! Where a line of a paragraph may break, character by character.
//!
//! A blank parts two words, and so does an ideograph, which carries no blanks
//! about it. Some signs never open a line (`。`, `）`, `ー`, `,`, `%`) and some
//! never close one (`（`, `$`): the line breaking classes of Unicode (UAX #14)
//! tell which. What they do next to each other is measured, on 6,800 characters
//! and on 3,900 pairs of them: among letters a sign parts nothing, and after an
//! ideograph it stays with it and leaves a break behind (`中-|360`).

use unicode_linebreak::{break_property, BreakClass};

/// What a character does to the breaks about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakKind {
    /// A letter, a digit, a sign among them or a stack.
    Letter,
    /// A line may break on either side of it.
    Ideograph,
    /// It never opens a line.
    Closing,
    /// It never closes one.
    Opening,
    /// A quotation mark or a no-break space: it never opens a line, and holds
    /// what comes next too, but after an ideograph.
    Joining,
    /// A mark set on the character before it.
    Mark,
    /// A blank of a width of its own: it stays with what is before it, and a line
    /// may break after it, as after an ordinary one.
    Blank,
}

impl BreakKind {
    /// `is_east_asian` is asked for the characters that are ideographs in an
    /// East Asian typeface and letters in any other (`→`, `①`, `×`).
    pub fn of(ch: char, is_east_asian: impl FnOnce() -> bool) -> Self {
        use BreakClass as Class;
        match ch {
            '\u{3000}' => return Self::Ideograph,
            // Half-width kana and Hangul, and the emoji among the symbols.
            '\u{FF66}' | '\u{FF71}'..='\u{FF9D}' | '\u{FFA0}'..='\u{FFDC}' => return Self::Letter,
            '´' => return Self::Opening,
            // The other blanks of Unicode part nothing.
            '\u{2002}' | '\u{2003}' | '\u{2009}' | '\u{202F}' | '\u{205F}' => return Self::Blank,
            _ => {}
        }
        match break_property(ch as u32) {
            Class::Ideographic if ch < '\u{2E80}' => Self::Letter,
            Class::Ambiguous if !is_east_asian() => Self::Letter,
            Class::Ideographic
            | Class::Ambiguous
            | Class::HangulLvSyllable
            | Class::HangulLvtSyllable
            | Class::HangulLJamo
            | Class::HangulVJamo
            | Class::HangulTJamo => Self::Ideograph,
            Class::After
            | Class::ClosePunctuation
            | Class::CloseParenthesis
            | Class::ConditionalJapaneseStarter
            | Class::Exclamation
            | Class::Hyphen
            | Class::InfixSeparator
            | Class::Inseparable
            | Class::NonStarter
            | Class::Postfix
            | Class::Symbol => Self::Closing,
            Class::OpenPunctuation | Class::Prefix => Self::Opening,
            Class::Quotation | Class::NonBreakingGlue | Class::WordJoiner => Self::Joining,
            Class::CombiningMark | Class::ZeroWidthJoiner => Self::Mark,
            _ => Self::Letter,
        }
    }
}

/// Follows a paragraph through all of its runs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Breaks {
    last: Option<BreakKind>,
    after_blank: bool,
    /// Whether the last letter was an ideograph: closing signs and blanks
    /// leave it so.
    after_ideograph: bool,
}

impl Breaks {
    /// Goes past a blank or a tab.
    pub fn blank(&mut self) {
        self.after_blank = true;
    }

    /// Goes past a character, and tells whether a line may break before it.
    pub fn step(&mut self, kind: BreakKind) -> bool {
        use BreakKind::*;
        if matches!(kind, Mark | Blank) {
            self.after_blank |= kind == Blank;
            return false;
        }
        let after_blank = std::mem::take(&mut self.after_blank);
        let stays = match (kind, self.last) {
            (Closing | Joining, _) => self.after_ideograph || !after_blank,
            _ if after_blank => false,
            (Ideograph, Some(Opening)) => true,
            (Ideograph, Some(Joining)) => !self.after_ideograph,
            (Ideograph, _) => false,
            _ => !self.after_ideograph,
        };
        self.last = Some(kind);
        match kind {
            Ideograph => self.after_ideograph = true,
            Letter | Opening => self.after_ideograph = false,
            _ => {}
        }
        !stays
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    /// `text` with a `|` wherever a line may break in it.
    fn broken(text: &str, is_east_asian: bool) -> String {
        let mut breaks = Breaks::default();
        let mut out = String::new();
        for (i, ch) in text.chars().enumerate() {
            if ch == ' ' {
                breaks.blank();
            } else if breaks.step(BreakKind::of(ch, || is_east_asian)) && i > 0 {
                out.push('|');
            }
            out.push(ch);
        }
        out
    }

    /// The breaks the reference takes in a column narrower than any letter.
    #[rstest]
    #[case::ideographs("中|文|A|中|AB|中|1|中")]
    #[case::closing_marks("中|中。|中|（中）|中，|A")]
    #[case::long_vowels_and_small_kana("中ー|中ァ|サー")]
    #[case::hangul("가|나|다. |라|마|(바)|사")]
    #[case::half_width_kana("ｱｲｳ|中|ｱ")]
    #[case::signs_among_letters("AB-CD/EF.GH,(I)、J「K」L")]
    #[case::signs_after_an_ideograph("中-|360.00(d)|中/|A|中%|A")]
    #[case::signs_before_one("50%|中|$1|中|±5|中")]
    #[case::closing_then_opening("中。|「中」|（A")]
    #[case::quotes("\"中|文\"|A\"中")]
    #[case::quotes_about_letters("中“|A”中|A")]
    #[case::blanks("A |-A |中 -|A |（ |中 |（A）")]
    #[case::a_wide_blank("中|\u{3000}|A")]
    #[case::a_no_break_space("A\u{a0}A\u{a0}中\u{a0}|中")]
    #[case::blanks_of_other_widths("\u{2003}\u{2003}|A\u{2002}|A\u{202f}|²\u{2009}|A\u{2005}A")]
    #[case::a_mark_on_a_letter("A\u{301}|中\u{301}|中")]
    #[case::symbols_of_a_latin_font("A→①A×A")]
    fn a_line_breaks_where_its_signs_let_it(#[case] want: &str) {
        let text = want.replace('|', "");
        assert_eq!(broken(&text, false), want);
    }

    #[test]
    fn a_symbol_of_an_east_asian_font_parts_a_line() {
        assert_eq!(broken("A→①A×A§A", true), "A|→|①|A|×|A|§|A");
    }
}
