//! The customization over automation: the `cui` read gives the files as
//! customization XML; the `cui_set` action puts a file in place of the
//! user's. Everything the Customize window
//! edits is in those files, so a client can read, change and write it all.

use serde_json::{json, Value};

use super::failure;
use crate::app::OpenCADStudio;

impl OpenCADStudio {
    /// The `cui` read: the user's file as XML, what is loaded and the
    /// workspaces; `which` adds `main` or `resolved` (everything merged).
    pub(super) fn control_cui(&self, req: &Value) -> Value {
        let xml = crate::ui::cui::xml::write;
        let partials: Vec<String> = self
            .cui
            .partials()
            .iter()
            .map(|file| file.group.clone())
            .collect();
        let workspaces: Vec<&str> = self
            .cui
            .resolved()
            .workspaces
            .iter()
            .map(|w| w.name.as_str())
            .collect();
        let mut out = json!({
            "ok": true,
            "user": xml(self.cui.user()),
            "partials": partials,
            "workspace": self.workspace_name(),
            "workspaces": workspaces,
        });
        match req.get("which").and_then(Value::as_str) {
            Some("main") => out["main"] = json!(xml(self.cui.main())),
            Some("resolved") => out["resolved"] = json!(xml(self.cui.resolved())),
            _ => {}
        }
        out
    }

    /// `cui_set`: `value`, a customization file's XML, in place of the
    /// user's file. Of what an exported file holds beside the customization
    /// only the pictures are kept.
    pub(super) fn control_cui_set(&mut self, req: &Value) -> Result<(), Value> {
        let text = req
            .get("value")
            .and_then(Value::as_str)
            .ok_or_else(|| failure("invalid_request", "Missing value"))?;
        let mut file = crate::ui::cui::xml::read(text)
            .map_err(|error| failure("invalid_value", format!("{error:?}")))?;
        // An exported file also lists the aliases and the shortcuts of the
        // settings. They are not part of the user's file: kept there, the
        // next export would list them twice.
        let lost = crate::ui::cui::share::strip(&mut file);
        if lost > 0 {
            self.command_line
                .push_error(&crate::tr!("cui", "import-lost-pictures", count = lost));
        }
        self.set_user_cui(file);
        Ok(())
    }
}

#[cfg(test)]
#[path = "cui_set_tests.rs"]
mod cui_set_tests;

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use serde_json::json;

    /// A toolbar written into the user's file over automation is in effect
    /// and read back; a file that cannot be read is refused.
    #[test]
    fn the_user_file_is_read_and_written_as_xml() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        let mut user = crate::ui::cui::CuiFile::default();
        user.toolbars.push(crate::ui::cui::Toolbar {
            alias: "mine".into(),
            title: "Mine".into(),
            ..Default::default()
        });
        let text = crate::ui::cui::xml::write(&user);
        app.control_cui_set(&json!({"value": text})).unwrap();
        assert!(app.cui.resolved().toolbar("mine").is_some());
        let read = app.control_cui(&json!({"which":"resolved"}));
        assert!(read["user"].as_str().unwrap().contains("mine"));
        assert!(read["resolved"].as_str().unwrap().contains("mine"));
        assert!(read["workspaces"].as_array().is_some_and(|w| !w.is_empty()));
        let refused = app.control_cui_set(&json!({"value": "<not a file"}));
        assert_eq!(refused.unwrap_err()["code"], "invalid_value");
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }
}
