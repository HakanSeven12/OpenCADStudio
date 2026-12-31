//! Where a command's edits and requests go: each is one of a few families,
//! and each family's function hands it to its `handle_*` method.
//!
//! `EditFamily::of` and `RequestFamily::of` have no wildcard, so a new variant
//! does not compile until it has a family; its arm goes into that family's
//! function. The families keep the locals of their arms out of the stack frame
//! that every click pays for. Only the few results that leave the router a task
//! to run beside its own (`PlacePastedImage`, `QuickCalcPick`, `DropMenu`) are
//! carried out in the router itself.

use super::*;

/// What a [`DocumentEdit`] works on.
enum EditFamily {
    /// What a drawing command commits: entities, dimensions, solids, a live entity.
    Commit,
    /// A hatch, new or edited.
    Hatch,
    /// Block definitions, their parameters and actions, a reference and its clip.
    Block,
    /// Objects moved, copied, arrayed, stretched or grouped.
    Change,
    /// Objects whose own geometry or text changes, or that others take the place of.
    Replace,
    /// Geometric and dimensional constraints.
    Constraint,
    /// Multileaders, dimensions and centre lines edited.
    Annotation,
    /// What comes from another file, the clipboard or typed coordinates.
    Insert,
    /// Layout viewports, layers and matched properties.
    Sheet,
    /// Solids and surfaces.
    Solid,
}

/// What a [`HostRequest`] is about.
enum RequestFamily {
    /// Layouts, plots and what is on screen.
    View,
    /// Text editors, attributes and table cells.
    Text,
    /// Files a command reads, and the clipboard.
    File,
    /// What a running command asks for: a dialog, a check of a pick, its panel.
    Command,
}

impl EditFamily {
    fn of(edit: &DocumentEdit) -> Self {
        use DocumentEdit as E;
        match edit {
            E::CommitEntity(..)
            | E::CommitEntities(..)
            | E::CommitEntitiesAndExit(..)
            | E::CommitEntitiesAndReport(..)
            | E::CommitAndExit(..)
            | E::CommitAndReport(..)
            | E::CommitDimension { .. }
            | E::CommitDimensionsAndExit(..)
            | E::CommitSolid { .. }
            | E::CommitAndEditText(..)
            | E::CommitManyAndEditText { .. }
            | E::CommitExplodedInsert { .. }
            | E::CommitLiveEntity(..)
            | E::UpdateLiveEntity { .. }
            | E::FinalizeLiveEntity(..)
            | E::RemoveLiveEntity(..)
            | E::WipeoutFromPolyline { .. } => Self::Commit,
            E::CommitHatch(..)
            | E::CommitStyledHatch { .. }
            | E::CommitHatchWithBoundaries { .. }
            | E::CommitHatchContinue { .. }
            | E::CommitHatches { .. }
            | E::HatcheditApply { .. } => Self::Hatch,
            E::CreateBlock { .. }
            | E::CreateBlockWithOptions { .. }
            | E::SetBlockParameterGrips { .. }
            | E::SetBlockConstruction { .. }
            | E::EditBlockAuthoring { .. }
            | E::AlignBlockReference { .. }
            | E::PlaceBlockAction { .. }
            | E::EditBlockActionSet { .. }
            | E::AssociateBlockAction { .. }
            | E::EvaluateBlockParameter { .. }
            | E::PlaceBlockSingleParameter { .. }
            | E::PlaceBlockOrientationParameter { .. }
            | E::PlaceBlockDistanceParameter { .. }
            | E::PlaceBlockPointParameter { .. }
            | E::PlaceBlockVisibilityParameter { .. }
            | E::XClip { .. } => Self::Block,
            E::TransformSelected(..)
            | E::TransformSelectedContinue(..)
            | E::MoveLayerCopies(..)
            | E::CopySelected(..)
            | E::CopySelectedAndExit(..)
            | E::BatchCopy(..)
            | E::AssocArray { .. }
            | E::EditAssocArray { .. }
            | E::AlignSelected { .. }
            | E::StretchEntities { .. }
            | E::CreateGroup { .. }
            | E::DeleteGroups { .. } => Self::Change,
            E::ReplaceEntity(..)
            | E::ReplaceMany(..)
            | E::ReplaceManyContinue(..)
            | E::UpdateEntityAndFinish { .. }
            | E::UpdateEntityAndReport { .. }
            | E::LengthenEntity { .. }
            | E::DivideEntity { .. }
            | E::MeasureEntity { .. }
            | E::PeditOp { .. }
            | E::JoinToSource { .. }
            | E::JoinEntities(..)
            | E::BreakEntity { .. }
            | E::DdeditEntity { .. } => Self::Replace,
            E::AddParametricConstraint { .. }
            | E::AddEqualConstraint { .. }
            | E::AddDimensionalConstraint { .. }
            | E::AddRadialConstraint { .. }
            | E::AddAngularConstraint { .. }
            | E::MakeParallel { .. }
            | E::AddFixedConstraint(..)
            | E::AddHorizontalConstraint { .. }
            | E::AddSymmetricConstraint { .. }
            | E::AddPerpendicularConstraint { .. }
            | E::AddTangentConstraint { .. }
            | E::AddConcentricConstraint { .. }
            | E::AddCoincidentConstraint { .. }
            | E::AddAutoCoincidentConstraints { .. }
            | E::AddPointOnEntityConstraint { .. }
            | E::AddEqualDistanceConstraint { .. } => Self::Constraint,
            E::AlignMLeaders { .. }
            | E::CollectMLeaders { .. }
            | E::ReassociateCenterMark { .. }
            | E::ReassociateCenterLine { .. }
            | E::FollowLine(..)
            | E::EditDimensionBreak { .. }
            | E::EditDimensionJog { .. }
            | E::ReassociateDimension { .. }
            | E::SpaceDimensions { .. }
            | E::DistributeDimensions { .. }
            | E::EditDimensions { .. } => Self::Annotation,
            E::DgnImport(..)
            | E::PdfImportFile(..)
            | E::PdfImport(..)
            | E::AttachPointCloud { .. }
            | E::AttachPdfPages { .. }
            | E::AddCogoPoint { .. }
            | E::ConvertCadPoint { .. }
            | E::AddCogoPoints { .. }
            | E::PasteClipboard { .. }
            | E::PlaceLinkedTable(..)
            | E::PlacePastedImage { .. } => Self::Insert,
            E::MviewCreate { .. }
            | E::MviewPlace { .. }
            | E::MviewCreateClipped { .. }
            | E::VpLayerOverride { .. }
            | E::VpLayerUpdate { .. }
            | E::ScaleViewports { .. }
            | E::SetPlotWindow { .. }
            | E::CommitAndZoom { .. }
            | E::SetLayerOn { .. }
            | E::HideXrefLayer(..)
            | E::UnloadReference(..)
            | E::MergeLayers { .. }
            | E::MatchEntityLayer { .. }
            | E::DeleteLayers(..)
            | E::IsolateLayerInViewport { .. }
            | E::VpLayers { .. }
            | E::ListVpLayers(..)
            | E::MatchProperties { .. } => Self::Sheet,
            E::ExtrudeEntities { .. }
            | E::Surfacing(..)
            | E::ThickenEntities { .. }
            | E::PresspullApply { .. }
            | E::RevolveEntities { .. }
            | E::SweepEntities { .. }
            | E::LoftEntities { .. }
            | E::SolidEdgeBlend { .. }
            | E::SolidShell { .. }
            | E::SolidEdit(..)
            | E::ExtractEdges(..)
            | E::SolidSubtract { .. }
            | E::SliceEntities { .. }
            | E::SliceSurfaceEntities { .. } => Self::Solid,
        }
    }
}

