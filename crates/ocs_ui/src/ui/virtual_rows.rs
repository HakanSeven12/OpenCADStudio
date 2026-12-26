use iced::advanced::widget::{tree, Tree};
use std::collections::HashMap;
use std::ops::Range;

pub(super) fn visible_range(count: usize, offset: f32, height: f32, row_h: f32) -> Range<usize> {
    const OVERSCAN: usize = 3;
    if height <= 0.0 {
        return 0..0;
    }
    let offset = offset.clamp(0.0, (count as f32 * row_h - height).max(0.0));
    let first = (offset / row_h).floor() as usize;
    let end = ((offset + height) / row_h).ceil() as usize;
    first.saturating_sub(OVERSCAN)..count.min(end.saturating_add(OVERSCAN))
}

/// Keep focus and mouse presses with the layer that owns them when the window moves.
pub(super) struct RowKeys(Vec<String>);

impl RowKeys {
    pub(super) fn state<'a>(keys: impl Iterator<Item = &'a str>) -> tree::State {
        tree::State::new(Self(keys.map(str::to_owned).collect()))
    }

    pub(super) fn reconcile<'a>(tree: &mut Tree, keys: impl Iterator<Item = &'a str> + Clone) {
        let previous = &mut tree.state.downcast_mut::<Self>().0;
        if keys.clone().eq(previous.iter().map(String::as_str)) {
            return;
        }
        let mut retained: HashMap<_, _> = previous.drain(..).zip(tree.children.drain(..)).collect();
        for name in keys {
            let (key, child) = retained
                .remove_entry(name)
                .unwrap_or_else(|| (name.to_owned(), Tree::empty()));
            previous.push(key);
            tree.children.push(child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_cover_partial_edges_and_clamp_after_filtering() {
        assert_eq!(visible_range(0, 0.0, 420.0, 26.0), 0..0);
        assert_eq!(visible_range(21_036, 0.0, 420.0, 26.0), 0..20);
        assert_eq!(visible_range(21_036, 284.0, 420.0, 26.0), 7..31);
        assert_eq!(visible_range(21_036, f32::MAX, 420.0, 26.0), 21_016..21_036);
        assert_eq!(visible_range(3, 10_000.0, 78.0, 26.0), 0..3);
    }

    #[test]
    fn a_press_stays_with_its_layer_as_the_window_moves() {
        let mut tree = Tree::empty();
        tree.state = RowKeys::state(["Layer A", "Layer B"].into_iter());
        let mut pressed = Tree::empty();
        pressed.state = tree::State::new(true);
        tree.children = vec![Tree::empty(), pressed];

        RowKeys::reconcile(&mut tree, ["Layer B", "Layer C"].into_iter());
        assert_eq!(tree.children.len(), 2);
        assert!(*tree.children[0].state.downcast_ref::<bool>());
        assert!(matches!(tree.children[1].state, tree::State::None));
    }
}
