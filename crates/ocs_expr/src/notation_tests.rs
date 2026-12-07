use std::f64::consts::PI;

use crate::lexer::LexErrorKind;
use crate::{parse_expr, Expr, ExprKind, ParseErrorKind, ParseOptions, TokKind, Unit, UnitTable};
use UnitTable::{Angle, Length};

fn entry(text: &str, table: UnitTable, dash: bool) -> Expr {
    parse_expr(text, ParseOptions::entry(table, dash))
        .unwrap_or_else(|e| panic!("{text:?} does not parse: {e}"))
}

fn kind(expr: Expr) -> ExprKind {
    expr.kind
}

fn entry_error(text: &str, table: UnitTable) -> ParseErrorKind {
    match parse_expr(text, ParseOptions::entry(table, false)) {
        Ok(expr) => panic!("{text:?} parses as {expr:?}"),
        Err(e) => e.kind,
    }
}

#[test]
fn fraction_before_unit_is_one_number() {
    assert_eq!(
        kind(entry("1/2\"", Length, false)),
        ExprKind::Quantity(0.5, Unit::InchMark(1.0))
    );
    assert_eq!(
        kind(entry("3/4in", Length, false)),
        ExprKind::Quantity(0.75, Unit::Length(25.4))
    );
    assert_eq!(
        kind(entry("3/4 in", Length, false)),
        ExprKind::Quantity(0.75, Unit::Length(25.4))
    );
    // With no unit, a fraction stays a division (same value).
    assert!(matches!(
        kind(entry("1/2", Length, false)),
        ExprKind::Div(..)
    ));
    // The tokens must touch.
    assert!(matches!(
        kind(entry("10 / 2m", Length, false)),
        ExprKind::Div(..)
    ));
    // Both parts must be integers written without a decimal point.
    assert!(matches!(
        kind(entry("1.0/2\"", Length, false)),
        ExprKind::Div(..)
    ));
    assert!(matches!(
        kind(entry("1/2.0\"", Length, false)),
        ExprKind::Div(..)
    ));
    // A division chain holds no fraction: (3 / 4) / 5in.
    match kind(entry("3/4/5in", Length, false)) {
        ExprKind::Div(a, b) => {
            assert!(matches!(a.kind, ExprKind::Div(..)));
            assert_eq!(b.kind, ExprKind::Quantity(5.0, Unit::Length(25.4)));
        }
        other => panic!("expected Div, got {other:?}"),
    }
    // A zero denominator stays a division, so the evaluator reports it.
    assert!(matches!(
        kind(entry("1/0\"", Length, false)),
        ExprKind::Div(..)
    ));
}

#[test]
fn mixed_number_with_space() {
    assert_eq!(kind(entry("9 1/2", Length, false)), ExprKind::Number(9.5));
    assert_eq!(
        kind(entry("9 1/2\"", Length, false)),
        ExprKind::Quantity(9.5, Unit::InchMark(1.0))
    );
    assert_eq!(
        kind(entry("9 1/2 in", Length, false)),
        ExprKind::Quantity(9.5, Unit::Length(25.4))
    );
    assert_eq!(
        kind(entry("-9 1/2", Length, false)),
        ExprKind::Neg(Box::new(Expr::new(ExprKind::Number(9.5), 1..6)))
    );
    // The fraction part must touch.
    assert!(parse_expr("9 1 / 2", ParseOptions::entry(Length, false)).is_err());
}

#[test]
fn dash_subtracts_unless_preference() {
    assert!(matches!(
        kind(entry("9-1/2", Length, false)),
        ExprKind::Sub(..)
    ));
    assert_eq!(kind(entry("9-1/2", Length, true)), ExprKind::Number(9.5));
    assert_eq!(
        kind(entry("9-1/2\"", Length, true)),
        ExprKind::Quantity(9.5, Unit::InchMark(1.0))
    );
    // A spaced dash subtracts even with the preference.
    assert!(matches!(
        kind(entry("9 - 1/2", Length, true)),
        ExprKind::Sub(..)
    ));
}

