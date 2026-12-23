//! Typed sizes, counts and limits.
//!
//! The numbers that change from project to project are never kept in the
//! code. Each one gets its own type, so the meaning of a value is visible at
//! the place where it is used.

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

            /// The value in drawing units.
            pub fn get(self) -> f64 {
                self.0
            }
        }
    };
}

/// A distance or a size that may be zero.
macro_rules! non_negative {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Copy, Clone, Debug, PartialEq)]
        pub struct $name(f64);

        impl $name {
            /// # Panics
            /// Panics when the value is negative or not a number.
            pub fn new(value: f64) -> Self {
                assert!(
                    value.is_finite() && value >= 0.0,
                    "{} has to be a number of zero or more",
                    stringify!($name)
                );
                Self(value)
            }

            /// The value in drawing units.
            pub fn get(self) -> f64 {
                self.0
            }
        }
    };
}

/// A number of items that has to be one or more.
macro_rules! count {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Copy, Clone, Debug, PartialEq, Eq)]
        pub struct $name(usize);

        impl $name {
            /// # Panics
            /// Panics when the count is zero.
            pub fn new(value: usize) -> Self {
                assert!(value > 0, "{} has to be one or more", stringify!($name));
                Self(value)
            }

            /// The number of items.
            pub fn get(self) -> usize {
                self.0
            }
        }
    };
}

positive!(CellSize, "The width of a cell in a grid.");
positive!(Radius, "A radius around a point.");
positive!(SigmaMultiple, "How many standard deviations a point may sit from the pack.");
positive!(ClothResolution, "The distance between two neighbouring cloth nodes.");
positive!(ClothThreshold, "How close a point must be to the cloth to count as ground.");
positive!(ClothSearchRadius, "The radius in which points hold up a cloth node.");
positive!(ClothStep, "How far the cloth falls in one iteration.");
positive!(BuildingFlatness, "The largest distance a point may keep from the fitted plane.");
positive!(MaxGroundSlope, "The steepest slope the ground may have, as a rise over a run.");
positive!(
    ClothSupportRadius,
    "The radius in which the ground holds up a point."
);
positive!(BuildingMinSize, "The smallest size a fitted plane may have.");

non_negative!(ClothMargin, "The clearance between the cloth and the cloud when it starts.");
non_negative!(
    ClothHeightDifference,
    "The height difference two neighbouring cloth particles may have."
);
non_negative!(NoiseLowMargin, "How far below the ground a point must sit to count as low noise.");
non_negative!(NoiseHighMargin, "How far above the ground a point must sit to count as high noise.");
non_negative!(NoiseDrop, "How far below its neighbours a point must sit to count as a low outlier.");
non_negative!(BuildingMinHeight, "The height above ground where the building search starts.");

count!(NeighbourCount, "How many neighbours a point is compared with.");
count!(ClothIterations, "How many times the cloth is simulated.");
count!(ClothMinPoints, "How many ground points a slope fit needs.");
count!(ClothFitPasses, "How many times the slope fit is repeated.");
count!(NoiseRounds, "How many times the outlier search throws away the worst points.");
count!(BuildingMinPoints, "The smallest number of points a fitted plane needs.");

/// A number of neighbours that may be zero.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MinNeighbours(usize);

impl MinNeighbours {
    /// A number of neighbours, zero allowed.
    pub fn new(value: usize) -> Self {
        Self(value)
    }

    /// The number of neighbours.
    pub fn get(self) -> usize {
        self.0
    }
}

/// How stiff the cloth is, from 0 (loose) to 1 (stiff).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ClothRigidness(f64);

impl ClothRigidness {
    /// # Panics
    /// Panics when the value is not between 0 and 1.
    pub fn new(value: f64) -> Self {
        assert!(
            value.is_finite() && (0.0..=1.0).contains(&value),
            "cloth rigidness has to be between 0 and 1"
        );
        Self(value)
    }

    /// The value from 0 to 1.
    pub fn get(self) -> f64 {
        self.0
    }
}
