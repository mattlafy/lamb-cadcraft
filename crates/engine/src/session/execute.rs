use cadcraft_doc::Handle;

use super::{Arc, Drawing, EngineError, Result, Session, Snapshot, Value, cmd, find_command};

impl Session {
    // ---------------- programmatic execution ----------------

    /// Run a command with JSON parameters (no dialogs). Records undo when the drawing changes.
    ///
    /// The command itself is guarded below, where its own panic can be told apart. This guard is
    /// for everything around it: the passes after a command (constraints, associativity, groups)
    /// are as able to panic as the command, and a panic there restores the drawing the same way.
    ///
    /// `"carryLinks": true` beside `"handles"` runs it with everything attached to those
    /// handles: the registered box observer, told no box ([`crate::travel`]) seeds the travel set for this one
    /// command, and the set the session had comes back after it.
    pub fn execute(&mut self, id: &str, params: &Value) -> Result<Value> {
        let handles = params.get("handles").and_then(Value::as_array).filter(|_| params.get("carryLinks") == Some(&Value::Bool(true)));
        let (Some(handles), Some(observer)) = (handles, crate::travel::box_observer()) else {
            let result = self.execute_unwinding(id, params);
            self.tie_hatches_if_due();
            return result;
        };
        let handles: Vec<Handle> = handles.iter().filter_map(|h| Handle::parse_hex(h.as_str()?)).collect();
        let (held, uid) = (self.travel(), self.state().ok().map(|s| s.uid));
        observer(self, &handles, None);
        let result = self.execute_unwinding(id, params);
        if let Some(st) = self.docs.iter_mut().find(|d| Some(d.uid) == uid) {
            st.set_travel_ids(held);
            st.drop_travel_if_unselected();
        }
        result
    }

