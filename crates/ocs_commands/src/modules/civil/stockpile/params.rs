//! The typed sizes, distances and thresholds of the stockpile work.
//!
//! No number is fixed in the code. Every height, area, distance and limit
//! has its own type, so a caller always says what the number means and the
//! example numbers stand only in the tests.

/// A distance or a size that has to be positive.
macro_rules! positive {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Copy, Clone, Debug, PartialEq)]
        pub struct $name(f64);

        impl $name {
            /// # Panics
            /// Panics when the value is zero, negative or not a number.
            pub fn new(value: f64) -> Self {
                assert!(
                    value.is_finite() && value > 0.0,
                    "{} has to be a positive number",
                    stringify!($name)
                );
                Self(value)
            }

            /// The value in the units of the drawing.
            pub fn get(self) -> f64 {
                self.0
            }
        }
    };
}

positive!(
    PileMinHeight,
    "The height above the base a part of the ground has to stand to be a pile."
);
positive!(PileMinArea, "The smallest area a pile may have.");
positive!(
    ToeTolerance,
    "How far above the base the ground has to leave it before the toe is there."
);
positive!(
    GridSpacing,
    "The step of the grid the volume is measured on when the exact overlay does not fit."
);
positive!(
    MetresPerUnit,
    "How many metres one unit of the drawing is."
);
