//! Renumber/Rename Parcels and Edit Site: the windows and the path drawn
//! through the parcels.

use super::*;

impl OpenCADStudio {
    /// Site Properties of an existing site (`AECCEDITSITE`, the site of the
    /// object picked).
    pub(super) fn open_site_edit(&mut self, site: Handle) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let Some(st) = c3d::site_settings(doc, site) else { return };
        let layer = |h: Handle| doc.layers.iter().find(|l| l.handle == h).map_or_else(|| "0".to_string(), |l| l.name.clone());
        let name = sites(doc).into_iter().find(|s| s.0 == site).map(|s| s.1).unwrap_or_default();
        let description = match doc.get_entity(site) {
            Some(EntityType::Extended(x)) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a) => a.decode().strings.get(3).cloned().unwrap_or_default(),
                _ => String::new(),
            },
            _ => String::new(),
        };
        let mut layers: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).collect();
        layers.sort_by_key(|l| l.to_lowercase());
        let w = SitePropsWindow {
            tab: 0,
            name,
            description: Multiline::new(&description),
            flatten: st.flatten,
            elevation: format!("{:.3}", st.elevation),
            tessellation: format!("{:.3}", st.tessellation),
            line_layer: layer(st.line_layer),
            arc_layer: layer(st.arc_layer),
            spiral_layer: layer(st.spiral_layer),
            next_auto: st.next_auto.to_string(),
            next_manual: st.next_manual.to_string(),
            error: None,
        };
        self.dialogs.parcel_dialogs.site_edit = Some((site, w, layers));
        self.active_modal = Some(ModalKind::ParcelMisc);
    }

    /// OK (`close`) or Apply of an existing site's Site Properties.
    pub(super) fn parcel_site_edit_ok(&mut self, close: bool) {
        let i = self.active_tab;
        let Some((site, p, _)) = self.dialogs.parcel_dialogs.site_edit.clone() else { return };
        let doc = &self.tabs[i].scene.session.document;
        let number = |v: &str| v.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let count = |v: &str| v.trim().parse::<i32>().ok().filter(|v| *v >= 1);
        let name = p.name.trim().to_string();
        let taken = sites(doc).into_iter().any(|s| s.0 != site && s.1.eq_ignore_ascii_case(&name));
        let error = site_error(&p, taken);
        if let Some(error) = error {
            if let Some((_, w, _)) = self.dialogs.parcel_dialogs.site_edit.as_mut() {
                w.error = Some(error);
            }
            return;
        }
        let layer = |n: &str| doc.layers.get(n).map(|l| l.handle);
        let Some(mut st) = c3d::site_settings(doc, site) else { return };
        st.flatten = p.flatten;
        st.elevation = number(&p.elevation).unwrap_or(st.elevation);
        st.tessellation = number(&p.tessellation).unwrap_or(st.tessellation);
        st.line_layer = layer(&p.line_layer).unwrap_or(st.line_layer);
        st.arc_layer = layer(&p.arc_layer).unwrap_or(st.arc_layer);
        st.spiral_layer = layer(&p.spiral_layer).unwrap_or(st.spiral_layer);
        st.next_auto = count(&p.next_auto).unwrap_or(st.next_auto);
        st.next_manual = count(&p.next_manual).unwrap_or(st.next_manual);
        self.push_undo_snapshot(i, "AECCEDITSITE");
        let doc = &mut self.tabs[i].scene.session.document;
        let result = c3d::set_site_settings(doc, site, &st).and_then(|_| c3d::set_site_name(doc, site, &name)).and_then(|_| c3d::set_site_description(doc, site, &p.description.text()));
        match result {
            Ok(()) => {
                self.finish_parcel_edit(i, &[]);
                if close {
                    self.dialogs.parcel_dialogs.site_edit = None;
                    self.active_modal = None;
                }
            }
            Err(e) => {
                if let Some((_, w, _)) = self.dialogs.parcel_dialogs.site_edit.as_mut() {
                    w.error = Some(e.to_string());
                }
            }
        }
    }

    /// Renumber/Rename Parcels (`EDITPARCELNUMBERS`): the window, on the
    /// drawing's last site, starting at its next manual counter.
    pub(super) fn open_parcel_renumber(&mut self, site_only: bool) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let found = sites(doc);
        if found.is_empty() {
            self.command_line.push_error(&crate::t!("The drawing has no site."));
            return;
        }
        let site = match self.dialogs.parcel_dialogs.renumbering {
            Some((s, _, _)) => found.iter().position(|f| f.0 == s).unwrap_or(found.len() - 1),
            None => found.len() - 1,
        };
        // Measured: the site's next manual counter, or past its highest
        // parcel number when that is higher (50 with parcels 1 to 4; 12
        // with 1, 10, 11 and 4 and the counter at 1).
        let highest = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Extended(x) => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) if a.parcel_site() == Some(found[site].0.value()) => a.parcel_face().map(|f| f.0),
                    _ => None,
                },
                _ => None,
            })
            .max()
            .unwrap_or(0);
        let start = c3d::site_settings(doc, found[site].0).map_or(1, |s| s.next_manual).max(highest + 1);
        let increment = self.dialogs.parcel_dialogs.renumbering.map_or(1, |r| r.2);
        let keep = self.dialogs.parcel_dialogs.renumber.take();
        self.dialogs.parcel_dialogs.renumber = Some(RenumberWindow {
            sites: found.iter().map(|f| f.1.clone()).collect(),
            site,
            start: start.to_string(),
            increment: increment.to_string(),
            site_only,
            error: None,
            rename: keep.as_ref().is_some_and(|k| k.rename),
            renumber_template: self.dialogs.parcel_dialogs.renumber_template,
            rename_template: keep.as_ref().is_some_and(|k| k.rename_template),
            name: keep.as_ref().map_or_else(String::new, |k| k.name.clone()),
            digits: keep.as_ref().map_or(1, |k| k.digits),
            name_start: keep.as_ref().map_or_else(|| "1".into(), |k| k.name_start.clone()),
            name_increment: keep.as_ref().map_or_else(|| "1".into(), |k| k.name_increment.clone()),
            field: keep.as_ref().map_or(0, |k| k.field),
        });
        self.dialogs.parcel_dialogs.renumber_sites = found.into_iter().map(|f| f.0).collect();
        self.active_modal = Some(ModalKind::ParcelMisc);
    }

    pub(super) fn parcel_renumber_ok(&mut self) {
        let Some(w) = self.dialogs.parcel_dialogs.renumber.clone() else { return };
        let site = self.dialogs.parcel_dialogs.renumber_sites.get(w.site).copied();
        let (start, increment) = (w.start.trim().parse::<i32>().ok(), w.increment.trim().parse::<i32>().ok());
        let (Some(site), Some(start), Some(increment)) = (site, start, increment) else {
            if let Some(w) = self.dialogs.parcel_dialogs.renumber.as_mut() {
                w.error = Some(crate::t!("Enter a number.").into_owned());
            }
            return;
        };
        let (start, increment) = match (w.site_only, self.dialogs.parcel_dialogs.renumbering) {
            (true, Some((_, n, inc))) => (n, inc),
            _ => (start, increment),
        };
        self.dialogs.parcel_dialogs.renumbering = Some((site, start, increment));
        self.dialogs.parcel_dialogs.renumber_template = w.renumber_template;
        if !w.site_only {
            self.dialogs.parcel_dialogs.renaming = if !w.rename {
                None
            } else if w.rename_template {
                Some(None)
            } else {
                let (Some(next), Some(inc)) = (w.name_start.trim().parse::<i32>().ok(), w.name_increment.trim().parse::<i32>().ok()) else {
                    if let Some(w) = self.dialogs.parcel_dialogs.renumber.as_mut() {
                        w.error = Some(crate::t!("Enter a number.").into_owned());
                    }
                    return;
                };
                Some(Some((w.name.clone(), w.digits, next, inc)))
            };
        }
        self.dialogs.parcel_dialogs.renumber = None;
        self.active_modal = None;
        self.parcel_renumber_resume(false);
    }

    /// The Renumber tool's path prompt, after its site line (measured:
    /// "Site:  Site 1").
    pub(in crate::app) fn parcel_renumber_resume(&mut self, again: bool) {
        use crate::command::CadCommand;
        let i = self.active_tab;
        let Some((site, _, _)) = self.dialogs.parcel_dialogs.renumbering else { return };
        let name = sites(&self.tabs[i].scene.session.document).into_iter().find(|s| s.0 == site).map(|s| s.1).unwrap_or_default();
        if !again {
            self.command_line.push_info(&format!("{}  {name}", crate::t!("Site:")));
        }
        let c = crate::modules::civil::parcel_layout::RenumberCommand::new(again);
        self.command_line.push_info(&c.prompt());
        self.command_line.set_step_options(c.options());
        self.tabs[i].active_cmd = Some(Box::new(c));
    }

    /// A Renumber path answered: its parcels (of the site) in the order it
    /// crosses them take the next numbers.
    pub(super) fn parcel_renumber_path(&mut self, args: &str) {
        let i = self.active_tab;
        let args = args.trim();
        if args == "S" {
            return self.open_parcel_renumber(true);
        }
        let Some((site, start, increment)) = self.dialogs.parcel_dialogs.renumbering else { return };
        let doc = &self.tabs[i].scene.session.document;
        let mut paths: Vec<Vec<Vector2>> = Vec::new();
        if let Some(rest) = args.strip_prefix('P') {
            for h in rest.split_whitespace().filter_map(|h| u64::from_str_radix(h, 16).ok()) {
                if let Some(e) = doc.get_entity(Handle::new(h)) {
                    if let Ok(points) = crate::app::civil::vertices(e) {
                        paths.push(points.iter().map(|p| Vector2::new(p.0.x, p.0.y)).collect());
                    }
                }
            }
        } else {
            let v: Vec<f64> = args.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            paths.push(v.chunks(2).filter(|c| c.len() == 2).map(|c| Vector2::new(c[0], c[1])).collect());
        }
        let in_site = |h: Handle| match doc.get_entity(h) {
            Some(EntityType::Extended(x)) => match &x.data {
                document::entities::ExtendedEntityData::Civil(a) => a.parcel_site() == Some(site.value()),
                _ => false,
            },
            _ => false,
        };
        // ponytail: the path is walked in small steps (a thousandth of
        // the site's extent) for the parcels it enters; an exact
        // crossing order when a parcel narrower than a step matters.
        let extent = paths.iter().flatten().fold(0.0f64, |m, p| m.max(p.x.abs()).max(p.y.abs())).max(1.0);
        let mut order: Vec<Handle> = Vec::new();
        for path in &paths {
            for w in path.windows(2) {
                let len = ((w[1].x - w[0].x).powi(2) + (w[1].y - w[0].y).powi(2)).sqrt();
                let steps = ((len / (extent * 1e-3)).ceil() as usize).clamp(1, 20_000);
                for k in 0..=steps {
                    let t = k as f64 / steps as f64;
                    let p = Vector2::new(w[0].x + (w[1].x - w[0].x) * t, w[0].y + (w[1].y - w[0].y) * t);
                    if let Some(h) = c3d::parcel_at(doc, p).filter(|h| in_site(*h)) {
                        if !order.contains(&h) {
                            order.push(h);
                        }
                    }
                }
            }
        }
        if !order.is_empty() {
            self.push_undo_snapshot(i, "EDITPARCELNUMBERS");
            let name_of = |doc: &document::CadDocument, h: Handle| match doc.get_entity(h) {
                Some(EntityType::Extended(x)) => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) => a.face_name().map(|n| n.0).filter(|n| !n.is_empty()),
                    _ => None,
                },
                _ => None,
            };
            let doc = &mut self.tabs[i].scene.session.document;
            let result = match self.dialogs.parcel_dialogs.renaming.clone() {
                // Rename: each parcel crossed takes the name, its counter
                // the next value (measured: "LOT-<[Next Counter]>" from 5
                // by 2 with three digits gave LOT-005, LOT-007).
                Some(spec) => {
                    let mut next = spec.as_ref().map_or(0, |s| s.2);
                    let mut r = Ok(());
                    for h in &order {
                        let name = spec.as_ref().map(|(name, digits, _, inc)| {
                            let v = name_fields(doc, *h, site, &name.replace(crate::ui::window::parcel_dialogs::NEXT_COUNTER, &format!("{next:0width$}", width = *digits)));
                            next += inc;
                            v
                        });
                        r = r.and_then(|_| c3d::set_parcel_name(doc, *h, name.as_deref()));
                    }
                    if let Some(Some(s)) = self.dialogs.parcel_dialogs.renaming.as_mut() {
                        s.2 = next;
                    }
                    // A rename sets the site's next manual number to 1
                    // (measured: 50 before renaming four parcels, 1 after;
                    // a second rename from 7 left it at 1).
                    r.and_then(|_| match c3d::site_settings(doc, site) {
                        Some(mut st) if st.next_manual != 1 => {
                            st.next_manual = 1;
                            c3d::set_site_settings(doc, site, &st)
                        }
                        _ => Ok(()),
                    })
                }
                None => {
                    // The names a renumber keeps (or gives back to the
                    // style's template).
                    let names: Vec<(Handle, String)> = order.iter().filter_map(|h| name_of(doc, *h).map(|n| (*h, n))).collect();
                    let template = self.dialogs.parcel_dialogs.renumber_template;
                    c3d::renumber_parcels(doc, site, &order, start, increment).and_then(|_| {
                        if template {
                            return Ok(());
                        }
                        names.iter().try_for_each(|(h, n)| c3d::set_parcel_name(doc, *h, Some(n)))
                    })
                }
            };
            match result {
                Ok(()) => {
                    self.finish_parcel_edit(i, &[]);
                    if self.dialogs.parcel_dialogs.renaming.is_none() {
                        self.dialogs.parcel_dialogs.renumbering = Some((site, start + increment * order.len() as i32, increment));
                    }
                }
                Err(e) => self.command_line.push_error(&e.to_string()),
            }
        }
        self.parcel_renumber_resume(true);
    }

    /// A field of the Renumber window.
    pub(super) fn parcel_renumber_field(&mut self, message: &M) {
        if let Some(w) = self.dialogs.parcel_dialogs.renumber.as_mut() {
            w.error = None;
            match message {
                M::RenumberSite(s) => {
                    if let Some(k) = w.sites.iter().position(|n| n == s) {
                        w.site = k;
                    }
                }
                M::RenumberStart(v) => w.start = v.clone(),
                M::RenumberIncrement(v) => w.increment = v.clone(),
                M::RenumberMode(b) => w.rename = *b,
                M::RenumberTemplate(b) => w.renumber_template = *b,
                M::RenameTemplate(b) => w.rename_template = *b,
                M::RenameName(v) => w.name = v.clone(),
                M::RenameDigits(d) => w.digits = (*d).clamp(1, 5),
                M::RenameStart(v) => w.name_start = v.clone(),
                M::RenameIncrement(v) => w.name_increment = v.clone(),
                M::RenameInsertCounter => {
                    let field = crate::ui::window::parcel_dialogs::NAME_FIELDS.get(w.field).copied().unwrap_or("Next Counter");
                    w.name.push_str(&format!("<[{field}]>"));
                }
                M::RenameField(k) => w.field = *k,
                _ => {}
            }
        }
    }
}