    fn execute_unwinding(&mut self, id: &str, params: &Value) -> Result<Value> {
        let before = self.state().ok().map(|s| (s.doc.clone(), s.selection.clone(), s.uid));
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.execute_guarded(id, params))) {
            Ok(r) => r,
            Err(p) => {
                if let Some((doc, sel, uid)) = before
                    && let Some(st) = self.docs.iter_mut().find(|d| d.uid == uid)
                {
                    st.restore_drawing(doc);
                    st.selection = sel;
                }
                Err(EngineError::Internal(id.into(), crate::guard::message(&*p)))
            }
        }
    }

    /// Run a command by id, unless the automation roots, its own state or the block editor refuse it.
    fn execute_guarded(&mut self, id: &str, params: &Value) -> Result<Value> {
        let spec = find_command(id).ok_or_else(|| EngineError::UnknownCommand(id.to_string()))?;
        if let Some(why) = crate::file_access::commands::refusal(spec.id) {
            return Err(EngineError::Disabled(spec.id.into(), why));
        }
        (spec.enabled)(self).map_err(|m| EngineError::Disabled(spec.id.into(), m))?;
        if let Some(why) = cmd::blocks::bedit::refused_in_editor(self, spec.id) {
            return Err(EngineError::Disabled(spec.id.into(), why));
        }
        let before = self.state().ok().map(|s| (s.doc.clone(), s.selection.clone(), s.uid));
        let editing = self.state().is_ok_and(|s| s.block_edit.is_some());
        let run = spec.run;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(self, params)));
        let result = match result {
            Ok(r) => r,
            Err(p) => {
                let msg = p
                    .downcast_ref::<&str>()
                    .map(ToString::to_string)
                    .or_else(|| p.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "panic".into());
                // Restore the drawing as it was.
                if let Some((doc, sel, uid)) = &before
                    && let Some(st) = self.docs.iter_mut().find(|d| d.uid == *uid)
                {
                    st.restore_drawing(doc.clone());
                    st.selection = sel.clone();
                }
                return Err(EngineError::Internal(id.into(), msg));
            }
        };
        let violation = before.as_ref().and_then(|b| cmd::blocks::refedit::after_command(self, &b.0, spec.id));
        let result = match (violation, result) {
            (Some(m), Ok(_)) => Err(EngineError::Other(m)),
            (_, r) => r,
        };
        // Opening or closing the Block Editor swaps the whole drawing. OPTIONS changes only
        // header spacing, so it must not re-solve constraints or update geometry either.
        if spec.id != "options" && self.state().is_ok_and(|s| s.block_edit.is_some()) == editing {
            // HATCHTIE only links hatches where they are: no geometry is there to follow.
            if spec.id != "hatchtie" {
                self.after_command(before.as_ref().map(|b| &b.0), before.as_ref().map(|b| b.2), spec.undoable && result.is_ok());
            }
            if spec.undoable
                && result.is_ok()
                && let Some((doc, _, uid)) = &before
                && self.state().is_ok_and(|st| st.uid == *uid)
            {
                self.run_observers(doc);
            }
            self.drop_travel_if_unselected();
        }
        // LAMB fork patch 67: locking a layer deselects its objects.
        if let Some((doc, _, uid)) = &before
            && let Some(st) = self.docs.iter_mut().find(|d| d.uid == *uid)
            && !Arc::ptr_eq(doc, &st.doc)
        {
            st.drop_locked_from_selection();
        }
        let result = match (result, &before) {
            (Ok(v), Some((doc, sel, uid))) if spec.undoable => self.refuse_non_finite(Some(*uid), doc, sel, spec.id).map(|()| v),
            (r, _) => r,
        };
        let grouped = self.lisp_groups_undo();
        let mut in_routine = None;
        if spec.undoable
            && let Some((doc, sel, uid)) = before
            && let Some(st) = self.docs.iter_mut().find(|d| d.uid == uid)
            && !Arc::ptr_eq(&doc, &st.doc)
        {
            let snap = Snapshot { label: spec.label.to_string(), doc, selection: sel };
            // Inside a LISP routine the routine's single undo step records it, and the routine
            // keeps it for U inside it.
            if grouped {
                in_routine = Some(snap);
            } else {
                st.push_undo(snap);
            }
            st.revision += 1;
        }
        if let Some(snap) = in_routine {
            self.lisp_record_step(snap);
        }
        result
    }

    /// Run the registered [`AfterCommand`] observers, unless the active drawing is unchanged
    /// (`doc_mut` is `Arc::make_mut`, so any edit made while `before` was held made a new `Arc`).
    pub(crate) fn run_observers(&mut self, before: &Arc<Drawing>) {
        if self.observers.is_empty() || !self.state().is_ok_and(|st| !Arc::ptr_eq(&st.doc, before)) {
            return;
        }
        for f in self.observers.clone() {
            f(self, before);
        }
    }

    /// Bump the revision without an undo step (view-only or settings changes that redraw).
    pub fn touch(&mut self) {
        if let Ok(st) = self.state_mut() {
            st.revision += 1;
        }
    }

    // ---------------- undo ----------------

    /// Take the last step back. Inside a LISP routine, the routine's last command first; past
    /// those, the drawing's step before the routine, which then starts from there.
    pub fn undo(&mut self) -> Result<Option<String>> {
        // A REFCLOSE Save that wrote an xref's file stops U inside a routine as it does outside.
        if let Some(why) = self.lisp_undo_barrier() {
            return Err(EngineError::Other(why));
        }
        if let Some(label) = self.lisp_take_back(false) {
            return Ok(Some(label));
        }
        let st = self.state_mut()?;
        if let Some(why) = st.undo.last().and_then(|snap| cmd::blocks::refedit::undo_barrier(&st.doc, &snap.doc)) {
            return Err(EngineError::Other(why));
        }
        let Some(snap) = st.undo.pop() else { return Ok(None) };
        let cur = st.swap_in(snap);
        let label = cur.label.clone();
        st.redo.push(cur);
        self.lisp_rebase();
        Ok(Some(label))
    }

    /// Bring back what the last undo took back; inside a LISP routine, what U inside it took first.
    pub fn redo(&mut self) -> Result<Option<String>> {
        if let Some(label) = self.lisp_take_back(true) {
            return Ok(Some(label));
        }
        let st = self.state_mut()?;
        let Some(snap) = st.redo.pop() else { return Ok(None) };
        let cur = st.swap_in(snap);
        let label = cur.label.clone();
        st.undo.push(cur);
        self.lisp_rebase();
        Ok(Some(label))
    }
}
