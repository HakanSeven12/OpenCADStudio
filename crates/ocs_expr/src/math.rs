//! Shared scalar math and trigonometric function library.

use crate::units::AngleMode;

/// Error returned when calling a scalar built-in math function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MathError {
    UnknownFunction,
    WrongArgCount {
        expected: &'static str,
        found: usize,
    },
}

fn arity(args: &[f64], range: std::ops::RangeInclusive<usize>, expected: &'static str) -> Result<(), MathError> {
    if range.contains(&args.len()) {
        Ok(())
    } else {
        Err(MathError::WrongArgCount {
            expected,
            found: args.len(),
        })
    }
}

/// Every built-in scalar math/trig function name (lowercase).
pub const MATH_FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "sec", "csc", "cot", "asec", "acsc",
    "acot", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh", "sqrt", "cbrt", "root", "abs",
    "round", "floor", "ceil", "fact", "ln", "log", "logb", "exp", "pow", "min", "max", "d2r",
    "r2d",
];

/// Returns `true` if `name` (case-insensitive) is a built-in scalar math function.
pub fn is_math_function(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    MATH_FUNCTIONS.contains(&lower.as_str())
}

/// Evaluates a standard scalar math/trig function (case-insensitive).
///
/// Trig functions respect `mode`; hyperbolic functions always take and return
/// plain numbers.
pub fn eval_math(name: &str, args: &[f64], mode: AngleMode) -> Result<f64, MathError> {
    let lower = name.to_ascii_lowercase();
    let unary = |f: fn(f64) -> f64| -> Result<f64, MathError> {
        arity(args, 1..=1, "1")?;
        Ok(f(args[0]))
    };

    match lower.as_str() {
        "sin" | "cos" | "tan" | "sec" | "csc" | "cot" => {
            arity(args, 1..=1, "1")?;
            let a = mode.to_radians(args[0]);
            Ok(match lower.as_str() {
                "sin" => a.sin(),
                "cos" => a.cos(),
                "tan" => a.tan(),
                "sec" => 1.0 / a.cos(),
                "csc" => 1.0 / a.sin(),
                _ => 1.0 / a.tan(),
            })
        }
        "asin" | "acos" | "atan" | "asec" | "acsc" | "acot" => {
            arity(args, 1..=1, "1")?;
            let x = args[0];
            let a = match lower.as_str() {
                "asin" => x.asin(),
                "acos" => x.acos(),
                "atan" => x.atan(),
                "asec" => (1.0 / x).acos(),
                "acsc" => (1.0 / x).asin(),
                // acot(0) is a quarter turn, from either side.
                _ if x == 0.0 => std::f64::consts::FRAC_PI_2,
                _ => (1.0 / x).atan(),
            };
            Ok(mode.radians_to_mode(a))
        }
        "atan2" => {
            arity(args, 2..=2, "2")?;
            Ok(mode.radians_to_mode(args[0].atan2(args[1])))
        }
        "sinh" => unary(f64::sinh),
        "cosh" => unary(f64::cosh),
        "tanh" => unary(f64::tanh),
        "asinh" => unary(f64::asinh),
        "acosh" => unary(f64::acosh),
        "atanh" => unary(f64::atanh),
        "sqrt" => unary(f64::sqrt),
        "cbrt" => unary(f64::cbrt),
        "root" => {
            arity(args, 2..=2, "2")?;
            Ok(nth_root(args[0], args[1]))
        }
        "abs" => unary(f64::abs),
        "floor" => unary(f64::floor),
        "ceil" => unary(f64::ceil),
        "round" => {
            arity(args, 1..=2, "1-2")?;
            let x = args[0];
            if args.len() == 1 {
                Ok(x.round())
            } else {
                let places = args[1].round().clamp(-15.0, 15.0);
                let scale = 10f64.powf(places);
                Ok((x * scale).round() / scale)
            }
        }
        "fact" => unary(factorial),
        "ln" => unary(f64::ln),
        "log" => unary(f64::log10),
        "logb" => {
            arity(args, 2..=2, "2")?;
            Ok(args[0].ln() / args[1].ln())
        }
        "exp" => unary(f64::exp),
        "pow" => {
            arity(args, 2..=2, "2")?;
            Ok(args[0].powf(args[1]))
        }
        "min" | "max" => {
            arity(args, 1..=usize::MAX, "1+")?;
            let mut best = args[0];
            for &x in &args[1..] {
                best = if lower == "min" {
                    best.min(x)
                } else {
                    best.max(x)
                };
            }
            Ok(best)
        }
        "d2r" => unary(f64::to_radians),
        "r2d" => unary(f64::to_degrees),
        _ => Err(MathError::UnknownFunction),
    }
}

/// `n!` for whole numbers `0..=170` (`171!` overflows); anything else returns `NaN`.
pub fn factorial(n: f64) -> f64 {
    if n < 0.0 || n.fract() != 0.0 || n > 170.0 {
        return f64::NAN;
    }
    (1..=n as u32).map(f64::from).product()
}

/// The `n`-th root of `x`; a negative `x` has one only for odd whole `n`.
pub fn nth_root(x: f64, n: f64) -> f64 {
    if n == 0.0 {
        return f64::NAN;
    }
    let odd = n.fract() == 0.0 && n.rem_euclid(2.0) == 1.0;
    if x < 0.0 && odd {
        -(-x).powf(1.0 / n)
    } else {
        x.powf(1.0 / n)
    }
}
