//! Boxes in a tree, each with a number. A question goes past those that lie elsewhere, and
//! at once past all that have too high a number.

/// From where to where something reaches, along each of `N` ways.
pub(super) type Reach<const N: usize> = [[f64; N]; 2];

/// What a box around nothing yet reaches.
pub(super) const fn nothing<const N: usize>() -> Reach<N> {
    [[f64::INFINITY; N], [f64::NEG_INFINITY; N]]
}

pub(super) struct NumberedBoxes<const N: usize> {
    /// The box around each node. The root is the first, the two under node `i` are
    /// `2 * i + 1` and `2 * i + 2`, and the last ones are the boxes.
    around: Vec<Reach<N>>,
    /// The least number under each node.
    least: Vec<u32>,
    /// Which box each of the last nodes is, and which node each box is.
    boxes: Vec<usize>,
    nodes: Vec<usize>,
}

impl<const N: usize> NumberedBoxes<N> {
    /// All with the number 0.
    pub fn new(boxes: &[Reach<N>]) -> Self {
        let count = boxes.len();
        let mut under = vec![1_usize; (2 * count).saturating_sub(1)];
        for node in (0..count.saturating_sub(1)).rev() {
            under[node] = under[2 * node + 1] + under[2 * node + 2];
        }
        let mut tree = Self {
            around: vec![nothing(); under.len()],
            least: vec![0; under.len()],
            boxes: vec![0; count],
            nodes: vec![0; count],
        };
        let mut order: Vec<usize> = (0..count).collect();
        let mut open: Vec<(usize, usize)> = (count > 0).then_some((0, 0)).into_iter().collect();
        while let Some((node, first)) = open.pop() {
            let own = &mut order[first..first + under[node]];
            let mut middles = nothing::<N>();
            for one in own.iter() {
                let [lo, hi] = boxes[*one];
                let around = &mut tree.around[node];
                for way in 0..N {
                    around[0][way] = around[0][way].min(lo[way]);
                    around[1][way] = around[1][way].max(hi[way]);
                    let middle = lo[way] + hi[way];
                    middles[0][way] = middles[0][way].min(middle);
                    middles[1][way] = middles[1][way].max(middle);
                }
            }
            if node + 1 >= count {
                tree.boxes[node + 1 - count] = own[0];
                tree.nodes[own[0]] = node;
                continue;
            }
            // Halved along the way they are spread the most.
            let spread = |way: &usize| middles[1][*way] - middles[0][*way];
            let along = (0..N).max_by(|a, b| spread(a).total_cmp(&spread(b))).unwrap_or(0);
            let middle = |one: &usize| boxes[*one][0][along] + boxes[*one][1][along];
            let half = under[2 * node + 1];
            own.select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)));
            open.extend([(2 * node + 1, first), (2 * node + 2, first + half)]);
        }
        tree
    }

    /// Gives each box the number that `number` has for it.
    pub fn number(&mut self, number: impl Fn(usize) -> u32) {
        let first = self.around.len() - self.boxes.len();
        for (node, one) in self.boxes.iter().enumerate() {
            self.least[first + node] = number(*one);
        }
        for node in (0..first).rev() {
            self.least[node] = self.least[2 * node + 1].min(self.least[2 * node + 2]);
        }
    }

    /// Gives one of them another number.
    pub fn renumber(&mut self, one: usize, number: u32) {
        let mut node = self.nodes[one];
        self.least[node] = number;
        while node > 0 {
            node = (node - 1) / 2;
            let least = self.least[2 * node + 1].min(self.least[2 * node + 2]);
            if self.least[node] == least {
                return;
            }
            self.least[node] = least;
        }
    }

    /// Gives `each` the boxes with a number under `below` that `meets`, which is asked of
    /// what they lie in too.
    pub fn search(
        &self,
        below: u32,
        meets: impl Fn(&Reach<N>) -> bool,
        mut each: impl FnMut(usize),
    ) {
        let first = self.around.len() - self.boxes.len();
        let mut open: Vec<usize> = (!self.boxes.is_empty()).then_some(0).into_iter().collect();
        while let Some(node) = open.pop() {
            if self.least[node] >= below || !meets(&self.around[node]) {
                continue;
            }
            match node.checked_sub(first) {
                Some(last) => each(self.boxes[last]),
                None => open.extend([2 * node + 2, 2 * node + 1]),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the boxes and their numbers, a question finds the same as looking at all.
    #[test]
    fn a_question_finds_what_looking_at_all_does() {
        for count in [0_usize, 1, 2, 3, 7, 64, 101] {
            let place = |i: usize, k: usize| ((i * 7919 + k * 104_729) % 997) as f64 / 10.0;
            let boxes: Vec<Reach<4>> = (0..count)
                .map(|i| {
                    let lo = [1, 2, 3, 4].map(|k| place(i, k));
                    let size = |way: usize| 0.1 * place(i, way + 5);
                    [lo, std::array::from_fn(|way| lo[way] + size(way))]
                })
                .collect();
            let mut tree = NumberedBoxes::new(&boxes);
            let mut numbers: Vec<u32> = (0..count).map(|i| (i * 31 % 17) as u32).collect();
            tree.number(|one| numbers[one]);
            for step in 0..40 {
                if count > 0 {
                    let one = step * 13 % count;
                    numbers[one] = (step * 5 % 23) as u32;
                    tree.renumber(one, numbers[one]);
                }
                let from = [9, 10, 11, 12].map(|k| 0.7 * place(step, k));
                let meets = |[lo, hi]: &Reach<4>| {
                    (0..4).all(|way| lo[way] <= from[way] + 30.0 && hi[way] >= from[way])
                };
                let mut found = Vec::new();
                tree.search(9, meets, |one| found.push(one));
                found.sort_unstable();
                let all: Vec<usize> = (0..count)
                    .filter(|one| numbers[*one] < 9 && meets(&boxes[*one]))
                    .collect();
                assert_eq!(found, all, "{count} boxes, step {step}");
            }
        }
    }
}
