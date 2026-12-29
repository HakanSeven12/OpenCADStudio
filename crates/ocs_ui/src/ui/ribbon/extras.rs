//! The slide-outs and dialog launchers of the ribbon's own panels, read
//! from the shipped customization file (`main.cui`): each panel's slideout
//! rows and launcher, made into the host's [`PanelExtras`] by
//! [`super::native::to_native`]. The kinds themselves (slide-out layouts,
//! tools, launcher anchors) are the host's, in `ocs_commands`.

pub use crate::modules::panel_extras::*;

/// Every shipped panel's extras, in tab order.
pub fn all() -> impl Iterator<Item = &'static PanelExtras> {
    super::native::shipped()
        .iter()
        .filter(|panel| panel.on_shipped_tab)
        .filter_map(|panel| panel.native.extras.as_ref())
}

/// The extras of the panel `key` (`module/title`), if it has any.
pub fn for_panel(key: &str) -> Option<&'static PanelExtras> {
    all().find(|extras| extras.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_knows_its_key_and_title() {
        let draw = for_panel("draw/Draw").expect("Draw › Draw");
        assert_eq!(draw.key, "draw/Draw");
        assert_eq!(draw.title(), "Draw");
        assert_eq!(draw.id, "draw_extension");
        assert_eq!(
            for_panel("insert/Block Definition")
                .expect("Insert › Block Definition")
                .title(),
            "Block Definition"
        );
        assert!(for_panel("insert/Reference").is_some_and(|r| r.dialog.is_some()));
    }

    #[test]
    fn slide_out_ids_are_unique() {
        // A panel on several tabs has the one id on each.
        let mut ids: Vec<_> = Vec::new();
        for panel in all() {
            if !ids.contains(&(panel.id, panel.title())) {
                ids.push((panel.id, panel.title()));
            }
        }
        let ids: Vec<_> = ids.into_iter().map(|(id, _)| id).collect();
        assert!(ids.len() > 5, "{ids:?}");
        for (i, id) in ids.iter().enumerate() {
            assert!(!ids[..i].contains(id), "{id} is used twice");
        }
    }
}