#[test]
fn feet_compound_forms() {
    assert_eq!(
        kind(entry("5'-9 1/2\"", Length, false)),
        ExprKind::Quantity(69.5, Unit::InchMark(1.0))
    );
    assert_eq!(
        kind(entry("5'9", Length, false)),
        ExprKind::Quantity(69.0, Unit::InchMark(1.0))
    );
    assert_eq!(
        kind(entry("5'9\"", Length, false)),
        ExprKind::Quantity(69.0, Unit::InchMark(1.0))
    );
    assert_eq!(
        kind(entry("5'-9\"", Length, false)),
        ExprKind::Quantity(69.0, Unit::InchMark(1.0))
    );
    assert_eq!(
        kind(entry("5' 9\"", Length, false)),
        ExprKind::Quantity(69.0, Unit::InchMark(1.0))
    );
    assert_eq!(
        kind(entry("5'-1/2\"", Length, false)),
        ExprKind::Quantity(60.5, Unit::InchMark(1.0))
    );
    assert_eq!(
        kind(entry("5'-9-1/2\"", Length, true)),
        ExprKind::Quantity(69.5, Unit::InchMark(1.0))
    );
    assert_eq!(
        kind(entry("5'", Length, false)),
        ExprKind::Quantity(5.0, Unit::InchMark(12.0))
    );
    assert_eq!(
        kind(entry("9\"", Length, false)),
        ExprKind::Quantity(9.0, Unit::InchMark(1.0))
    );
    // A spaced dash subtracts: 5' - 9" is 51 inches.
    match kind(entry("5' - 9\"", Length, false)) {
        ExprKind::Sub(a, b) => {
            assert_eq!(a.kind, ExprKind::Quantity(5.0, Unit::InchMark(12.0)));
            assert_eq!(b.kind, ExprKind::Quantity(9.0, Unit::InchMark(1.0)));
        }
        other => panic!("expected Sub, got {other:?}"),
    }
    // The dash must touch both the mark and the inch number.
    assert!(matches!(
        kind(entry("5' -9\"", Length, false)),
        ExprKind::Sub(..)
    ));
    assert!(matches!(
        kind(entry("5'- 9\"", Length, false)),
        ExprKind::Sub(..)
    ));
    // A number with a feet mark after the dash is a second feet value.
    assert!(matches!(
        kind(entry("5'-2'", Length, false)),
        ExprKind::Sub(..)
    ));
    // The span covers the whole compound.
    assert_eq!(entry("5'-9 1/2\"", Length, false).span, 0..9);
}

#[test]
fn dms_forms() {
    assert_eq!(
        kind(entry("45d30'15\"", Angle, false)),
        ExprKind::Quantity(45.0 + 30.0 / 60.0 + 15.0 / 3600.0, Unit::Angle(PI / 180.0))
    );
    assert_eq!(
        kind(entry("45°30'", Angle, false)),
        ExprKind::Quantity(45.5, Unit::Angle(PI / 180.0))
    );
    assert_eq!(
        kind(entry("45deg30'", Angle, false)),
        ExprKind::Quantity(45.5, Unit::Angle(PI / 180.0))
    );
    assert_eq!(
        kind(entry("45° 30' 15\"", Angle, false)),
        ExprKind::Quantity(45.0 + 30.0 / 60.0 + 15.0 / 3600.0, Unit::Angle(PI / 180.0))
    );
    assert_eq!(
        kind(entry("45°", Angle, false)),
        ExprKind::Quantity(45.0, Unit::Angle(PI / 180.0))
    );
    assert_eq!(
        kind(entry("30'", Angle, false)),
        ExprKind::Quantity(30.0, Unit::Angle(PI / 10_800.0))
    );
    assert_eq!(
        kind(entry("15\"", Angle, false)),
        ExprKind::Quantity(15.0, Unit::Angle(PI / 648_000.0))
    );
    // Minutes and seconds with no degrees give degrees.
    assert_eq!(
        kind(entry("30'15\"", Angle, false)),
        ExprKind::Quantity(30.0 / 60.0 + 15.0 / 3600.0, Unit::Angle(PI / 180.0))
    );
    // A spaced dash subtracts.
    assert!(matches!(
        kind(entry("45d - 30'", Angle, false)),
        ExprKind::Sub(..)
    ));
    // In the length table the degree sign is an angle (for `sin(30°)`),
    // but the short `d` is no unit.
    assert_eq!(
        kind(entry("45°", Length, false)),
        ExprKind::Quantity(45.0, Unit::Angle(PI / 180.0))
    );
    assert_eq!(
        entry_error("45d", Length),
        ParseErrorKind::UnknownUnit("d".into())
    );
}

