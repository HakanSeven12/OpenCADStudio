//! PROPERTYSET: properties of the user's own on any object. The command
//! defines a set and attaches it to objects; the Properties palette shows a
//! section for each set of the selection and edits its values. Tags show the
//! values in the drawing.

use super::*;
use crate::command::{PromptAnswers, PromptFlow, PromptStep, ScriptPromptCommand};
use crate::entities::property_sets::{self as sets, NewProperty, PropertyKind, PropertyValue};
use crate::scene::model::object::{PropSection, PropValue, Property};
use document::Handle;

/// What the key of a palette row starts with. No plugin's id does.
const KEY: &str = "\u{1f}pset\u{1f}";
const FIELD: &str = "property_set_value";

const OPTIONS: [(&str, &str); 7] = [
    ("Attach", "ATTACH"),
    ("DETach", "DETACH"),
    ("Set", "SET"),
    ("Tag", "TAG"),
    ("DEFine", "DEFINE"),
    ("Remove", "REMOVE"),
    ("List", "LIST"),
];

const KINDS: [(&str, &str); 5] =
    [("Text", "TEXT"), ("Real", "REAL"), ("Integer", "INTEGER"), ("Yes-no", "YESNO"), ("Auto-number", "AUTO")];

fn kind_of(keyword: &str) -> PropertyKind {
    match keyword {
        "REAL" => PropertyKind::Real,
        "INTEGER" => PropertyKind::Integer,
        "YESNO" => PropertyKind::TrueFalse,
        "AUTO" => PropertyKind::AutoIncrement,
        _ => PropertyKind::Text,
    }
}

fn first_value(keyword: &str) -> &'static str {
    match keyword {
        "REAL" | "INTEGER" => "0",
        "YESNO" => "No",
        "AUTO" => "1",
        _ => "",
    }
}

/// The prompts, for a drawing with the sets `known` (name, property names).
fn flow(known: Vec<(String, Vec<String>)>, start: Option<&'static str>) -> PromptFlow {
    Box::new(move |answers| {
        let q = &mut PromptAnswers::new(answers);
        let step = (|| {
            let run = |args: &[String]| Ok(PromptStep::Run(format!("PROPERTYSET {}", serde_json::json!(args))));
            let option = match start {
                Some(option) => option,
                None => q.keyword(
                    crate::t!("PROPERTYSET  Enter an option [Attach/DETach/Set/Tag/DEFine/Remove/List] <Attach>:")
                        .into_owned(),
                    Some("ATTACH"),
                    &OPTIONS,
                )?,
            };
            if option == "LIST" {
                return run(&[option.to_string()]);
            }
            let name = q.text(crate::t!("PROPERTYSET  Enter property set name:").into_owned(), None)?;
            let mut args = vec![option.to_string(), name.trim().to_string()];
            let found = known.iter().find(|(set, _)| set.eq_ignore_ascii_case(name.trim()));
            if option != "DEFINE" && found.is_none() {
                return Err(PromptStep::Retry("No property set of that name."));
            }
            match option {
                "SET" | "TAG" | "REMOVE" => {
                    let property = q.text(crate::t!("PROPERTYSET  Enter property name:").into_owned(), None)?;
                    let has = |(_, names): &(String, Vec<String>)| {
                        names.iter().any(|known| known.eq_ignore_ascii_case(property.trim()))
                    };
                    if !found.is_some_and(has) {
                        return Err(PromptStep::Retry("The property set has no such property."));
                    }
                    args.push(property.trim().to_string());
                    if option == "SET" {
                        args.push(q.text(crate::t!("PROPERTYSET  Enter new value:").into_owned(), Some(String::new()))?);
                    }
                }
                "DEFINE" => loop {
                    let property = q.text(
                        crate::t!("PROPERTYSET  Enter name of a property to add, or . to finish <.>:").into_owned(),
                        Some(".".to_string()),
                    )?;
                    if property.trim() == "." {
                        break;
                    }
                    let taken = found.is_some_and(|(_, names)| names.iter().any(|n| n.eq_ignore_ascii_case(property.trim())))
                        || args[2..].chunks(3).any(|new| new[0].eq_ignore_ascii_case(property.trim()));
                    if taken {
                        return Err(PromptStep::Retry("The property set already has this property."));
                    }
                    let kind = q.keyword(
                        crate::t!("PROPERTYSET  Enter property type [Text/Real/Integer/Yes-no/Auto-number] <Text>:")
                            .into_owned(),
                        Some("TEXT"),
                        &KINDS,
                    )?;
                    let first = first_value(kind);
                    let value = q.text(
                        crate::tf!("PROPERTYSET  Enter default value <{first}>:").to_string(),
                        Some(first.to_string()),
                    )?;
                    if sets::typed(kind_of(kind), &value).is_none() {
                        return Err(PromptStep::Retry("Invalid input."));
                    }
                    args.extend([property.trim().to_string(), kind.to_string(), value]);
                },
                _ => {}
            }
            run(&args)
        })();
        step.unwrap_or_else(|step| step)
    })
}

