//! Who is to blame when the network disagrees: each link, and then each body,
//! is left out in turn. Nothing is left out for good here; the user decides.

use rayon::prelude::*;

use super::network::{solve, Control, Limits, Link, Solution};
use crate::math::Vec3;

/// What leaving things out has shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Blame {
    /// Without any one of these links the rest agrees. One alone is the
    /// likely mistake; of several the network cannot tell which.
    pub links: Vec<usize>,
    /// The same for the controls.
    pub controls: Vec<usize>,
    /// Without all the links of one of these bodies the rest agrees. Only
    /// looked for when no single link or control explains it.
    pub bodies: Vec<usize>,
}

fn without<T: Clone>(all: &[T], keep: impl Fn(usize, &T) -> bool) -> Vec<T> {
    all.iter().enumerate().filter(|(k, item)| keep(*k, item)).map(|(_, item)| item.clone()).collect()
}

pub(crate) fn blame(centres: &[Vec3], links: &[Link], controls: &[Control], limits: &Limits, solution: &Solution) -> Blame {
    if solution.agrees() {
        return Blame::default();
    }
    let fine = |links: &[Link], controls: &[Control]| solve(centres, links, controls, limits).is_some_and(|s| s.agrees());
    // one that agrees by itself cannot be the only mistake
    let odd = |ratio: f64| ratio > limits.clear_factor;
    let all_links: Vec<usize> = (0..links.len()).filter(|&k| odd(solution.links[k].ratio)).collect();
    let all_controls: Vec<usize> = (0..controls.len()).filter(|&k| odd(solution.controls[k].ratio)).collect();
    let bad_links: Vec<usize> =
        all_links.into_par_iter().filter(|&k| fine(&without(links, |i, _| i != k), controls)).collect();
    let bad_controls: Vec<usize> =
        all_controls.into_par_iter().filter(|&k| fine(links, &without(controls, |i, _| i != k))).collect();
    let mut out = Blame { links: bad_links, controls: bad_controls, bodies: Vec::new() };
    if out.links.is_empty() && out.controls.is_empty() {
        out.bodies = (0..centres.len())
            .into_par_iter()
            .filter(|&body| {
                let here = Some(body);
                fine(&without(links, |_, l| l.a != here && l.b != here), &without(controls, |_, c| c.body != here))
            })
            .collect();
    }
    out
}

/// Which clouds of a group are out, seen from the links inside it: `good` and
/// `bad` pairs of clouds, out of `count`. The clouds that agree with each
/// other are put together; when one such part is larger than all others, the
/// clouds of the others are out.
pub(crate) fn out_of_group(count: usize, good: &[(usize, usize)], bad: &[(usize, usize)]) -> Option<Vec<usize>> {
    let mut part: Vec<usize> = (0..count).collect();
    // so few clouds that going through them again and again costs nothing
    let mut changed = true;
    while changed {
        changed = false;
        for &(a, b) in good {
            let least = part[a].min(part[b]);
            changed |= part[a] != least || part[b] != least;
            part[a] = least;
            part[b] = least;
        }
    }
    let size = |p: usize| part.iter().filter(|q| **q == p).count();
    let named: Vec<usize> = {
        let mut named: Vec<usize> = bad.iter().flat_map(|(a, b)| [part[*a], part[*b]]).collect();
        named.sort_unstable();
        named.dedup();
        named
    };
    let largest = named.iter().copied().max_by_key(|p| size(*p))?;
    if named.iter().any(|p| *p != largest && size(*p) == size(largest)) {
        return None;
    }
    let out: Vec<usize> = (0..count).filter(|c| part[*c] != largest && named.contains(&part[*c])).collect();
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::out_of_group;

    #[test]
    fn the_station_that_agrees_with_nobody_is_out() {
        let good = [(0, 1), (1, 2), (0, 2)];
        assert_eq!(out_of_group(4, &good, &[(2, 3), (1, 3)]), Some(vec![3]));
        // two against two: nobody can say
        assert_eq!(out_of_group(4, &[(0, 1), (2, 3)], &[(1, 2)]), None);
        // a cloud with no link that was checked is not accused
        assert_eq!(out_of_group(5, &good, &[(2, 3)]), Some(vec![3]));
        // a bad link between two that others hold together: no cloud is out
        assert_eq!(out_of_group(3, &[(0, 1), (1, 2)], &[(0, 2)]), None);
    }
}