impl RequestFamily {
    fn of(request: &HostRequest) -> Self {
        use HostRequest as R;
        match request {
            R::MviewSwitchLayout(..)
            | R::MviewCancelToLayout(..)
            | R::MviewPlaceOnLayout { .. }
            | R::MviewBackToModel { .. }
            | R::PlanSheets(..)
            | R::ZoomToWindow { .. }
            | R::Show { .. }
            | R::TwistView(..)
            | R::QuickPrint(..)
            | R::MultiPlotFramePick(..)
            | R::MultiPlotWindowPick(..) => Self::View,
            R::OpenMTextEditor { .. }
            | R::SuspendForMTextInput { .. }
            | R::SuspendForDimensionText { .. }
            | R::OpenTextEditor { .. }
            | R::SuspendForTextInput { .. }
            | R::EditTextEntity { .. }
            | R::SuspendForTextEdit { .. }
            | R::SetTexteditMode(..)
            | R::EditTableCell { .. }
            | R::AttreqNeeded { .. }
            | R::OpenTxt2MtxtSettings
            | R::TableTemplatePick(..) => Self::Text,
            R::OpenPdfImportSettings
            | R::PdfPassword { .. }
            | R::ReadPdfForImport(..)
            | R::ReadDgnForImport(..)
            | R::ReadPointCloud(..)
            | R::CopyToClipboard { .. } => Self::File,
            R::QSelectSample { .. }
            | R::FilterSample { .. }
            | R::OpenMatchPropSettings(..)
            | R::OpenAutoConstrainSettings
            | R::SetQuickDimensionSnapPriority(..)
            | R::SetBlockActionBars { .. }
            | R::OpenBlockLookupTable { .. }
            | R::CheckConstraintPoint(..)
            | R::CheckHorizontalPoint { .. }
            | R::ShowHatchPanel
            | R::HatchBoundaryMissed(..)
            | R::HatchCloseGap
            | R::HatchReopenGap(..)
            | R::HatchInherit(..)
            | R::StretchWindow { .. }
            | R::PresspullPick { .. }
            | R::QuickCalcPick(..)
            | R::DropMenu { .. }
            | R::ReturnLength(..) => Self::Command,
        }
    }
}

impl OpenCADStudio {
    /// Carry out an edit of the drawing. `Some` is the whole answer; `None`
    /// leaves the router to give the command line its focus back.
    pub(super) fn apply_document_edit(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let CmdResult::Edit(edit) = &result else {
            return None;
        };
        match EditFamily::of(edit) {
            EditFamily::Commit => self.apply_commit_edit(result),
            EditFamily::Hatch => self.apply_hatch_edit(result),
            EditFamily::Block => self.apply_block_edit(result),
            EditFamily::Change => self.apply_change_edit(result),
            EditFamily::Replace => self.apply_replace_edit(result),
            EditFamily::Constraint => self.apply_constraint_edit(result),
            EditFamily::Annotation => self.apply_annotation_edit(result),
            EditFamily::Insert => self.apply_insert_edit(result),
            EditFamily::Sheet => self.apply_sheet_edit(result),
            EditFamily::Solid => self.apply_solid_edit(result),
        }
    }

    /// Answer a request of the running command, as [`Self::apply_document_edit`].
    pub(super) fn answer_host_request(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let CmdResult::Request(request) = &result else {
            return None;
        };
        match RequestFamily::of(request) {
            RequestFamily::View => self.answer_view_request(result),
            RequestFamily::Text => self.answer_text_request(result),
            RequestFamily::File => self.answer_file_request(result),
            RequestFamily::Command => self.answer_command_request(result),
        }
    }

