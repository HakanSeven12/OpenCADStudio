//! Which layout tabs of a drawing are selected, and how a click changes that.

/// The selected layouts of one drawing, by name. Model is never one of them.
/// It is not saved and no undo step holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayoutSelection {
    selected: Vec<String>,
    /// Where a range starts: the tab last clicked, or last added.
    anchor: Option<String>,
}

impl LayoutSelection {
    /// Ctrl+click: adds `name`, or takes it out. `paper`: the layouts in tab
    /// order, without Model. `current`: the open layout.
    ///
    /// The first one takes the open layout along: its tab looks selected as
    /// it is, and the user means it too.
    pub fn toggle(&mut self, name: &str, paper: &[String], current: &str) {
        let has = |name: &str| paper.iter().any(|layout| layout == name);
        if !has(name) {
            return;
        }
        if self.contains(name) {
            self.selected.retain(|selected| selected != name);
            return;
        }
        if self.selected.is_empty() && current != name && has(current) {
            self.selected.push(current.to_string());
        }
        self.selected.push(name.to_string());
        self.anchor = Some(name.to_string());
    }

    /// Shift+click: selects the tabs from the anchor to `name`.
    /// The anchor stays, so the next one starts there again.
    pub fn extend_to(&mut self, name: &str, paper: &[String], current: &str) {
        let place = |name: &str| paper.iter().position(|layout| layout == name);
        let Some(to) = place(name) else {
            return;
        };
        // From Model, which is left of them all, the range starts at the first.
        let from = self
            .anchor
            .as_deref()
            .and_then(place)
            .or_else(|| place(current))
            .unwrap_or(0);
        self.anchor = Some(paper[from].clone());
        self.selected = paper[from.min(to)..=from.max(to)].to_vec();
    }

    /// A plain click: nothing is selected, and the next range starts there.
    pub fn reset_to(&mut self, name: &str) {
        self.selected.clear();
        self.anchor = Some(name.to_string());
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.selected.iter().any(|selected| selected == name)
    }

    /// The selected layouts in tab order.
    pub fn names(&self, paper: &[String]) -> Vec<String> {
        paper
            .iter()
            .filter(|name| self.contains(name))
            .cloned()
            .collect()
    }

    /// Drops what the drawing no longer has.
    pub fn retain(&mut self, paper: &[String]) {
        self.selected.retain(|name| paper.contains(name));
        self.anchor.take_if(|name| !paper.contains(name));
    }
}

#[cfg(test)]
mod tests {
    use super::LayoutSelection;

    fn paper() -> Vec<String> {
        ["A", "B", "C", "D"].map(String::from).to_vec()
    }

    #[test]
    fn the_first_toggle_takes_the_open_layout_too() {
        let mut selection = LayoutSelection::default();
        selection.toggle("C", &paper(), "A");
        assert_eq!(selection.names(&paper()), ["A", "C"]);
    }

    #[test]
    fn from_model_only_the_clicked_layout() {
        let mut selection = LayoutSelection::default();
        selection.toggle("C", &paper(), "Model");
        assert_eq!(selection.names(&paper()), ["C"]);
        selection.toggle("C", &paper(), "Model");
        assert!(selection.is_empty());
    }

    /// The open layout's own tab is no other tab to take it along with.
    #[test]
    fn a_toggle_of_the_open_layout_selects_it() {
        let mut selection = LayoutSelection::default();
        selection.toggle("A", &paper(), "A");
        assert_eq!(selection.names(&paper()), ["A"]);
    }

    #[test]
    fn a_range_goes_both_ways_from_one_anchor() {
        let mut selection = LayoutSelection::default();
        selection.extend_to("D", &paper(), "B");
        assert_eq!(selection.names(&paper()), ["B", "C", "D"]);
        selection.extend_to("A", &paper(), "B");
        assert_eq!(selection.names(&paper()), ["A", "B"]);
    }

    #[test]
    fn a_range_from_model_starts_at_the_first() {
        let mut selection = LayoutSelection::default();
        selection.extend_to("C", &paper(), "Model");
        assert_eq!(selection.names(&paper()), ["A", "B", "C"]);
        // As after a click on the Model tab.
        selection.reset_to("Model");
        assert!(selection.is_empty());
        selection.extend_to("B", &paper(), "Model");
        assert_eq!(selection.names(&paper()), ["A", "B"]);
    }

    #[test]
    fn the_last_toggled_on_is_the_anchor() {
        let mut selection = LayoutSelection::default();
        selection.toggle("C", &paper(), "A");
        selection.extend_to("D", &paper(), "A");
        assert_eq!(selection.names(&paper()), ["C", "D"]);
    }

    #[test]
    fn a_plain_click_moves_the_anchor() {
        let mut selection = LayoutSelection::default();
        selection.toggle("D", &paper(), "A");
        selection.reset_to("B");
        assert!(selection.is_empty());
        selection.extend_to("C", &paper(), "B");
        assert_eq!(selection.names(&paper()), ["B", "C"]);
    }

    #[test]
    fn names_follow_the_tab_order() {
        let mut selection = LayoutSelection::default();
        selection.toggle("D", &paper(), "Model");
        selection.toggle("A", &paper(), "Model");
        assert_eq!(selection.names(&paper()), ["A", "D"]);
    }

    #[test]
    fn model_is_never_selected() {
        let mut selection = LayoutSelection::default();
        selection.toggle("C", &paper(), "A");
        let before = selection.clone();
        selection.toggle("Model", &paper(), "A");
        selection.extend_to("Model", &paper(), "A");
        assert_eq!(selection, before);
    }

    #[test]
    fn an_anchor_that_is_gone_is_the_open_layout() {
        let mut selection = LayoutSelection::default();
        selection.toggle("D", &paper(), "Model");
        let left = &paper()[..3];
        selection.retain(left);
        assert!(selection.is_empty());
        selection.extend_to("B", left, "A");
        assert_eq!(selection.names(left), ["A", "B"]);
    }
}
