//! The properties shown of each kind of object: `PropertiesRoot`.

use super::read::elements;
use super::{attr, close, open, write_kept, Node, Reader};
use crate::ui::cui::object_props::{self as props, List, ObjectProps, Said, Written};
use crate::ui::cui::CuiFile;

impl<'a, 'input> Reader<'a, 'input> {
    /// Read a `PropertiesRoot`; what OCS does not know in it is kept.
    pub(super) fn properties_root(&self, root: Node<'a, 'input>, file: &mut CuiFile) {
        for node in elements(root) {
            let name = attr(node, "Name");
            let known = node.has_tag_name("PropertyGroup")
                && self.property_group(node, name, &mut file.object_props, &mut file.extra);
            if !known {
                file.extra.push(self.raw(node));
            }
        }
        props::sort(&mut file.object_props);
    }

    /// Read a `PropertyGroup`, the kinds in it before what it says of all of
    /// them. `false`: OCS does not know it. A group in it that OCS does not
    /// know goes to `kept`.
    fn property_group(
        &self,
        node: Node<'a, 'input>,
        name: &str,
        lists: &mut Vec<ObjectProps>,
        kept: &mut Vec<String>,
    ) -> bool {
        if !props::is_group(name) {
            return false;
        }
        for child in elements(node) {
            let name = attr(child, "Name").trim();
            if child.has_tag_name("Entity") && props::stands_for_group(name) {
                props::say_group(lists, name, &said(child));
            } else if child.has_tag_name("Entity") && !name.is_empty() {
                props::say(lists, props::kind_from_file(name), &said(child));
            } else if child.has_tag_name("PropertyGroup") {
                if !self.property_group(child, name, lists, kept) {
                    kept.push(self.raw(child));
                }
            }
        }
        props::say_group(lists, name, &said(node));
        true
    }
}

/// The `Rollover` and `Quick` of an element.
fn said(node: Node<'_, '_>) -> Said {
    let list = |tag: &str| -> Option<List> {
        let list = node.children().find(|c| c.has_tag_name(tag))?;
        Some(
            list.children()
                .filter(|p| p.has_tag_name("Property"))
                .map(|p| (attr(p, "ID").trim(), attr(p, "if").trim()))
                .filter(|(id, _)| !id.is_empty())
                .map(|(id, condition)| (id.to_string(), condition.to_string()))
                .collect(),
        )
    };
    Said {
        rollover: list("Rollover"),
        quick: list("Quick"),
    }
}

/// Write the `PropertiesRoot`, `kept` in it.
pub(super) fn write_properties(out: &mut String, file: &CuiFile, kept: &[String], depth: usize) {
    if file.object_props.is_empty() && kept.is_empty() {
        return;
    }
    open(out, depth, "PropertiesRoot", &[], false);
    let (objects, parts) = props::as_written(&file.object_props);
    if let Some(objects) = objects {
        write_group(out, &objects, depth + 1);
    }
    for group in &parts {
        write_group(out, group, depth + 1);
    }
    write_kept(out, kept, depth + 1);
    close(out, depth, "PropertiesRoot");
}

fn named(name: &str) -> [(&'static str, String); 1] {
    [("Name", name.to_string())]
}

fn write_group(out: &mut String, group: &Written, depth: usize) {
    open(out, depth, "PropertyGroup", &named(&group.name), false);
    write_said(out, &group.said, depth + 1);
    for group in &group.groups {
        write_group(out, group, depth + 1);
    }
    for (name, said) in &group.kinds {
        open(out, depth + 1, "Entity", &named(name), false);
        write_said(out, said, depth + 2);
        close(out, depth + 1, "Entity");
    }
    close(out, depth, "PropertyGroup");
}

fn write_said(out: &mut String, said: &Said, depth: usize) {
    for (tag, list) in [("Rollover", &said.rollover), ("Quick", &said.quick)] {
        let Some(list) = list else {
            continue;
        };
        open(out, depth, tag, &[], list.is_empty());
        if list.is_empty() {
            continue;
        }
        for (id, condition) in list {
            let mut attrs = vec![("ID", id.clone())];
            if !condition.is_empty() {
                attrs.push(("if", condition.clone()));
            }
            open(out, depth + 1, "Property", &attrs, true);
        }
        close(out, depth, tag);
    }
}
