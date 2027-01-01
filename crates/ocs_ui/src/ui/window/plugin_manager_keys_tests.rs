//! The order of the Plugin Manager's catalog, which Up and Down follow, and
//! the scroll to a card.

use super::*;
use iced::advanced::widget::operation::{Operation, Outcome};
use iced::Rectangle;

fn installed(id: &str, repository: Option<&str>, api_version: u32) -> ExternalPlugin {
    ExternalPlugin {
        id: id.into(),
        name: id.into(),
        version: "1.0.0".into(),
        description: String::new(),
        repository: repository.map(String::from),
        api_version,
        acadrust_source: Some(ocs_plugin_api::version_info::host_acadrust_source().to_string()),
        acadrust_declared: true,
        rustc_version: Some(ocs_plugin_api::version_info::host_rustc_version().to_string()),
        rustc_declared: true,
        wire_schema: None,
        ribbon_order: 0,
        command_prefixes: Vec::new(),
        default_save_format: None,
        shortcuts: Default::default(),
        dir: std::path::PathBuf::new(),
        bundled: false,
        lib_present: true,
        library: None,
    }
}

fn curated(name: &str) -> RegistryEntry {
    RegistryEntry {
        repo: format!("owner/{name}"),
        name: name.into(),
        description: String::new(),
        sha256: Default::default(),
    }
}

/// What the catalog is drawn from.
struct Store {
    externals: Vec<ExternalPlugin>,
    registry: Vec<RegistryEntry>,
    repos: Vec<String>,
    tags: FxHashMap<String, Vec<ReleaseInfo>>,
    selected_tag: FxHashMap<String, String>,
    readmes: FxHashMap<String, Result<markdown::Content, String>>,
    none: FxHashSet<String>,
    installed_now: FxHashMap<String, bool>,
}

impl Store {
    /// Installed: one this build cannot run, one without a repository and
    /// one with. Curated: one this build cannot run, then two more. Linked:
    /// one.
    fn new() -> Self {
        let incompatible = ReleaseInfo {
            tag: "v1.0.0".into(),
            api_version: 0,
            acadrust_source: None,
            acadrust_declared: false,
            acadrust_compatible: false,
            rustc_version: None,
            rustc_declared: false,
            rustc_compatible: false,
            wire_schema: None,
            wire_schema_compatible: false,
        };
        Store {
            externals: vec![
                installed("old", Some("owner/old"), 0),
                installed("local", None, ocs_plugin_api::API_VERSION),
                installed("grids", Some("owner/grids"), ocs_plugin_api::API_VERSION),
            ],
            // The store leaves out what is installed.
            registry: ["grids", "pipes", "trees", "walls"].map(curated).to_vec(),
            repos: vec!["owner/roads".into()],
            tags: FxHashMap::from_iter([("owner/pipes".to_string(), vec![incompatible])]),
            selected_tag: FxHashMap::default(),
            readmes: FxHashMap::default(),
            none: FxHashSet::default(),
            installed_now: FxHashMap::default(),
        }
    }

    fn market(&self) -> MarketView<'_> {
        MarketView {
            registry: &self.registry,
            registry_loading: false,
            registry_error: None,
            registry_error_details_open: false,
            input: "",
            search: "",
            repos: &self.repos,
            release_tags: &self.tags,
            selected_tag: &self.selected_tag,
            selected_repo: None,
            readmes: &self.readmes,
            readme_loading: &self.none,
            releases_loading: &self.none,
            installing: &self.none,
            installed_now: &self.installed_now,
            ai_tools: FxHashMap::default(),
            status: "",
            pending_approvals: &[],
            lockfile_error: None,
        }
    }

    fn order(&self) -> Vec<Option<String>> {
        catalog(
            &self.none,
            &self.externals,
            &self.none,
            &FxHashMap::default(),
            &self.market(),
        )
        .into_iter()
        .map(|entry| entry.repository)
        .collect()
    }

    /// The bounds of the drawn catalog and of each card in `repos`.
    fn drawn(&self, repos: &[&str]) -> (Rectangle, Vec<Rectangle>) {
        let errors = FxHashMap::default();
        let theme = Theme::Dark;
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(940.0, 400.0),
            view_window(
                &self.none,
                &self.externals,
                &self.none,
                &errors,
                self.market(),
                &theme,
                crate::ui::modal::ModalSizing::FILL,
            ),
        );
        let mut bounds = |id: iced::widget::Id| ui.find(id).expect("drawn").bounds();
        let list = bounds(catalog_id());
        (
            list,
            repos.iter().map(|repo| bounds(card_id(repo))).collect(),
        )
    }
}

const SHOWN: [&str; 6] = [
    "owner/grids",
    "owner/trees",
    "owner/walls",
    "owner/roads",
    "owner/old",
    "owner/pipes",
];

#[test]
fn the_catalog_gives_the_cards_in_the_order_they_are_drawn() {
    let store = Store::new();
    let order: Vec<String> = store.order().into_iter().flatten().collect();
    assert_eq!(order, SHOWN, "what this build cannot run comes last");
    assert_eq!(
        store.order()[0],
        None,
        "an installed plugin without a repository is in the list"
    );
    let (_, cards) = store.drawn(&SHOWN);
    assert!(
        cards.windows(2).all(|pair| pair[0].y < pair[1].y),
        "{cards:?}"
    );
}

/// The offset the operation for `card` asks for in a catalog scrolled to
/// `offset`.
fn asked(list: Rectangle, offset: f32, card: Rectangle) -> Option<f32> {
    let mut show = crate::ui::list_keys::ShowItem::new(catalog_id(), card_id("owner/card"));
    show.list = Some((list, offset));
    show.item = Some(card);
    let chained = matches!(Operation::<()>::finish(&show), Outcome::Chain(_));
    assert_eq!(chained, show.offset().is_some());
    show.offset()
}

#[test]
fn a_card_out_of_view_scrolls_just_into_view() {
    let (list, cards) = Store::new().drawn(&SHOWN);
    let (first, last) = (cards[0], cards[5]);
    let top = |card: Rectangle| card.y - list.y;
    assert!(top(last) + last.height > list.height, "{list:?} {last:?}");
    assert_eq!(asked(list, 0.0, first), None, "in view: the list stays");
    let end = asked(list, 0.0, last).expect("below the view");
    assert_eq!(end, top(last) + last.height - list.height);
    assert_eq!(asked(list, end, last), None, "now it is in view");
    assert_eq!(asked(list, end, first), Some(top(first)), "above the view");
}