fn prompt(app: &mut OpenCADStudio, i: usize, start: Option<&'static str>) {
    let known = sets::property_set_definitions(&app.tabs[i].scene.session.document)
        .into_iter()
        .map(|set| (set.name, set.properties.into_iter().filter(|p| !p.automatic).map(|p| p.name).collect()))
        .collect();
    let command = ScriptPromptCommand::new("PROPERTYSET", flow(known, start));
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(Box::new(command));
}

fn start_property_set(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let define = command_text.trim().eq_ignore_ascii_case("PROPERTYSETDEFINE");
    let rest = command_text.split_once(' ').map_or("", |(_, rest)| rest.trim());
    if rest.is_empty() {
        prompt(app, i, define.then_some("DEFINE"));
        return Some(app.finish_dispatch(command_text));
    }
    let args: Vec<String> = serde_json::from_str(rest).ok()?;
    app.tabs[i].active_cmd = None;
    let result = match args.first().map(String::as_str) {
        Some("LIST") => {
            app.list_property_sets(i);
            Ok(())
        }
        Some("DEFINE") => app.define_property_set(i, &args[1..]),
        Some("REMOVE") => app.remove_set_property(i, &args[1..]),
        Some("ATTACH" | "DETACH" | "SET" | "TAG") => {
            if app.tabs[i].scene.selected_entities().is_empty() {
                let command = crate::modules::draw::select::SelectObjectsCommand::with_prompt(
                    "PROPERTYSET",
                    command_text,
                    "Select objects:",
                );
                app.command_line.push_info(&command.prompt());
                app.tabs[i].active_cmd = Some(Box::new(command));
                return Some(app.finish_dispatch(command_text));
            }
            app.change_property_sets(i, &args)
        }
        _ => return None,
    };
    if let Err(message) = result {
        app.command_line.push_error(&message);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PROPERTYSET", "PROPERTYSETDEFINE"],
    start_property_set
));
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "PROPERTYSET ", start: start_property_set });
inventory::submit!(crate::command::CommandRegistration { names: &["PROPERTYSET", "PROPERTYSETDEFINE"] });

impl OpenCADStudio {
    fn property_set_named(&self, i: usize, name: Option<&String>) -> Result<sets::PropertySetDefinition, String> {
        name.and_then(|name| sets::definition_named(&self.tabs[i].scene.session.document, name))
            .ok_or_else(|| crate::t!("No property set of that name.").into_owned())
    }

    /// The selected objects that can be changed, or the one a tooltip is of.
    fn property_set_targets(&self, i: usize) -> Vec<Handle> {
        let scene = &self.tabs[i].scene;
        let objects = match self.property_target_override {
            Some(handle) => vec![handle],
            None => scene.selected_handles_in_order(),
        };
        objects.into_iter().filter(|handle| !scene.is_layer_locked(*handle)).collect()
    }