    /// What a drawing command commits: entities, dimensions, solids, a live entity.
    fn apply_commit_edit(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let i = self.active_tab;
        let preserve_commit_style = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.commit_preferences().is_some_and(|c| c.preserve_commit_style()));
        let preserve_commit_layer = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.commit_preferences().is_some_and(|c| c.preserve_commit_layer()));
        match result {
            CmdResult::Edit(DocumentEdit::CommitEntity(entity)) => {
                return self.handle_commit_entity(entity, preserve_commit_layer);
            }
            CmdResult::Edit(DocumentEdit::CommitEntities(entities)) => {
                return self.handle_commit_entities(
                    entities,
                    preserve_commit_style,
                    preserve_commit_layer,
                );
            }
            CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(entities)) => {
                self.handle_commit_entities_and_exit(
                    entities,
                    preserve_commit_style,
                    preserve_commit_layer,
                );
            }
            CmdResult::Edit(DocumentEdit::CommitEntitiesAndReport(entities, message)) => {
                self.handle_commit_entities_and_exit(
                    entities,
                    preserve_commit_style,
                    preserve_commit_layer,
                );
                self.command_line.push_output(&message);
            }
            CmdResult::Edit(DocumentEdit::CommitAndExit(entity)) => {
                return self.handle_commit_and_exit(entity, preserve_commit_layer);
            }
            CmdResult::Edit(DocumentEdit::CommitAndReport(entity, message)) => {
                let task = self.handle_commit_and_exit(entity, preserve_commit_layer);
                self.command_line.push_output(&message);
                return task;
            }
            result @ CmdResult::Edit(DocumentEdit::CommitDimension { .. }) => {
                return self.handle_commit_dimension(result);
            }
            CmdResult::Edit(DocumentEdit::CommitDimensionsAndExit(dimensions)) => {
                self.handle_commit_dimensions_and_exit(dimensions);
            }
            result @ CmdResult::Edit(DocumentEdit::CommitSolid { .. }) => {
                self.handle_commit_solid(result);
            }
            CmdResult::Edit(DocumentEdit::CommitAndEditText(entity)) => {
                return self.handle_commit_and_edit_text(entity);
            }
            CmdResult::Edit(DocumentEdit::CommitManyAndEditText {
                entities,
                edit_index,
                open_editor,
            }) => return self.handle_commit_many_and_edit_text(entities, edit_index, open_editor),
            CmdResult::Edit(DocumentEdit::CommitExplodedInsert { insert, keep_going }) => {
                let i = self.active_tab;
                if let document::EntityType::Insert(ins) = &insert {
                    let name = ins.block_name.clone();
                    self.record_block_insert(&name);
                }
                let pieces = crate::modules::draw::modify::explode::explode_entity(
                    &insert,
                    &self.tabs[i].scene.session.document,
                );
                if keep_going {
                    if let Some(task) = self.handle_commit_entities(
                        pieces,
                        preserve_commit_style,
                        preserve_commit_layer,
                    ) {
                        return Some(task);
                    }
                } else {
                    self.handle_commit_entities_and_exit(
                        pieces,
                        preserve_commit_style,
                        preserve_commit_layer,
                    );
                }
            }
            CmdResult::Edit(DocumentEdit::CommitLiveEntity(entity)) => {
                self.handle_commit_live_entity(entity);
            }
            CmdResult::Edit(DocumentEdit::UpdateLiveEntity {
                handle,
                entity,
                finish,
            }) => {
                self.handle_update_live_entity(handle, entity, finish);
            }
            CmdResult::Edit(DocumentEdit::FinalizeLiveEntity(handle)) => {
                self.handle_finalize_live_entity(handle);
            }
            CmdResult::Edit(DocumentEdit::RemoveLiveEntity(handle)) => {
                self.handle_remove_live_entity(handle);
            }
            CmdResult::Edit(DocumentEdit::WipeoutFromPolyline {
                handle,
                erase_source,
            }) => return self.handle_wipeout_from_polyline(handle, erase_source),
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "apply_commit_edit has no arm for this result"),
        }
        None
    }

    /// A hatch, new or edited.
    fn apply_hatch_edit(&mut self, result: CmdResult) -> Option<Task<Message>> {
        match result {
            CmdResult::Edit(DocumentEdit::CommitHatch(hatch)) => {
                self.handle_commit_hatch(hatch);
            }
            CmdResult::Edit(DocumentEdit::CommitStyledHatch {
                hatch,
                color,
                transparency,
            }) => {
                self.handle_commit_styled_hatch(hatch, color, transparency);
            }
            CmdResult::Edit(DocumentEdit::CommitHatchWithBoundaries {
                hatch,
                boundaries,
                entity_style,
            }) => {
                self.handle_commit_hatch_with_boundaries(hatch, boundaries, entity_style);
            }
            CmdResult::Edit(DocumentEdit::CommitHatchContinue {
                hatch,
                entity_style,
                message,
            }) => {
                self.handle_commit_hatch_continue(hatch, entity_style, message);
            }
            CmdResult::Edit(DocumentEdit::CommitHatches {
                hatches,
                entity_style,
            }) => {
                self.handle_commit_hatches(hatches, entity_style);
            }
            result @ CmdResult::Edit(DocumentEdit::HatcheditApply { .. }) => {
                return self.handle_hatchedit_apply(result);
            }
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "apply_hatch_edit has no arm for this result"),
        }
        None
    }

    /// Block definitions, their parameters and actions, a reference and its clip.
    fn apply_block_edit(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let i = self.active_tab;
        match result {
            CmdResult::Edit(DocumentEdit::CreateBlock {
                handles,
                name,
                base,
            }) => return self.handle_create_block(handles, name, base),
            CmdResult::Edit(DocumentEdit::CreateBlockWithOptions { options }) => {
                return self.handle_create_block_with_options(options);
            }
            result @ CmdResult::Edit(DocumentEdit::SetBlockParameterGrips { .. }) => {
                return Some(self.set_block_parameter_grips(result));
            }
            result @ CmdResult::Edit(DocumentEdit::SetBlockConstruction { .. }) => {
                return Some(self.set_block_construction(result));
            }
            result @ CmdResult::Edit(DocumentEdit::EditBlockAuthoring { .. }) => {
                return Some(self.handle_authoring_edit(result));
            }
            result @ CmdResult::Edit(DocumentEdit::AlignBlockReference { .. }) => {
                return Some(self.handle_block_alignment(result));
            }
            result @ (CmdResult::Edit(DocumentEdit::PlaceBlockAction { .. })
            | CmdResult::Edit(DocumentEdit::EditBlockActionSet { .. })
            | CmdResult::Edit(DocumentEdit::AssociateBlockAction { .. })
            | CmdResult::Edit(DocumentEdit::EvaluateBlockParameter { .. })) => {
                return Some(self.handle_block_action_result(result));
            }
            result @ CmdResult::Edit(DocumentEdit::PlaceBlockSingleParameter { .. }) => {
                return Some(self.handle_place_block_single_parameter(result));
            }
            result @ CmdResult::Edit(DocumentEdit::PlaceBlockOrientationParameter { .. }) => {
                return Some(self.handle_place_block_orientation_parameter(result));
            }
            result @ CmdResult::Edit(DocumentEdit::PlaceBlockDistanceParameter { .. }) => {
                return Some(self.handle_place_block_distance_parameter(result));
            }
            result @ CmdResult::Edit(DocumentEdit::PlaceBlockPointParameter { .. }) => {
                return Some(self.handle_place_block_point_parameter(result));
            }
            CmdResult::Edit(DocumentEdit::PlaceBlockVisibilityParameter {
                document_id,
                definition,
                location,
            }) => {
                return Some(self.handle_place_block_visibility_parameter(
                    document_id,
                    definition,
                    location,
                ));
            }
            CmdResult::Edit(DocumentEdit::XClip { inserts, action }) => {
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.apply_xclip(i, inserts, action);
            }
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "apply_block_edit has no arm for this result"),
        }
        None
    }

    /// Objects moved, copied, arrayed, stretched or grouped.
    fn apply_change_edit(&mut self, result: CmdResult) -> Option<Task<Message>> {
        match result {
            CmdResult::Edit(DocumentEdit::TransformSelected(handles, transform)) => {
                return self.handle_transform_selected(handles, transform, false);
            }
            CmdResult::Edit(DocumentEdit::TransformSelectedContinue(handles, transform)) => {
                return self.handle_transform_selected(handles, transform, true);
            }
            CmdResult::Edit(DocumentEdit::MoveLayerCopies(handles, delta)) => {
                let i = self.active_tab;
                // Copy + layer + placement share the snapshot taken before copying.
                self.tabs[i].scene.transform_entities(
                    &handles,
                    &crate::command::EntityTransform::Translate(delta),
                );
                self.tabs[i].dirty = true;
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.refresh_properties();
            }
            CmdResult::Edit(DocumentEdit::CopySelected(handles, transform)) => {
                // Every further copy is placed from the base point, so ortho,
                // polar and a typed distance measure from it, not from the
                // copy just made (#3519).
                let i = self.active_tab;
                if let Some(base) = self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .and_then(|c| c.point_step_details().and_then(|cap| cap.resolved_anchor()))
                {
                    self.point_input.last_point = Some(base);
                    // The dynamic input boxes measure from the base too: the
                    // point path anchored them on the copy just placed.
                    self.sync_dyn_fields();
                }
                return self.handle_copy_selected(handles, transform);
            }
            CmdResult::Edit(DocumentEdit::CopySelectedAndExit(handles, transform)) => {
                if let Some(task) = self.handle_copy_selected(handles, transform) {
                    return Some(task);
                }
                let i = self.active_tab;
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.tabs[i].scene.clear_preview_wire();
                self.restore_pre_cmd_tangent();
                self.refresh_properties();
            }
            CmdResult::Edit(DocumentEdit::BatchCopy(handles, transforms)) => {
                return self.handle_batch_copy(handles, transforms);
            }
            CmdResult::Edit(DocumentEdit::AssocArray {
                handles,
                spec,
                base_point,
            }) => {
                self.handle_assoc_array(handles, spec, base_point);
            }
            CmdResult::Edit(DocumentEdit::EditAssocArray { insert, changes }) => {
                self.handle_edit_assoc_array(insert, changes);
            }
            result @ CmdResult::Edit(DocumentEdit::AlignSelected { .. }) => {
                self.handle_align_selected(result);
            }
            CmdResult::Edit(DocumentEdit::StretchEntities {
                handles,
                whole,
                areas,
                excluded_points,
                delta,
            }) => return self.handle_stretch_entities(handles, whole, areas, excluded_points, delta),
            CmdResult::Edit(DocumentEdit::CreateGroup { handles, name }) => {
                return self.handle_create_group(handles, name);
            }
            CmdResult::Edit(DocumentEdit::DeleteGroups { handles }) => {
                return self.handle_delete_groups(handles);
            }
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "apply_change_edit has no arm for this result"),
        }
        None
    }

    /// Objects whose own geometry or text changes, or that others take the place of.
    fn apply_replace_edit(&mut self, result: CmdResult) -> Option<Task<Message>> {
        match result {
            CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, new_entities)) => {
                return self.handle_replace_entity(handle, new_entities);
            }
            CmdResult::Edit(DocumentEdit::ReplaceMany(replacements, additions)) => {
                return self.handle_replace_many(replacements, additions);
            }
            CmdResult::Edit(DocumentEdit::ReplaceManyContinue(replacements)) => {
                return self.handle_replace_many_continue(replacements);
            }
            CmdResult::Edit(DocumentEdit::UpdateEntityAndFinish { handle, entity }) => {
                return self.handle_update_entity_and_finish(handle, entity);
            }
            CmdResult::Edit(DocumentEdit::UpdateEntityAndReport {
                handle,
                entity,
                message,
            }) => {
                let task = self.handle_update_entity_and_finish(handle, entity);
                self.command_line.push_output(&message);
                return task;
            }
            CmdResult::Edit(DocumentEdit::LengthenEntity {
                handle,
                pick_pt,
                mode,
            }) => return self.handle_lengthen_entity(handle, pick_pt, mode),
            CmdResult::Edit(DocumentEdit::DivideEntity { handle, n, marker }) => {
                self.handle_divide_entity(handle, n, marker);
            }
            result @ CmdResult::Edit(DocumentEdit::MeasureEntity { .. }) => {
                self.handle_measure_entity(result);
            }
            CmdResult::Edit(DocumentEdit::PeditOp { handle, op }) => return Some(self.handle_pedit_op(handle, op)),
            CmdResult::Edit(DocumentEdit::JoinToSource { source, handles }) => {
                return self.handle_join_to_source(source, handles);
            }
            CmdResult::Edit(DocumentEdit::JoinEntities(handles)) => return self.handle_join_entities(handles),
            CmdResult::Edit(DocumentEdit::BreakEntity { handle, p1, p2 }) => {
                return self.handle_break_entity(handle, p1, p2);
            }
            CmdResult::Edit(DocumentEdit::DdeditEntity { handle, new_text }) => {
                return self.handle_ddedit_entity(handle, new_text);
            }
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "apply_replace_edit has no arm for this result"),
        }
        None
    }

    /// Geometric and dimensional constraints.
    fn apply_constraint_edit(&mut self, result: CmdResult) -> Option<Task<Message>> {
        match result {
            result @ CmdResult::Edit(DocumentEdit::AddParametricConstraint { .. }) => {
                return self.handle_add_parametric_constraint(result);
            }
            result @ CmdResult::Edit(DocumentEdit::AddEqualConstraint { .. }) => {
                return self.handle_add_equal_constraint(result);
            }
            result @ CmdResult::Edit(DocumentEdit::AddDimensionalConstraint { .. }) => {
                return self.handle_add_dimensional_constraint(result);
            }
            result @ CmdResult::Edit(DocumentEdit::AddRadialConstraint { .. }) => {
                return self.handle_add_radial_constraint(result);
            }
            result @ CmdResult::Edit(DocumentEdit::AddAngularConstraint { .. }) => {
                return self.handle_add_angular_constraint(result);
            }
            result @ CmdResult::Edit(DocumentEdit::MakeParallel { .. }) => return Some(self.handle_make_parallel(result)),
            CmdResult::Edit(DocumentEdit::AddFixedConstraint(pick)) => return Some(self.handle_add_fixed_constraint(pick)),
            result @ CmdResult::Edit(DocumentEdit::AddHorizontalConstraint { .. }) => {
                return self.handle_add_horizontal_constraint(result);
            }
            CmdResult::Edit(DocumentEdit::AddSymmetricConstraint {
                selection,
                axis,
                label,
            }) => return self.handle_add_symmetric_constraint(selection, axis, label),
            result @ CmdResult::Edit(DocumentEdit::AddPerpendicularConstraint { .. }) => {
                return self.handle_add_perpendicular_constraint(result);
            }
            CmdResult::Edit(DocumentEdit::AddTangentConstraint {
                first,
                second,
                label,
            }) => return self.handle_add_tangent_constraint(first, second, label),
            CmdResult::Edit(DocumentEdit::AddConcentricConstraint {
                first,
                second,
                label,
            }) => return self.handle_add_concentric_constraint(first, second, label),
            result @ CmdResult::Edit(DocumentEdit::AddCoincidentConstraint { .. }) => {
                return self.handle_add_coincident_constraint(result);
            }
            CmdResult::Edit(DocumentEdit::AddAutoCoincidentConstraints { handles }) => {
                self.handle_add_auto_coincident_constraints(handles);
            }
            result @ CmdResult::Edit(DocumentEdit::AddPointOnEntityConstraint { .. }) => {
                return self.handle_add_point_on_entity_constraint(result);
            }
            CmdResult::Edit(DocumentEdit::AddEqualDistanceConstraint { points, label }) => {
                return self.handle_add_equal_distance_constraint(points, label);
            }
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "apply_constraint_edit has no arm for this result"),
        }
        None
    }

    /// Multileaders, dimensions and centre lines edited.
    fn apply_annotation_edit(&mut self, result: CmdResult) -> Option<Task<Message>> {
        match result {
            CmdResult::Edit(DocumentEdit::AlignMLeaders {
                handles,
                reference,
                mode,
                spacing,
                from,
                to,
            }) => {
                self.handle_align_mleaders(handles, reference, mode, spacing, from, to);
            }
            CmdResult::Edit(DocumentEdit::CollectMLeaders {
                handles,
                point,
                layout,
            }) => {
                self.handle_collect_mleaders(handles, point, layout);
            }
            CmdResult::Edit(DocumentEdit::ReassociateCenterMark {
                target,
                source,
                point,
            }) => return self.handle_reassociate_center_mark(target, source, point),
            CmdResult::Edit(DocumentEdit::ReassociateCenterLine {
                target,
                first,
                second,
            }) => return self.handle_reassociate_center_line(target, first, second),
            CmdResult::Edit(DocumentEdit::FollowLine(edit)) => return self.handle_follow_line(edit),
            CmdResult::Edit(DocumentEdit::EditDimensionBreak {
                dimensions,
                operation,
            }) => {
                self.handle_edit_dimension_break(dimensions, operation);
            }
            CmdResult::Edit(DocumentEdit::EditDimensionJog { dimension, point }) => {
                self.handle_edit_dimension_jog(dimension, point);
            }
            CmdResult::Edit(DocumentEdit::ReassociateDimension {
                dimension,
                target,
                last,
            }) => {
                self.handle_reassociate_dimension(dimension, target, last);
            }
            CmdResult::Edit(DocumentEdit::SpaceDimensions {
                base,
                others,
                spacing,
            }) => {
                self.handle_space_dimensions(base, others, spacing);
            }
            CmdResult::Edit(DocumentEdit::DistributeDimensions {
                base,
                dimensions,
                offset,
            }) => {
                self.handle_distribute_dimensions(base, dimensions, offset);
            }
            CmdResult::Edit(DocumentEdit::EditDimensions { handles, operation }) => {
                self.handle_edit_dimensions(handles, operation);
            }
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "apply_annotation_edit has no arm for this result"),
        }
        None
    }

    /// What comes from another file, the clipboard or typed coordinates.
    fn apply_insert_edit(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let i = self.active_tab;
        match result {
            CmdResult::Edit(DocumentEdit::DgnImport(request)) => {
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                return Some(self.run_dgn_import(i, request));
            }
            CmdResult::Edit(DocumentEdit::PdfImportFile(import)) => {
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                return Some(self.run_pdf_import(
                    i,
                    crate::app::commands::pdf_import::PdfImportSource::File(import),
                ));
            }
            CmdResult::Edit(DocumentEdit::PdfImport(request)) => {
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                return Some(self.run_pdf_import(
                    i,
                    crate::app::commands::pdf_import::PdfImportSource::Underlay(request),
                ));
            }
            CmdResult::Edit(DocumentEdit::AttachPointCloud { placement, message }) => {
                let label = self.history_label_from_active_cmd(i, "POINTCLOUDATTACH");
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.command_line.push_output(&message);
                self.restore_pre_cmd_tangent();
                return Some(self.attach_point_cloud(i, label, placement));
            }
            CmdResult::Edit(DocumentEdit::AttachPdfPages {
                kind,
                path,
                pages,
                auto_place,
            }) => {
                let label = self.history_label_from_active_cmd(i, "PDFATTACH");
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                let placed = self.attach_pdf_pages(i, label, kind, &path, pages, auto_place);
                self.restore_pre_cmd_tangent();
                return Some(placed);
            }
            CmdResult::Edit(DocumentEdit::AddCogoPoint { position, description, elevation, echo, then }) => {
                self.add_created_cogo_point(position, description, elevation, echo);
                if let Some(line) = then {
                    self.command_line.push_output(&line);
                }
                let _ = self.handle_need_point();
            }
            CmdResult::Edit(DocumentEdit::ConvertCadPoint { handle, at, description, more }) => {
                self.add_created_cogo_point(at, description, Some(at.z), false);
                self.tabs[i].scene.erase_entities(&[handle]);
                if more {
                    let _ = self.handle_need_point();
                } else {
                    use crate::command::CadCommand;
                    let next = crate::modules::civil::point_convert::selection();
                    self.command_line.push_info(&next.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(next));
                }
            }
            CmdResult::Edit(DocumentEdit::AddCogoPoints { points, lines, done }) => {
                for line in &lines {
                    self.command_line.push_output(line);
                }
                for (position, description, elevation) in points {
                    self.add_created_cogo_point(position, description, elevation, false);
                }
                if done {
                    self.handle_done();
                } else {
                    let _ = self.handle_need_point();
                }
            }
            CmdResult::Edit(DocumentEdit::PasteClipboard { base_pt }) => {
                self.handle_paste_clipboard(base_pt);
            }
            CmdResult::Edit(DocumentEdit::PlaceLinkedTable(link)) => {
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.tabs[i].scene.clear_preview_wire();
                self.restore_pre_cmd_tangent();
                self.place_linked_table(link);
            }
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "apply_insert_edit has no arm for this result"),
        }
        None
    }

    /// Layout viewports, layers and matched properties.
    fn apply_sheet_edit(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let i = self.active_tab;
        match result {
            CmdResult::Edit(DocumentEdit::MviewCreate {
                viewport,
                preserve_view,
            }) => {
                self.handle_mview_create(*viewport, preserve_view, None, false);
            }
            CmdResult::Edit(DocumentEdit::MviewPlace {
                viewport,
                scale,
                lock,
            }) => {
                self.handle_mview_create(*viewport, true, scale, lock);
            }
            CmdResult::Edit(DocumentEdit::MviewCreateClipped {
                boundary,
                boundary_handle,
                target,
            }) => {
                if !target.is_null() {
                    self.handle_vpclip(target, boundary, boundary_handle);
                } else if let Some(task) =
                    self.handle_mview_create_clipped(boundary, boundary_handle)
                {
                    return Some(task);
                }
            }
            CmdResult::Edit(DocumentEdit::VpLayerOverride {
                vp_handle,
                layer,
                channel,
                value,
            }) => {
                self.handle_vp_layer_override(vp_handle, &layer, channel, &value);
            }
            CmdResult::Edit(DocumentEdit::VpLayerUpdate {
                vp_handle,
                freeze,
                thaw,
            }) => {
                self.handle_vp_layer_update(vp_handle, freeze, thaw);
            }
            CmdResult::Edit(DocumentEdit::ScaleViewports { handles, factor }) => {
                self.handle_scale_viewports(handles, factor);
            }
            CmdResult::Edit(DocumentEdit::SetPlotWindow { p1, p2 }) => {
                self.handle_set_plot_window(p1, p2);
            }
            CmdResult::Edit(DocumentEdit::CommitAndZoom { entity, p1, p2 }) => {
                self.handle_commit_entities_and_exit(vec![entity], false, false);
                self.handle_zoom_to_window(p1, p2);
            }
            CmdResult::Edit(DocumentEdit::SetLayerOn { layer, on }) => self.set_layer_on_from_command(i, &layer, on),
            CmdResult::Edit(DocumentEdit::HideXrefLayer(layer)) => {
                self.handle_done();
                self.set_layer_on_from_command(i, &layer, false);
            }
            CmdResult::Edit(DocumentEdit::UnloadReference(key)) => {
                self.handle_done();
                self.unload_picked_reference(key);
            }
            CmdResult::Edit(DocumentEdit::MergeLayers { sources, target }) => {
                self.handle_merge_layers(sources, target);
            }
            CmdResult::Edit(DocumentEdit::MatchEntityLayer { dest, to, copy }) => {
                self.handle_match_entity_layer(dest, to, copy);
            }
            CmdResult::Edit(DocumentEdit::DeleteLayers(layers)) => {
                self.handle_done();
                self.delete_layers(i, &layers);
            }
            CmdResult::Edit(DocumentEdit::IsolateLayerInViewport { layer, viewport }) => {
                self.isolate_layer_in_viewport(&layer, viewport)
            }
            CmdResult::Edit(DocumentEdit::VpLayers { viewports, action, layers }) => {
                self.handle_vp_layers(&viewports, action, &layers)
            }
            CmdResult::Edit(DocumentEdit::ListVpLayers(viewport)) => self.list_viewport_layers(viewport),
            CmdResult::Edit(DocumentEdit::MatchProperties { dest, src }) => {
                return self.handle_match_properties(dest, src);
            }
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "apply_sheet_edit has no arm for this result"),
        }
        None
    }

    /// Solids and surfaces.
    fn apply_solid_edit(&mut self, result: CmdResult) -> Option<Task<Message>> {
        match result {
            // ── EXTRUDE ────────────────────────────────────────────────────
            result @ CmdResult::Edit(DocumentEdit::ExtrudeEntities { .. }) => {
                return self.handle_extrude_entities(result);
            }
            // Carried out at once; the command then ends as any other does.
            CmdResult::Edit(DocumentEdit::Surfacing(request)) => {
                let _ = self.handle_surfacing(*request);
            }
            CmdResult::Edit(DocumentEdit::ThickenEntities { handles, distance }) => {
                return self.handle_thicken_entities(handles, distance);
            }
            CmdResult::Edit(DocumentEdit::PresspullApply {
                targets,
                distance,
                color: _,
            }) => {
                self.handle_presspull_apply(targets, distance);
            }
            // ── REVOLVE ────────────────────────────────────────────────────
            result @ CmdResult::Edit(DocumentEdit::RevolveEntities { .. }) => {
                return self.handle_revolve_entities(result);
            }
            // ── SWEEP ─────────────────────────────────────────────────────
            result @ CmdResult::Edit(DocumentEdit::SweepEntities { .. }) => {
                self.handle_sweep_entities(result);
            }
            // ── LOFT ──────────────────────────────────────────────────────
            result @ CmdResult::Edit(DocumentEdit::LoftEntities { .. }) => {
                return self.handle_loft_entities(result);
            }
            result @ CmdResult::Edit(DocumentEdit::SolidEdgeBlend { .. }) => {
                return Some(self.handle_solid_edge_blend(result))
            }
            CmdResult::Edit(DocumentEdit::SolidShell {
                handle,
                actions,
                distance,
            }) => return Some(self.handle_solid_shell(handle, actions, distance)),
            CmdResult::Edit(DocumentEdit::SolidEdit(request)) => return Some(self.handle_solid_edit(*request)),
            CmdResult::Edit(DocumentEdit::ExtractEdges(handles)) => return Some(self.handle_extract_edges(handles)),
            CmdResult::Edit(DocumentEdit::SolidSubtract {
                bases,
                cutters,
                convert_meshes,
            }) => return Some(self.handle_solid_subtract(bases, cutters, convert_meshes)),
            CmdResult::Edit(DocumentEdit::SliceEntities {
                targets,
                plane,
                keep_point,
            }) => return Some(self.handle_slice_entities(targets, plane, keep_point)),
            CmdResult::Edit(DocumentEdit::SliceSurfaceEntities {
                targets,
                cutter,
                keep_point,
            }) => return Some(self.handle_slice_surface_entities(targets, *cutter, keep_point)),
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "apply_solid_edit has no arm for this result"),
        }
        None
    }

    /// `read` runs in the background while the command prompts for its next step.
    fn with_next_prompt(&mut self, read: Task<Message>) -> Task<Message> {
        match self.handle_need_point() {
            Some(task) => Task::batch([read, task]),
            None => read,
        }
    }

    /// Layouts, plots and what is on screen.
    fn answer_view_request(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let i = self.active_tab;
        match result {
            CmdResult::Request(HostRequest::MviewSwitchLayout(layout)) => return Some(self.handle_mview_switch_layout(layout)),
            CmdResult::Request(HostRequest::MviewCancelToLayout(layout)) => {
                return Some(self.handle_mview_cancel_to_layout(layout))
            }
            CmdResult::Request(HostRequest::MviewPlaceOnLayout { layout, view }) => {
                return Some(self.handle_mview_place_on_layout(layout, *view))
            }
            CmdResult::Request(HostRequest::MviewBackToModel { first_open }) => {
                if first_open {
                    let scene = &mut self.tabs[i].scene;
                    let layout = scene.session.current_layout.clone();
                    scene.add_layout_default_viewport(&layout);
                }
                return Some(self.handle_mview_cancel_to_layout("Model".to_string()));
            }
            CmdResult::Request(HostRequest::PlanSheets(request)) => {
                self.plan_sheets_make(i, &request)
            }
            CmdResult::Request(HostRequest::ZoomToWindow { p1, p2 }) => {
                self.handle_zoom_to_window(p1, p2);
            }
            CmdResult::Request(HostRequest::Show { p1, p2 }) => {
                let i = self.active_tab;
                self.tabs[i].scene.remember_current_view();
                self.tabs[i]
                    .scene
                    .zoom_to_window(p1, p2);
                // The step that asked can offer other options now, as HATCH
                // does once a gap is on screen.
                if let Some(command) = &self.tabs[i].active_cmd {
                    let options = command.options();
                    self.command_line.set_step_options(options);
                }
            }
            CmdResult::Request(HostRequest::TwistView(twist)) => {
                self.handle_twist_view(twist);
            }
            CmdResult::Request(HostRequest::QuickPrint(handles)) => return Some(self.handle_quick_print(handles)),
            CmdResult::Request(HostRequest::MultiPlotFramePick(handle)) => self.finish_multiplot_frame_pick(handle),
            CmdResult::Request(HostRequest::MultiPlotWindowPick(corners)) => self.finish_multiplot_window_pick(corners),
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "answer_view_request has no arm for this result"),
        }
        None
    }

    /// Text editors, attributes and table cells.
    fn answer_text_request(&mut self, result: CmdResult) -> Option<Task<Message>> {
        match result {
            result @ CmdResult::Request(HostRequest::OpenMTextEditor { .. }) => {
                self.handle_open_mtext_editor(result);
            }
            CmdResult::Request(HostRequest::SuspendForMTextInput {
                pos,
                initial,
                height,
            }) => {
                self.handle_suspend_for_mtext_input(pos, initial, height);
            }
            CmdResult::Request(HostRequest::SuspendForDimensionText { pos, initial }) => {
                let height = self.tabs[self.active_tab]
                    .scene
                    .creation_dimension_text_height();
                self.handle_suspend_for_mtext_input(pos, initial, height);
            }
            result @ CmdResult::Request(HostRequest::OpenTextEditor { .. }) => {
                self.handle_open_text_editor(result);
            }
            CmdResult::Request(HostRequest::SuspendForTextInput { pos, entity }) => {
                self.handle_suspend_for_text_input(pos, entity);
            }
            CmdResult::Request(HostRequest::EditTextEntity { handle }) => return Some(self.handle_edit_text_entity(handle)),
            CmdResult::Request(HostRequest::SuspendForTextEdit { handle }) => {
                return Some(self.handle_suspend_for_text_edit(handle))
            }
            CmdResult::Request(HostRequest::SetTexteditMode(val)) => {
                self.handle_set_textedit_mode(val);
            }
            CmdResult::Request(HostRequest::EditTableCell { handle, point }) => {
                return self.handle_edit_table_cell(handle, point);
            }
            CmdResult::Request(HostRequest::AttreqNeeded { block_name }) => {
                return self.handle_attreq_needed(block_name);
            }
            CmdResult::Request(HostRequest::OpenTxt2MtxtSettings) => self.open_txt2mtxt_settings(),
            CmdResult::Request(HostRequest::TableTemplatePick(handle)) => self.table_template_pick_done(handle),
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "answer_text_request has no arm for this result"),
        }
        None
    }

    /// Files a command reads, and the clipboard.
    fn answer_file_request(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let i = self.active_tab;
        match result {
            CmdResult::Request(HostRequest::OpenPdfImportSettings) => self.open_pdf_import_settings(),
            CmdResult::Request(HostRequest::PdfPassword {
                path,
                input,
                stage,
                remembered,
                attach,
            }) => return Some(self.handle_pdf_password(path, input, stage, remembered, attach)),
            CmdResult::Request(HostRequest::ReadPdfForImport(path)) => {
                let read = self.read_pdf_for_import_prompt(i, path);
                return Some(self.with_next_prompt(read));
            }
            CmdResult::Request(HostRequest::ReadDgnForImport(path)) => {
                let read = self.read_dgn_for_import_prompt(i, path);
                return Some(self.with_next_prompt(read));
            }
            CmdResult::Request(HostRequest::ReadPointCloud(path, sender)) => {
                let read = self.read_point_cloud_for_prompt(i, path, sender);
                return Some(self.with_next_prompt(read));
            }
            CmdResult::Request(HostRequest::CopyToClipboard { handles, base }) => {
                self.handle_copy_to_clipboard(handles, base);
            }
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "answer_file_request has no arm for this result"),
        }
        None
    }

    /// What a running command asks for: a dialog, a check of a pick, its panel.
    fn answer_command_request(&mut self, result: CmdResult) -> Option<Task<Message>> {
        match result {
            CmdResult::Request(HostRequest::QSelectSample {
                state,
                tab_id,
                handle,
            }) => {
                self.finish_qselect_sample(*state, tab_id, handle);
            }
            CmdResult::Request(HostRequest::FilterSample {
                state,
                tab_id,
                handle,
            }) => {
                self.finish_filter_sample(*state, tab_id, handle);
            }
            CmdResult::Request(HostRequest::OpenMatchPropSettings(src)) => self.open_matchprop_settings(src),
            CmdResult::Request(HostRequest::OpenAutoConstrainSettings) => {
                self.handle_open_auto_constrain_settings();
            }
            CmdResult::Request(HostRequest::SetQuickDimensionSnapPriority(priority)) => {
                self.handle_set_quick_dimension_snap_priority(priority);
            }
            CmdResult::Request(HostRequest::SetBlockActionBars {
                document,
                definition,
                mode,
                parameters,
            }) => {
                return Some(self.set_action_bars(document, definition, mode, parameters));
            }
            CmdResult::Request(HostRequest::OpenBlockLookupTable {
                document,
                definition,
                name,
            }) => {
                return Some(self.open_lookup_table_from_action(document, definition, name));
            }
            CmdResult::Request(HostRequest::CheckConstraintPoint(pick)) => {
                return Some(self.handle_check_constraint_point(pick))
            }
            CmdResult::Request(HostRequest::CheckHorizontalPoint { kind, pick }) => {
                return Some(self.handle_check_horizontal_point(kind, pick))
            }
            CmdResult::Request(HostRequest::ShowHatchPanel) => {
                self.hatch_ui.hatch_panel_shown = true;
                self.hatch_reprompt();
            }
            CmdResult::Request(HostRequest::HatchBoundaryMissed(lead)) => self.hatch_boundary_missed(lead),
            CmdResult::Request(HostRequest::HatchCloseGap) => return Some(self.hatch_close_gap()),
            CmdResult::Request(HostRequest::HatchReopenGap(changed)) => {
                return Some(self.hatch_reopen_gap(changed))
            }
            CmdResult::Request(HostRequest::HatchInherit(handle)) => self.hatch_inherit(handle),
            CmdResult::Request(HostRequest::ReturnLength(length)) => return Some(self.return_length(length)),
            CmdResult::Request(HostRequest::StretchWindow { state, action }) => {
                self.handle_stretch_window(state, action);
            }
            result @ CmdResult::Request(HostRequest::PresspullPick { .. }) => {
                self.handle_presspull_pick(result);
            }
            // Only a variant that has a family but no arm here gets this far.
            _ => debug_assert!(false, "answer_command_request has no arm for this result"),
        }
        None
    }
}