#[test]
fn negative_compound_is_whole_negative() {
    match kind(entry("-5'-6\"", Length, false)) {
        ExprKind::Neg(inner) => {
            assert_eq!(inner.kind, ExprKind::Quantity(66.0, Unit::InchMark(1.0)))
        }
        other => panic!("expected Neg, got {other:?}"),
    }
}

#[test]
fn unit_names_ignore_case_and_name_typos() {
    assert_eq!(
        kind(entry("2MM", Length, false)),
        ExprKind::Quantity(2.0, Unit::Length(1.0))
    );
    assert_eq!(
        kind(entry("2 m", Length, false)),
        ExprKind::Quantity(2.0, Unit::Length(1000.0))
    );
    assert_eq!(
        entry_error("2mn", Length),
        ParseErrorKind::UnknownUnit("mn".into())
    );
    assert_eq!(
        entry_error("1/2mn", Length),
        ParseErrorKind::UnknownUnit("mn".into())
    );
    // A unit name after a number ends at its first digit.
    assert_eq!(
        entry_error("2mm3", Length),
        ParseErrorKind::UnexpectedToken(TokKind::Number(3.0))
    );
}

#[test]
fn quotes_mean_minutes_only_in_angle_table() {
    assert_eq!(
        kind(entry("5'", Angle, false)),
        ExprKind::Quantity(5.0, Unit::Angle(PI / 10_800.0))
    );
    assert_eq!(
        kind(entry("5'", Length, false)),
        ExprKind::Quantity(5.0, Unit::InchMark(12.0))
    );
}

#[test]
fn existing_presets_do_not_see_entry_notation() {
    assert_eq!(
        parse_expr("45°", ParseOptions::DYNAMIC_INPUT)
            .unwrap_err()
            .kind,
        ParseErrorKind::Lex(LexErrorKind::UnexpectedChar('°'))
    );
    assert_eq!(
        parse_expr("2m", ParseOptions::DYNAMIC_INPUT)
            .unwrap_err()
            .kind,
        ParseErrorKind::UnexpectedToken(TokKind::Ident("m".into()))
    );
    assert!(matches!(
        parse_expr("2'9\"", ParseOptions::CALC).unwrap().kind,
        ExprKind::Add(..)
    ));
    // Outside entry mode an identifier after a number keeps its digits.
    assert_eq!(
        parse_expr("2mm3", ParseOptions::CALC).unwrap_err().kind,
        ParseErrorKind::UnknownUnit("mm3".into())
    );
}

#[test]
fn describe_tokens() {
    assert_eq!(TokKind::Degree.describe(), "°");
    assert_eq!(TokKind::Feet.describe(), "'");
    assert_eq!(TokKind::Inches.describe(), "\"");
    assert_eq!(TokKind::Number(2.5).describe(), "2.5");
    assert_eq!(TokKind::Ident("mm".into()).describe(), "mm");
    assert_eq!(TokKind::Var("x".into()).describe(), "$x");
    assert_eq!(TokKind::Percent.describe(), "%");
    assert_eq!(TokKind::Eq.describe(), "=");
}

