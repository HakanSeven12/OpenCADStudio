//! Grading Properties and the grading styles' windows.

use super::*;

impl OpenCADStudio {
    /// Create Grading Group's surface style Copy Current Selection: a copy
    /// "<name> [Copy]" (measured for the style lists' copies) picked in
    /// the list.
    pub(super) fn copy_group_surface_style(&mut self) {
        let i = self.active_tab;
        let Some(GradingWindow::CreateGroup(w)) = self.dialogs.grading_dialogs.windows.last() else { return };
        let Some((source, style)) = w.styles.get(w.style).map(|s| (s.0.clone(), Handle::new(s.1))) else { return };
        let taken: Vec<String> = w.styles.iter().map(|s| s.0.clone()).collect();
        let base = format!("{source} [Copy]");
        let name = if taken.contains(&base) { crate::app::commands::surfaces::numbered(&base, &taken) } else { base };
        let user = crate::app::commands::parcels::user_name();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        self.push_undo_snapshot(i, "CREATEGRADINGGROUP");
        let doc = &mut self.tabs[i].scene.session.document;
        match c3d::duplicate_style(doc, style, &name, &user, now) {
            Ok(_) => {
                self.tabs[i].dirty = true;
                let styles = surface_styles(&self.tabs[i].scene.session.document);
                if let Some(GradingWindow::CreateGroup(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                    w.style = styles.iter().position(|s| s.0 == name).unwrap_or(w.style);
                    w.styles = styles;
                }
            }
            Err(e) => {
                self.discard_last_undo_entry(i);
                if let Some(GradingWindow::CreateGroup(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                    w.error = Some(e.to_string());
                }
            }
        }
    }

    /// Grading Properties of `grading`; OK or Cancel gives the prompt back
    /// (measured).
    pub(super) fn open_grading_props(&mut self, grading: Handle, link: &grading::Link) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let groups: Vec<(String, u64, String)> = groups(doc).into_iter().map(|g| (g.0, g.1, group_description(doc, Handle::new(g.1)))).collect();
        let styles = grading_style_names(doc);
        let at = |name: &str| styles.iter().position(|s| s == name).unwrap_or(0);
        let w = GradingPropsWindow {
            grading: grading.value(),
            group: groups.iter().position(|g| g.1 == link.group.value()).unwrap_or(0),
            groups,
            cut_style: at(&link.styles[0]),
            fill_style: at(&link.styles[1]),
            styles,
            criteria: link.criteria.clone(),
            set: self.grading_doc().sets.iter().find(|s| s.1.iter().any(|c| c.name == link.criteria)).map_or_else(|| "Basic Set".into(), |s| s.0.clone()),
            error: None,
            folds: self.dialogs.grading_dialogs.folds,
            style_menu: None,
            style_last: Default::default(),
        };
        self.dialogs.grading_dialogs.then = Some(Then::Resume(AtFor::Properties));
        self.grading_window(GradingWindow::GradingProps(w));
    }

    /// Grading Properties' OK: the group and the styles written.
    pub(super) fn grading_props_ok(&mut self, w: &GradingPropsWindow) {
        let i = self.active_tab;
        let grading = Handle::new(w.grading);
        let doc = &self.tabs[i].scene.session.document;
        let Some(mut link) = doc.get_entity(grading).and_then(grading::link_of) else { return self.grading_pop() };
        let group = w.groups.get(w.group).map(|g| Handle::new(g.1)).unwrap_or(link.group);
        let styles = [w.styles.get(w.cut_style).cloned().unwrap_or_default(), w.styles.get(w.fill_style).cloned().unwrap_or_default()];
        if group == link.group && styles == link.styles {
            return self.grading_pop();
        }
        self.push_undo_snapshot(i, "GRADINGPROPERTIES");
        let doc = &mut self.tabs[i].scene.session.document;
        let mut result = Ok(());
        if styles != link.styles {
            link.styles = styles;
            result = grading::set_link(doc, grading, link.clone());
        }
        if result.is_ok() && group != link.group {
            result = grading::move_to_group(doc, grading, group);
        }
        match result {
            Ok(()) => {
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.grading_modified();
                self.grading_pop();
            }
            Err(e) => {
                self.discard_last_undo_entry(i);
                if let Some(GradingWindow::GradingProps(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                    w.error = Some(e);
                }
            }
        }
    }

    /// Create New, Copy Current Selection or Edit Current Selection of a
    /// Grading Properties style list: the grading style window over it,
    /// on the list's style (measured: New starts from the collection's
    /// settings as "New Grading Style" made by the user; Copy is "<name>
    /// [Copy]" keeping the creator).
    pub(super) fn open_grading_style(&mut self, fill: bool, act: StyleAct) {
        let Some(GradingWindow::GradingProps(w)) = self.dialogs.grading_dialogs.windows.last() else { return };
        let current = w.styles.get(if fill { w.fill_style } else { w.cut_style }).cloned().unwrap_or_default();
        self.open_grading_style_of(current, fill, None, act);
    }

    /// The Grading Style window for `current` (`act`: new from it, a copy
    /// or itself); `tools`: opened from the pallet's style list.
    pub(super) fn open_grading_style_of(&mut self, current: String, fill: bool, tools: Option<u8>, act: StyleAct) {
        let i = self.active_tab;
        let doc = &self.tabs[i].scene.session.document;
        let taken = grading_style_names(doc);
        let Some(source) = grading_style_record(doc, &current) else { return };
        let (Some(mut st), Some(info)) = (c3d::grading_style_settings(doc, source), c3d::parcel_style_info(doc, source)) else {
            if let Some(GradingWindow::GradingProps(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                w.error = Some(crate::t!("The style cannot be read.").into_owned());
            }
            return;
        };
        let user = crate::app::commands::parcels::user_name();
        let now = crate::app::commands::parcels::local_stamp(Some(crate::app::commands::parcels::now_secs()));
        // As for parcel styles: "<name> (2)", "<name> [Copy 1]" once taken.
        let unused = |n: &String| !taken.iter().any(|s| s.eq_ignore_ascii_case(n));
        let free = |base: String| std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} ({n})"))).find(|n| unused(n)).unwrap_or(base);
        let copy_name = std::iter::once(format!("{current} [Copy]")).chain((1..).map(|n| format!("{current} [Copy {n}]"))).find(|n| unused(n)).unwrap_or_default();
        let (name, description, created_by, created, modified_by, modified) = match act {
            StyleAct::New => {
                let collection = doc.objects.get(&source).and_then(arch).map(|a| a.owner);
                if let Some(defaults) = collection.and_then(|c| c3d::grading_style_settings(doc, c)) {
                    st = c3d::GradingStyleSettings { size_type: 0, percent: 0.02, plotted: 2.0, fixed: 2.0, slope_pattern: Handle::new(0), slope_range: false, slope_min: 1.0 / 6.0, slope_max: 2.0, lists: defaults.lists };
                }
                (free(crate::t!("New Grading Style").into_owned()), String::new(), user.clone(), now.clone(), user, now)
            }
            StyleAct::Copy => (copy_name, info.description.clone(), info.created_by.clone(), now.clone(), user, now),
            _ => (info.name.clone(), info.description.clone(), info.created_by.clone(), crate::app::commands::parcels::local_stamp(info.created), info.modified_by.clone(), crate::app::commands::parcels::local_stamp(info.modified)),
        };
        let patterns = slope_patterns(doc);
        let rows = st.lists.iter().map(|l| l.iter().enumerate().map(|(k, c)| crate::app::commands::parcels::style_row(doc, GRADING_COMPONENTS.get(k).copied().unwrap_or(""), c)).collect()).collect();
        let window = GradingStyleWindow {
            source: source.value(),
            act,
            fill,
            tools,
            title: name.clone(),
            tab: 0,
            name,
            description: Multiline::new(&description),
            created_by,
            created,
            modified_by,
            modified,
            size_type: st.size_type.clamp(0, 2) as usize,
            sizes: [format!("{}%", plain(st.percent * 100.0)), format!("{:.2}mm", st.plotted * 1000.0), format!("{:.3}m", st.fixed)],
            slope_pattern: st.slope_pattern.value() != 0,
            pattern: patterns.iter().position(|p| p.1 == st.slope_pattern.value()).unwrap_or(0),
            patterns,
            slope_range: st.slope_range,
            slope_min: slope_ratio(st.slope_min),
            slope_max: slope_ratio(st.slope_max),
            view: 0,
            rows,
            layers: doc.layers.iter().map(|l| l.name.clone()).collect(),
            layer_colors: doc.layers.iter().map(|l| (l.name.clone(), component_rgb(doc, &c3d::ParcelStyleComponent { visible: true, color: document::types::Color::ByLayer, layer: l.handle, linetype: Handle::new(0), lineweight: -1, linetype_scale: 1.0 }).unwrap_or((255, 255, 255)))).collect(),
            linetypes: doc.line_types.iter().map(|l| l.name.clone()).collect(),
            error: None,
        };
        self.grading_window(GradingWindow::Style(Box::new(window)));
    }

    /// Style Detail of a Grading Properties style list.
    pub(super) fn open_grading_style_detail(&mut self, fill: bool) {
        let i = self.active_tab;
        let Some(GradingWindow::GradingProps(w)) = self.dialogs.grading_dialogs.windows.last() else { return };
        let current = if fill { w.fill_style } else { w.cut_style };
        let names = w.styles.clone();
        let doc = &self.tabs[i].scene.session.document;
        let mut infos = Vec::new();
        let mut looks = Vec::new();
        for name in &names {
            let h = grading_style_record(doc, name);
            let info = h.and_then(|h| c3d::parcel_style_info(doc, h));
            infos.push(info.map_or_else(Default::default, |i| [i.description, i.created_by, crate::app::commands::parcels::local_stamp(i.created), i.modified_by, crate::app::commands::parcels::local_stamp(i.modified)]));
            let plan = h.and_then(|h| c3d::grading_style_settings(doc, h)).and_then(|s| s.lists.into_iter().next()).unwrap_or_default();
            looks.push(plan.iter().map(|c| (c.visible, component_rgb(doc, c))).collect());
        }
        self.dialogs.grading_dialogs.detail_fill = fill;
        self.grading_window(GradingWindow::StyleDetail(GradingStyleDetailWindow { names, infos, looks, current, tab: 0 }));
    }

    /// An edit of the grading style window or of Style Detail.
    pub(super) fn grading_style_msg(&mut self, m: StyleMsg) {
        if let StyleMsg::Apply = m {
            return self.grading_style_ok(false);
        }
        let views = ["Plan", "Model"];
        // A page of its own size: the window fits it.
        let mut refit = false;
        match self.dialogs.grading_dialogs.windows.last_mut() {
            Some(GradingWindow::Style(w)) => {
                w.error = None;
                let view = w.view;
                match m {
                    StyleMsg::Tab(k) => {
                        w.tab = k;
                        refit = true;
                    }
                    StyleMsg::Name(s) => w.name = s,
                    StyleMsg::Description(a) => w.description.0.perform(a),
                    StyleMsg::DescriptionText(s) => w.description = Multiline::new(&s),
                    StyleMsg::CreatedBy(s) => w.created_by = s,
                    StyleMsg::SizeAt(k, s) => {
                        if let Some(v) = w.sizes.get_mut(k) {
                            *v = s;
                        }
                    }
                    StyleMsg::SizeType(s) => w.size_type = MARKER_SIZES.iter().position(|x| crate::t!(*x) == s.as_str() || *x == s).unwrap_or(w.size_type),
                    StyleMsg::Size(s) => w.sizes[w.size_type.min(2)] = s,
                    StyleMsg::SlopePattern(b) => w.slope_pattern = b,
                    StyleMsg::Pattern(s) => w.pattern = w.patterns.iter().position(|p| p.0 == s).unwrap_or(w.pattern),
                    StyleMsg::SlopeRange(b) => w.slope_range = b,
                    StyleMsg::Min(s) => w.slope_min = s,
                    StyleMsg::Max(s) => w.slope_max = s,
                    StyleMsg::View(s) => w.view = views.iter().position(|v| crate::t!(*v) == s.as_str() || *v == s).unwrap_or(w.view),
                    StyleMsg::Visible(k, b) => {
                        if let Some(r) = w.rows.get_mut(view).and_then(|r| r.get_mut(k)) {
                            r.visible = b;
                        }
                    }
                    StyleMsg::Field(k, f, v) => {
                        if let Some(r) = w.rows.get_mut(view).and_then(|r| r.get_mut(k)) {
                            match f {
                                StyleField::Layer => r.layer = v,
                                StyleField::Color => r.color = v,
                                StyleField::Linetype => r.linetype = v,
                                StyleField::Scale => r.scale = v,
                                StyleField::Lineweight => r.lineweight = v,
                            }
                        }
                    }
                    _ => {}
                }
            }
            Some(GradingWindow::StyleDetail(w)) => match m {
                StyleMsg::Detail(s) => w.current = w.names.iter().position(|n| *n == s).unwrap_or(w.current),
                StyleMsg::DetailTab(k) => {
                    w.tab = k;
                    refit = true;
                }
                _ => {}
            },
            _ => {}
        }
        if refit {
            self.refit_tool_window(ModalKind::Grading);
        }
    }

    /// OK (`close`) or Apply of the grading style window: the style made,
    /// copied or edited with the window's values, picked in the list it
    /// came from; a bad value leaves the drawing as it was.
    pub(super) fn grading_style_ok(&mut self, close: bool) {
        let i = self.active_tab;
        let Some(GradingWindow::Style(w)) = self.dialogs.grading_dialogs.windows.last().cloned() else { return };
        let name = w.name.trim().to_string();
        let names = grading_style_names(&self.tabs[i].scene.session.document);
        let editing = w.act == StyleAct::Edit;
        let size = |k: usize, unit: &str, scale: f64| w.sizes[k].trim().trim_end_matches(unit).trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).map(|v| v * scale);
        let values = (|| -> Result<(f64, f64, f64, f64, f64), String> {
            if name.is_empty() {
                return Err(crate::t!("The name must be at least one character long.").into_owned());
            }
            if names.iter().any(|s| s.eq_ignore_ascii_case(&name)) && !(editing && w.title.eq_ignore_ascii_case(&name)) {
                return Err(crate::tf!("The name, {}, is already in use.", name).into_owned());
            }
            let number = || crate::t!("Enter a number above 0.").into_owned();
            let sizes = (size(0, "%", 0.01).ok_or_else(number)?, size(1, "mm", 0.001).ok_or_else(number)?, size(2, "m", 1.0).ok_or_else(number)?);
            let slopes = (parse_ratio(&w.slope_min).ok_or_else(number)?, parse_ratio(&w.slope_max).ok_or_else(number)?);
            Ok((sizes.0, sizes.1, sizes.2, slopes.0, slopes.1))
        })();
        let (percent, plotted, fixed, slope_min, slope_max) = match values {
            Ok(v) => v,
            Err(e) => {
                if let Some(GradingWindow::Style(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                    w.error = Some(e);
                }
                return;
            }
        };
        let user = crate::app::commands::parcels::user_name();
        let now = crate::app::commands::parcels::now_secs();
        let source = Handle::new(w.source);
        let description = w.description.text();
        self.push_undo_snapshot(i, "GRADINGPROPERTIES");
        let doc = &mut self.tabs[i].scene.session.document;
        let made = match w.act {
            StyleAct::New => c3d::add_new_grading_style(doc, source, &name, &user, now).and_then(|h| if description.is_empty() { Ok(h) } else { c3d::set_parcel_style_info(doc, h, &name, &description, &user, now).map(|_| h) }),
            StyleAct::Copy => c3d::add_parcel_style(doc, source, &name, &description, &w.created_by, &user, now),
            _ => c3d::set_parcel_style_info(doc, source, &name, &description, &user, now).map(|_| source),
        };
        let result = made.map_err(|e| e.to_string()).and_then(|h| {
            let mut st = c3d::grading_style_settings(doc, h).ok_or_else(|| crate::t!("The style cannot be read.").into_owned())?;
            st.size_type = w.size_type as i32;
            st.percent = percent;
            st.plotted = plotted;
            st.fixed = fixed;
            st.slope_pattern = Handle::new(if w.slope_pattern { w.patterns.get(w.pattern).map_or(0, |p| p.1) } else { 0 });
            st.slope_range = w.slope_range;
            st.slope_min = slope_min;
            st.slope_max = slope_max;
            for (rows, list) in w.rows.iter().zip(st.lists.iter_mut()) {
                for (r, c) in rows.iter().zip(list.iter_mut()) {
                    crate::app::commands::parcels::apply_row(doc, r, c)?;
                }
            }
            c3d::set_grading_style_settings(doc, h, &st, &user, now).map_err(|e| e.to_string())?;
            // Summary's Created By.
            if c3d::parcel_style_info(doc, h).is_some_and(|i| i.created_by != w.created_by) {
                c3d::set_parcel_style_created_by(doc, h, &w.created_by).map_err(|e| e.to_string())?;
            }
            grading::restyle(doc, &name)?;
            Ok(h)
        });
        match result {
            Ok(h) => {
                self.tabs[i].dirty = true;
                let styles = grading_style_names(&self.tabs[i].scene.session.document);
                let d = &mut self.dialogs.grading_dialogs;
                if close {
                    d.windows.pop();
                } else if let Some(GradingWindow::Style(s)) = d.windows.last_mut() {
                    // Apply: the window stays on the style written.
                    s.source = h.value();
                    s.act = StyleAct::Edit;
                    s.title = name.clone();
                    s.modified_by = user;
                    s.modified = crate::app::commands::parcels::local_stamp(Some(now));
                }
                // The lists under it show the style, picked where it came from.
                if let Some(GradingWindow::GradingProps(p)) = d.windows.iter_mut().rev().find(|x| matches!(x, GradingWindow::GradingProps(_))) {
                    let keep = |k: usize| p.styles.get(k).cloned();
                    let (cut, fill) = (keep(p.cut_style), keep(p.fill_style));
                    let renamed = |old: Option<String>| if editing && old.as_deref() == Some(w.title.as_str()) { Some(name.clone()) } else { old };
                    let (cut, fill) = (renamed(cut), renamed(fill));
                    p.styles = styles.clone();
                    let at = |n: Option<String>, k: usize| n.and_then(|n| p.styles.iter().position(|s| *s == n)).unwrap_or(k);
                    p.cut_style = at(cut, p.cut_style);
                    p.fill_style = at(fill, p.fill_style);
                    if let Some(k) = p.styles.iter().position(|s| *s == name) {
                        if w.fill { p.fill_style = k } else { p.cut_style = k }
                    }
                }
                // The infills' list: the style written picked.
                if let Some(GradingWindow::InfillStyle(p)) = d.windows.iter_mut().rev().find(|x| matches!(x, GradingWindow::InfillStyle(_))) {
                    p.styles = styles;
                    p.styles.sort_by_key(|s| s.to_lowercase());
                    p.style = p.styles.iter().position(|s| *s == name).unwrap_or(0);
                }
                // The pallet's list it came from takes the style written; a
                // style renamed keeps its place in the others.
                let id = self.tabs[i].id;
                if let Some(t) = self.dialogs.grading_dialogs.docs.get_mut(&id) {
                    for s in t.styles.iter_mut().chain([&mut t.infill_style]).filter(|s| editing && s.as_deref() == Some(w.title.as_str())) {
                        *s = Some(name.clone());
                    }
                    if let Some(k) = w.tools {
                        t.styles[usize::from(k)] = Some(name.clone());
                    }
                }
                self.reset_modal_geometry();
                self.refit_tool_window(ModalKind::Grading);
                self.active_modal = Some(ModalKind::Grading);
            }
            Err(e) => {
                self.discard_last_undo_entry(i);
                if let Some(GradingWindow::Style(w)) = self.dialogs.grading_dialogs.windows.last_mut() {
                    w.error = Some(e);
                }
            }
        }
    }
}