    /// Brings the tags that show `properties` up to date.
    fn refresh_property_tags(&mut self, i: usize, set: &str, properties: &[&str], objects: Option<&[Handle]>) {
        let scene = &mut self.tabs[i].scene;
        let changed = sets::refresh_tags(&mut scene.session.document, set, properties, objects);
        let changes: Vec<_> = changed.into_iter().map(|tag| (tag, crate::scene::ChangeKind::Modified)).collect();
        if !changes.is_empty() {
            scene.bump_entities(&changes);
        }
    }

    /// Places a tag that shows `property` at each of `targets` that holds a
    /// value of it and has no such tag yet; returns how many.
    fn add_property_tags(
        &mut self,
        i: usize,
        set: &sets::PropertySetDefinition,
        property: &sets::PropertyDefinition,
        targets: &[Handle],
    ) -> Result<usize, String> {
        let document = &self.tabs[i].scene.session.document;
        let objects = sets::untagged(document, &set.name, property, targets);
        if objects.is_empty() {
            return Ok(0);
        }
        let header = &document.header;
        let (height, style) = (header.text_height, header.current_text_style_name.clone());
        let mut look = document::EntityType::Point(document::entities::Point::new());
        self.apply_current_appearance(i, &mut look);
        look.common_mut().layer = self.tabs[i].active_layer.clone();
        self.push_undo_snapshot(i, "PROPERTYSET");
        let scene = &mut self.tabs[i].scene;
        let block = sets::tag_block_name(&set.name, &property.name);
        scene.define_block_raw(
            &block,
            document::types::Vector3::ZERO,
            vec![sets::tag_attribute(&set.name, &property.name, &style)],
        );
        let added = sets::add_tags(
            &mut scene.session.document,
            &set.name,
            &property.name,
            &objects,
            look.common(),
            height,
            ocs_session::block_authoring::new_guid,
        )
        .map_err(|error| format!("PROPERTYSET: {error}"))?;
        let changes: Vec<_> = added.iter().map(|tag| (*tag, crate::scene::ChangeKind::Added)).collect();
        scene.bump_entities(&changes);
        Ok(added.len())
    }

    fn property_sets_changed(&mut self, i: usize) {
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }

    fn list_property_sets(&mut self, i: usize) {
        let known = sets::property_set_definitions(&self.tabs[i].scene.session.document);
        if known.is_empty() {
            self.command_line.push_info(crate::t!("PROPERTYSET: no property sets in this drawing.").as_ref());
        }
        for set in known {
            let names: Vec<&str> = set.properties.iter().map(|property| property.name.as_str()).collect();
            self.command_line.push_output(&format!("{}: {}", set.name, names.join(", ")));
        }
    }

    /// `args`: the set's name, then name, type and default of each property.
    /// A set the drawing has gains the properties.
    fn define_property_set(&mut self, i: usize, args: &[String]) -> Result<(), String> {
        let name = args.first().map(|name| name.trim()).filter(|name| !name.is_empty());
        let name = name.ok_or_else(|| crate::t!("Invalid input.").into_owned())?.to_string();
        let mut properties = Vec::new();
        for new in args[1..].chunks(3) {
            let [property, kind, default] = new else { return Err(crate::t!("Invalid input.").into_owned()) };
            let kind = kind_of(kind);
            let default = sets::typed(kind, default).ok_or_else(|| crate::t!("Invalid input.").into_owned())?;
            properties.push(NewProperty { name: property.clone(), description: String::new(), kind, default });
        }
        let known = sets::definition_named(&self.tabs[i].scene.session.document, &name);
        self.push_undo_snapshot(i, "PROPERTYSET");
        let document = &mut self.tabs[i].scene.session.document;
        match known {
            Some(known) => sets::add_properties(document, known.handle, &properties),
            None => sets::add_property_set_definition(document, &name, "", sets::DRAWN, &properties).map(|_| ()),
        }
        .map_err(|error| format!("PROPERTYSET: {error}"))?;
        let names: Vec<&str> = properties.iter().map(|property| property.name.as_str()).collect();
        self.refresh_property_tags(i, &name, &names, None);
        self.property_sets_changed(i);
        self.command_line.push_output(crate::tf!("PROPERTYSET: property set '{name}' saved.").as_ref());
        Ok(())
    }