#[test]
fn spaced_dash_does_not_join_a_fraction() {
    // Only a dash that touches the whole number joins `9-1/2`.
    assert_eq!(
        kind(entry("9-1/2\"", Length, true)),
        ExprKind::Quantity(9.5, Unit::InchMark(1.0))
    );
    assert!(matches!(
        kind(entry("9 -1/2\"", Length, true)),
        ExprKind::Sub(..)
    ));
    assert!(matches!(
        kind(entry("9 - 1/2\"", Length, true)),
        ExprKind::Sub(..)
    ));
}

#[test]
fn stray_name_after_space_is_not_an_unknown_unit() {
    assert_eq!(
        entry_error("2x", Length),
        ParseErrorKind::UnknownUnit("x".into())
    );
    assert!(!matches!(
        entry_error("2 x", Length),
        ParseErrorKind::UnknownUnit(_)
    ));
}

#[test]
fn degrees_minutes_seconds_after_other_tokens() {
    // The mark scan starts at a token position other than 0 and 2.
    let sum = |text: &str| match kind(entry(text, Angle, false)) {
        ExprKind::Add(_, b) => b.kind,
        other => panic!("{text:?} gives {other:?}"),
    };
    assert_eq!(
        sum("1 + 45d30'"),
        ExprKind::Quantity(45.5, Unit::Angle(PI / 180.0))
    );
    match sum("1 + 45d30'15\"") {
        ExprKind::Quantity(v, _) => assert!((v - (45.0 + 0.5 + 15.0 / 3600.0)).abs() < 1e-12),
        other => panic!("{other:?}"),
    }
    match sum("1 + 30'15\"") {
        ExprKind::Quantity(v, _) => assert!((v - (0.5 + 15.0 / 3600.0)).abs() < 1e-12),
        other => panic!("{other:?}"),
    }
}

#[test]
fn integer_check_without_source_text() {
    // With no source text a whole, finite value counts as an integer.
    let parse = |text: &str| {
        let tokens = crate::tokenize(text, ParseOptions::entry(Length, false).lex).unwrap();
        match crate::parse_tokens_statement(&tokens, text.len(), ParseOptions::entry(Length, false))
            .unwrap()
        {
            crate::Statement::Expr(e) => e.kind,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(parse("1/2\""), ExprKind::Quantity(0.5, Unit::InchMark(1.0)));
    assert!(matches!(parse("1.5/2\""), ExprKind::Div(..)));
    assert!(matches!(parse("1/2.5\""), ExprKind::Div(..)));
}

#[test]
fn mixed_number_needs_a_space() {
    // The lexer never gives two touching numbers, so build the tokens:
    // `9` and `1` touch, then `/2`. Without a space there is no mixed number.
    let num = |n: f64, span: std::ops::Range<usize>| crate::Token {
        kind: TokKind::Number(n),
        span,
    };
    let tokens = [
        num(9.0, 0..1),
        num(1.0, 1..2),
        crate::Token {
            kind: TokKind::Slash,
            span: 2..3,
        },
        num(2.0, 3..4),
    ];
    let result = crate::parse_tokens_statement(&tokens, 4, ParseOptions::entry(Length, false));
    assert!(result.is_err(), "{result:?}");
    // The same tokens with a gap between `9` and `1` are `9 1/2`.
    let tokens = [
        num(9.0, 0..1),
        num(1.0, 2..3),
        crate::Token {
            kind: TokKind::Slash,
            span: 3..4,
        },
        num(2.0, 4..5),
    ];
    match crate::parse_tokens_statement(&tokens, 5, ParseOptions::entry(Length, false)).unwrap() {
        crate::Statement::Expr(e) => assert_eq!(e.kind, ExprKind::Number(9.5)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn fraction_before_a_slash_chain_is_not_a_mixed_number() {
    // `9 1/2/3"`: the `1/2` is followed by a touching `/`, so it is a
    // division chain and no mixed number: the stray `1` is an error.
    assert!(matches!(
        entry_error("9 1/2/3\"", Length),
        ParseErrorKind::UnexpectedToken(_)
    ));
}
