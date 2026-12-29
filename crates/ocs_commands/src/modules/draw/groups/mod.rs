pub mod group;
pub mod ungroup;
pub mod groupedit;
pub mod namedsel;


inventory::submit!(crate::command::CommandRegistration {
    names: &["NAMEDSELOPEN", "NAMEDSELCLOSE"]
});