    fn remove_set_property(&mut self, i: usize, args: &[String]) -> Result<(), String> {
        let set = self.property_set_named(i, args.first())?;
        let named = |property: &&sets::PropertyDefinition| args.get(1).is_some_and(|n| property.name.eq_ignore_ascii_case(n));
        let property = set.properties.iter().find(named);
        let property = property.ok_or_else(|| crate::t!("The property set has no such property.").into_owned())?;
        let index = property.index;
        self.push_undo_snapshot(i, "PROPERTYSET");
        sets::remove_property(&mut self.tabs[i].scene.session.document, set.handle, index)
            .map_err(|error| format!("PROPERTYSET: {error}"))?;
        self.refresh_property_tags(i, &set.name, &[&property.name], None);
        self.property_sets_changed(i);
        self.command_line.push_output(crate::tf!("PROPERTYSET: property set '{name}' saved.", name = set.name).as_ref());
        Ok(())
    }

    /// ATTACH, DETACH, SET and TAG on the selection.
    fn change_property_sets(&mut self, i: usize, args: &[String]) -> Result<(), String> {
        let set = self.property_set_named(i, args.get(1))?;
        let mut targets = self.property_set_targets(i);
        let count = match args[0].as_str() {
            "ATTACH" => {
                self.push_undo_snapshot(i, "PROPERTYSET");
                sets::attach(&mut self.tabs[i].scene.session.document, &set, &targets)
                    .map_err(|error| format!("PROPERTYSET: {error}"))?
            }
            "DETACH" => {
                self.push_undo_snapshot(i, "PROPERTYSET");
                let document = &mut self.tabs[i].scene.session.document;
                let held: Vec<Handle>;
                (targets, held) = targets
                    .iter()
                    .flat_map(|handle| sets::property_sets(document, *handle))
                    .filter(|held| held.definition == set.handle)
                    .map(|held| (held.object, held.handle))
                    .unzip();
                held.into_iter().filter(|held| sets::detach_property_set(document, *held).is_ok()).count()
            }
            _ => {
                let named = |property: &&sets::PropertyDefinition| {
                    args.get(2).is_some_and(|name| property.name.eq_ignore_ascii_case(name)) && !property.automatic
                };
                let property = set.properties.iter().find(named);
                let property = property.ok_or_else(|| crate::t!("The property set has no such property.").into_owned())?;
                if args[0] == "TAG" {
                    self.add_property_tags(i, &set, property, &targets)?
                } else {
                    let value = args.get(3).map_or("", String::as_str);
                    self.set_property_set_value(i, &set, property, value)?
                }
            }
        };
        if matches!(args[0].as_str(), "ATTACH" | "DETACH") {
            // An automatic property has no value in the set to show.
            let own = set.properties.iter().filter(|property| !property.automatic);
            let names: Vec<&str> = own.map(|property| property.name.as_str()).collect();
            self.refresh_property_tags(i, &set.name, &names, Some(&targets));
        }
        self.property_sets_changed(i);
        self.command_line.push_output(crate::tf!("PROPERTYSET: {count} object(s) changed.").as_ref());
        Ok(())
    }

    /// Writes one value to the sets of `definition` on the selection, and to
    /// the tags that show it, as one undo step; returns how many sets changed.
    fn set_property_set_value(
        &mut self,
        i: usize,
        definition: &sets::PropertySetDefinition,
        property: &sets::PropertyDefinition,
        text: &str,
    ) -> Result<usize, String> {
        let index = property.index;
        let value = sets::typed(property.kind, text).ok_or_else(|| crate::t!("Invalid value.").into_owned())?;
        let targets = self.property_set_targets(i);
        let document = &self.tabs[i].scene.session.document;
        let (objects, held): (Vec<Handle>, Vec<Handle>) = targets
            .iter()
            .flat_map(|handle| sets::property_sets(document, *handle))
            .filter(|set| set.definition == definition.handle)
            .filter(|set| set.values.iter().any(|(known, held)| *known == index && *held != value))
            .map(|set| (set.object, set.handle))
            .unzip();
        if !held.is_empty() {
            self.push_undo_snapshot(i, "PROPERTYSET");
            sets::set_property_values(&mut self.tabs[i].scene.session.document, &held, index, &value)
                .map_err(|error| format!("PROPERTYSET: {error}"))?;
            self.refresh_property_tags(i, &definition.name, &[&property.name], Some(&objects));
        }
        Ok(held.len())
    }

