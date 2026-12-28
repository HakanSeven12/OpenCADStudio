// The steps TRIM and EXTEND share: the picking modes, the fence and the
// crossing window, Enter and Escape. The commands differ in what a run over
// the picked objects does (`fence_run`).

/// Gives a command with the fields of `TrimCommand` the shared steps.
macro_rules! shared_steps {
    ($command:ty) => {
        impl $command {
            fn choose_mode(&mut self, text: &str) -> Option<CmdResult> {
                let (result, rebuild) = choose_mode(&mut self.mode, &mut self.edge_set, text)?;
                match text.trim().to_uppercase().as_str() {
                    "Q" | "QUICK" => {
                        self.quick = true;
                        self.implied_edges = false;
                        self.selection_previous_quick = None;
                    }
                    "S" | "STANDARD" => self.quick = false,
                    _ => {}
                }
                if rebuild {
                    self.rebuild_geos();
                }
                Some(result)
            }

            fn local_point(&mut self, pt: DVec3) -> CmdResult {
                match &mut self.mode {
                    TrimMode::Fence(pick) => {
                        pick.push([pt.x, pt.y]);
                        CmdResult::NeedPoint
                    }
                    TrimMode::QuickFence(pick) => {
                        pick.push([pt.x, pt.y]);
                        let path = pick.path();
                        self.mode = TrimMode::Pick;
                        self.fence_run(&path, None)
                    }
                    TrimMode::CrossFirst => {
                        self.mode = TrimMode::CrossSecond([pt.x, pt.y]);
                        CmdResult::NeedPoint
                    }
                    TrimMode::CrossSecond(p1) => {
                        // The rectangle's edges act as a 4-segment fence, and objects
                        // wholly inside the window are picked too (crossing-selection
                        // semantics).
                        let p1 = *p1;
                        let p2 = [pt.x, pt.y];
                        self.mode = TrimMode::Pick;
                        let rect = [p1, [p1[0], p2[1]], p2, [p2[0], p1[1]], p1];
                        let window = CrossingWindow {
                            min: [p1[0].min(p2[0]), p1[1].min(p2[1])],
                            max: [p1[0].max(p2[0]), p1[1].max(p2[1])],
                        };
                        self.fence_run(&rect, Some(window))
                    }
                    _ => CmdResult::NeedPoint,
                }
            }

            fn local_enter(&mut self) -> CmdResult {
                match std::mem::replace(&mut self.mode, TrimMode::Pick) {
                    TrimMode::SelectEdges => {
                        self.selection_previous_quick = None;
                        self.rebuild_geos();
                        CmdResult::NeedPoint
                    }
                    TrimMode::Fence(pick) if pick.is_usable() => self.fence_run(&pick.path(), None),
                    TrimMode::Fence(_)
                    | TrimMode::QuickFence(_)
                    | TrimMode::CrossFirst
                    | TrimMode::CrossSecond(_)
                    | TrimMode::Erase
                    | TrimMode::ChooseMode => CmdResult::NeedPoint,
                    TrimMode::Pick => CmdResult::Cancel,
                }
            }

            fn local_persistent_preview_wires(&self) -> Vec<WireModel> {
                if !matches!(self.mode, TrimMode::SelectEdges) {
                    return Vec::new();
                }
                self.edge_set
                    .iter()
                    .filter_map(|handle| self.entity_index.get(&self.all_entities, *handle))
                    .flat_map(|entity| trim_edge_glow(entity, false))
                    .collect()
            }

            fn local_escape(&mut self) -> CmdResult {
                match std::mem::replace(&mut self.mode, TrimMode::Pick) {
                    TrimMode::Pick => CmdResult::Cancel,
                    TrimMode::SelectEdges => {
                        self.edge_set.clear();
                        if let Some(previous_quick) = self.selection_previous_quick.take() {
                            self.quick = previous_quick;
                        }
                        self.rebuild_geos();
                        CmdResult::NeedPoint
                    }
                    _ => {
                        self.selection_previous_quick = None;
                        CmdResult::NeedPoint
                    }
                }
            }
        }
    };
}
pub(super) use shared_steps;
