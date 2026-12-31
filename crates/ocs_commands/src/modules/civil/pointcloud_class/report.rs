//! A report of the classes, the settings and the time taken.

use super::points::Class;
use super::raised::Patch;
use std::time::Duration;

/// What the work did.
#[derive(Clone, Debug)]
pub struct Report {
    /// The number of points that were worked on.
    pub points: usize,
    /// How many points each class holds.
    pub counts: Vec<(Class, usize)>,
    /// The settings that were used, one line each.
    pub settings: Vec<(String, String)>,
    /// The patches on steep sides to look at, the largest first.
    pub raised: Vec<Patch>,
    /// How long the work took.
    pub elapsed: Duration,
}

impl Report {
    /// A report with no classes yet.
    pub fn new(points: usize, settings: Vec<(String, String)>, elapsed: Duration) -> Self {
        Self {
            points,
            counts: Vec::new(),
            settings,
            raised: Vec::new(),
            elapsed,
        }
    }

    /// The number of points in each class.
    pub fn count_classes(points: &[super::points::Point]) -> Vec<(Class, usize)> {
        let mut counts: Vec<(Class, usize)> = Vec::new();
        for class in [
            Class::Unclassified,
            Class::Ground,
            Class::Low,
            Class::Medium,
            Class::High,
            Class::Building,
            Class::LowNoise,
            Class::HighNoise,
        ] {
            let count = points.iter().filter(|p| p.class == class).count();
            counts.push((class, count));
        }
        counts
    }

    /// The report as plain text.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.push_str("point cloud report
");
        out.push_str(&format!("  points        {}\n", self.points));
        out.push_str(&format!("  time          {:.3} s\n", self.elapsed.as_secs_f64()));
        out.push_str("  classes\n");
        for (class, count) in &self.counts {
            out.push_str(&format!("    {:<22}{}\n", class.name(), count));
        }
        for (title, raised) in [("taken for buildings, walls all round", true), ("kept as ground, walls up to the edge of the cloud", false)] {
            let patches: Vec<&Patch> = self.raised.iter().filter(|patch| patch.out == raised).collect();
            if patches.is_empty() {
                continue;
            }
            out.push_str(&format!("  {title}\n"));
            for Patch { middle, size, height, .. } in patches {
                out.push_str(&format!("    {:.1} x {:.1}, {:.1} high, at {:.1}, {:.1}\n", size[0], size[1], height, middle[0], middle[1]));
            }
        }
        out.push_str("  settings\n");
        for (name, value) in &self.settings {
            out.push_str(&format!("    {:<22}{}\n", name, value));
        }
        out
    }

    /// The report as comma separated values.
    pub fn to_csv(&self) -> String {
        let mut out = String::from("kind,name,value\n");
        out.push_str(&format!("points,total,{}\n", self.points));
        for (class, count) in &self.counts {
            out.push_str(&format!("class,{},{}\n", class.name(), count));
        }
        out.push_str(&format!(
            "time,elapsed_seconds,{:.6}\n",
            self.elapsed.as_secs_f64()
        ));
        for (k, Patch { middle, size, height, out: taken }) in self.raised.iter().enumerate() {
            let kind = if *taken { "raised_building" } else { "raised_ground" };
            for (name, value) in [("e", middle[0]), ("n", middle[1]), ("size_e", size[0]), ("size_n", size[1]), ("height", *height)] {
                out.push_str(&format!("{kind},{}_{name},{value:.3}\n", k + 1));
            }
        }
        for (name, value) in &self.settings {
            out.push_str(&format!("setting,{},{}\n", name, value));
        }
        out
    }
}