    /// The palette's section for each property set on `handles`.
    pub(in crate::app) fn property_set_sections(&self, i: usize, handles: &[Handle]) -> Vec<PropSection> {
        let document = &self.tabs[i].scene.session.document;
        let mut groups: Vec<(sets::PropertySetDefinition, Vec<sets::PropertySet>)> = Vec::new();
        for &handle in handles {
            for (definition, set) in sets::attached(document, handle) {
                match groups.iter_mut().find(|(known, _)| known.handle == definition.handle) {
                    Some((_, held)) => held.push(set),
                    None => groups.push((definition, vec![set])),
                }
            }
        }
        groups.iter().map(|(definition, held)| section(definition, held, handles.len())).collect()
    }

    /// A value typed or picked in the palette. False when `key` is not a
    /// property set's row.
    pub(in crate::app) fn commit_property_set_edit(&mut self, key: &str, typed: &str) -> bool {
        let Some((definition, index)) = key.strip_prefix(KEY).and_then(|rest| rest.split_once('\u{1f}')) else {
            return false;
        };
        let (Ok(definition), Ok(index)) = (definition.parse().map(Handle::new), index.parse::<i32>()) else {
            return true;
        };
        let i = self.active_tab;
        let known = sets::property_set_definitions(&self.tabs[i].scene.session.document);
        let Some(set) = known.iter().find(|set| set.handle == definition) else { return true };
        let Some(property) = set.properties.iter().find(|property| property.index == index) else { return true };
        if self.property_set_targets(i).is_empty() {
            self.command_line.push_error(&crate::t!("The object is on a locked layer."));
            return true;
        }
        // The list shows the two answers in the interface language.
        let typed = match property.kind {
            PropertyKind::TrueFalse if typed == crate::t!("Yes") => "Yes",
            PropertyKind::TrueFalse if typed == crate::t!("No") => "No",
            _ => typed,
        };
        match self.set_property_set_value(i, set, property, typed) {
            Ok(0) => {}
            Ok(_) => self.property_sets_changed(i),
            Err(message) => self.command_line.push_error(&message),
        }
        true
    }
}

fn section(definition: &sets::PropertySetDefinition, held: &[sets::PropertySet], selected: usize) -> PropSection {
    let title = match held.len() < selected {
        true => format!("{} ({}/{selected})", definition.name, held.len()),
        false => definition.name.clone(),
    };
    let mut props = Vec::new();
    for property in definition.properties.iter().filter(|property| !property.automatic) {
        let values: Vec<&PropertyValue> = held
            .iter()
            .filter_map(|set| set.values.iter().find(|(index, _)| *index == property.index))
            .map(|(_, value)| value)
            .collect();
        let Some(first) = values.first() else { continue };
        let mixed = values.iter().any(|value| value != first);
        let yes_no = |value: bool| if value { crate::t!("Yes") } else { crate::t!("No") }.into_owned();
        let value = match first {
            _ if mixed => String::new(),
            PropertyValue::Bool(value) => yes_no(*value),
            value => sets::shown(value),
        };
        props.push(match property.kind {
            PropertyKind::Other(_) => {
                let shown = if mixed { crate::entities::common::VARIES_LABEL.to_string() } else { value };
                crate::entities::common::ro_prop(&property.name, FIELD, shown)
            }
            kind => Property {
                label: property.name.clone(),
                field: FIELD,
                value: PropValue::PluginEdit {
                    key: format!("{KEY}{}\u{1f}{}", definition.handle.value(), property.index),
                    value,
                    mixed,
                    options: if kind == PropertyKind::TrueFalse { vec![yes_no(true), yes_no(false)] } else { Vec::new() },
                },
            },
        });
    }
    PropSection { title, props }
}
