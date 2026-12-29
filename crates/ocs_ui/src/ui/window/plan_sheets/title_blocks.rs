//! The title blocks that plugins offer in the Plan Sheets window: what they
//! have for the paper, and the one that is picked.

use glam::DVec2;

use crate::modules::layout::plan_sheets::TitleBlock;
use crate::{t, tf};

/// A title block that fits the paper.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// What the plugin calls it.
    pub id: String,
    pub label: String,
    /// The left, right, top and bottom margins that keep the views clear of
    /// it, in millimetres.
    pub margins: [f64; 4],
}

/// A plugin that offers title blocks.
struct Source {
    plugin: String,
    name: String,
    choices: Vec<Choice>,
    /// It has not answered for the paper yet.
    waits: bool,
    /// Its choices are those for the paper.
    known: bool,
}

#[derive(Default)]
pub(super) struct TitleBlocks {
    sources: Vec<Source>,
    /// The paper the plugins were asked about last.
    asked: Option<DVec2>,
    /// The title block of the set, also while it does not fit the paper.
    pub(super) picked: Option<TitleBlock>,
    /// The text of `picked` when it was last offered.
    shown: Option<String>,
    /// The margins that the picked title block put in the fields.
    pub(super) applied: Option<[f64; 4]>,
}

impl TitleBlocks {
    pub(super) fn set_sources(&mut self, plugins: Vec<(String, String)>) {
        self.sources = plugins
            .into_iter()
            .map(|(plugin, name)| Source {
                plugin,
                name,
                choices: Vec::new(),
                waits: false,
                known: false,
            })
            .collect();
    }

    /// Whether the plugins must be asked about `paper`. True once for each
    /// paper.
    pub(super) fn wants(&mut self, paper: DVec2) -> bool {
        if self.sources.is_empty() || self.asked == Some(paper) {
            return false;
        }
        self.asked = Some(paper);
        for source in &mut self.sources {
            source.choices.clear();
            (source.waits, source.known) = (false, false);
        }
        true
    }

    fn source(&mut self, plugin: &str) -> Option<&mut Source> {
        self.sources.iter_mut().find(|own| own.plugin == plugin)
    }

    pub(super) fn waits_for(&mut self, plugin: &str) {
        if let Some(source) = self.source(plugin) {
            source.waits = true;
        }
    }

    /// Takes the answer of `plugin`: its choices for `paper`, or None when it
    /// failed. The margins of the picked title block when it is among them.
    pub(super) fn answered(
        &mut self,
        plugin: &str,
        paper: DVec2,
        choices: Option<Vec<Choice>>,
    ) -> Option<[f64; 4]> {
        if self.asked != Some(paper) {
            return None;
        }
        // One that comes too late is not shown: the list would change under
        // the pointer.
        let source = self.source(plugin).filter(|own| own.waits)?;
        source.waits = false;
        source.known = choices.is_some();
        source.choices = choices.unwrap_or_default();
        self.show_picked();
        self.picked_choice().map(|choice| choice.margins)
    }

    /// Waits for no answer any more.
    pub(super) fn stop_waiting(&mut self) {
        for source in &mut self.sources {
            source.waits = false;
        }
    }

    /// Whether the picked title block can change with an answer to come.
    pub(super) fn is_waiting(&self) -> bool {
        let picked = self.picked.as_ref();
        picked.is_some_and(|picked| {
            let own = |source: &Source| source.plugin == picked.plugin && source.waits;
            self.sources.iter().any(own)
        })
    }

    fn picked_choice(&self) -> Option<&Choice> {
        let picked = self.picked.as_ref()?;
        let source = self
            .sources
            .iter()
            .find(|own| own.plugin == picked.plugin)?;
        source.choices.iter().find(|choice| choice.id == picked.id)
    }

    /// Picks a title block. Its margins when it is offered now.
    pub(super) fn pick(&mut self, block: Option<TitleBlock>) -> Option<[f64; 4]> {
        self.picked = block;
        (self.shown, self.applied) = (None, None);
        self.show_picked();
        self.applied = self.picked_choice().map(|choice| choice.margins);
        self.applied
    }

    fn show_picked(&mut self) {
        let Some(picked) = &self.picked else {
            return;
        };
        let options = self.offered();
        if let Some((_, text)) = options.into_iter().find(|(block, _)| block == picked) {
            self.shown = Some(text);
        }
    }

    /// The title block that the sheets get: none when its plugin has said that
    /// it does not fit this paper.
    pub(super) fn chosen(&self) -> Option<TitleBlock> {
        let picked = self.picked.as_ref()?;
        let source = self.sources.iter().find(|own| own.plugin == picked.plugin);
        let refused = source.is_some_and(|own| own.known) && self.picked_choice().is_none();
        (!refused).then(|| picked.clone())
    }

    fn offered(&self) -> Vec<(TitleBlock, String)> {
        let of_source = |source: &Source| {
            let own = |choice: &Choice| {
                let block = TitleBlock {
                    plugin: source.plugin.clone(),
                    id: choice.id.clone(),
                };
                (block, format!("{} ({})", choice.label, source.name))
            };
            source.choices.iter().map(own).collect::<Vec<_>>()
        };
        self.sources.iter().flat_map(of_source).collect()
    }

    /// The rows of the list with their texts, or none when there is nothing
    /// to choose and nothing chosen.
    pub(super) fn options(&self) -> Option<Vec<(Option<TitleBlock>, String)>> {
        if self.sources.is_empty() && self.picked.is_none() {
            return None;
        }
        let mut options = vec![(None, t!("None").into_owned())];
        options.extend(
            self.offered()
                .into_iter()
                .map(|(block, text)| (Some(block), text)),
        );
        if let Some(chosen) = self.chosen() {
            if options.iter().all(|(own, _)| own.as_ref() != Some(&chosen)) {
                let text = self.shown.clone();
                let text = text.unwrap_or_else(|| format!("{} ({})", chosen.id, chosen.plugin));
                options.push((Some(chosen), text));
            }
        }
        Some(options)
    }

    /// Why the title block of the set is not offered.
    pub(super) fn notice(&self) -> Option<String> {
        let picked = self.picked.as_ref()?;
        if self.sources.iter().all(|own| own.plugin != picked.plugin) {
            return Some(
                tf!(
                    "The plugin \"{}\" with the title block of this set is not loaded. The margins stay.",
                    picked.plugin
                )
                .into_owned(),
            );
        }
        self.chosen()
            .is_none()
            .then(|| t!("The title block does not fit this paper. The margins stay.").into_owned())
    }
}
