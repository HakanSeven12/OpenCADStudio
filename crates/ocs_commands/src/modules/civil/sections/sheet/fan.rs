//! Texts that would touch are moved apart, as little as they can be, in
//! their own order; a leader line then joins each to where it belongs.

/// Where the texts went.
#[derive(Clone, Debug, PartialEq)]
pub struct Fanned {
    pub at: Vec<f64>,
    /// False when there is less room than the texts need: they are then
    /// spread evenly over the room and come closer than `spacing`.
    pub fits: bool,
}

/// Spreads the points `wanted` (in increasing order) so that each is at
/// least `spacing` from the next, staying between `low` and `high`. Moved
/// points form groups centred on where their members wanted to be.
pub fn fan(wanted: &[f64], spacing: f64, low: f64, high: f64) -> Fanned {
    let n = wanted.len();
    if n == 0 {
        return Fanned { at: Vec::new(), fits: true };
    }
    if (n - 1) as f64 * spacing > high - low + 1e-9 {
        let step = if n > 1 { (high - low) / (n - 1) as f64 } else { 0.0 };
        let at = (0..n).map(|i| if n > 1 { low + step * i as f64 } else { (low + high) / 2.0 }).collect();
        return Fanned { at, fits: false };
    }
    // Groups: first member, members, left end.
    let mut groups: Vec<(usize, usize, f64)> = Vec::new();
    let place = |first: usize, count: usize| {
        let mean = (first..first + count).map(|j| wanted[j] - (j - first) as f64 * spacing).sum::<f64>() / count as f64;
        mean.clamp(low, high - (count - 1) as f64 * spacing)
    };
    for (i, _) in wanted.iter().enumerate() {
        groups.push((i, 1, place(i, 1)));
        while groups.len() > 1 {
            let (f1, c1, l1) = groups[groups.len() - 2];
            let (_, c2, l2) = groups[groups.len() - 1];
            if l1 + c1 as f64 * spacing <= l2 + 1e-12 {
                break;
            }
            groups.truncate(groups.len() - 2);
            groups.push((f1, c1 + c2, place(f1, c1 + c2)));
        }
    }
    let mut at = Vec::with_capacity(n);
    for (_, count, left) in groups {
        at.extend((0..count).map(|k| left + k as f64 * spacing));
    }
    Fanned { at, fits: true }
}
