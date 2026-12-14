//! Client-side undo/redo history for both document mutations (`DocumentDelta`) and purely
//! local GUI actions (canvas pan/zoom, composite auto-layout + fit).

use std::collections::VecDeque;

use opossum_core::types::api_types::EncodedDocumentDelta;
use uuid::Uuid;

/// Maximum number of entries kept on the frontend undo stack.
pub const MAX_UNDO_DEPTH: usize = 100;

/// A per-tab canvas viewport (pan/zoom), tracked purely on the frontend undo history.
#[derive(Debug, Clone, PartialEq)]
pub struct Viewport {
    /// The tab (graph) the viewport belongs to.
    pub graph_id: Uuid,
    /// Zoom factor.
    pub zoom: f64,
    /// Pan offset `(x, y)` in screen space.
    pub shift: (f64, f64),
}

/// A purely client-side reversible action that never touches the backend document model.
#[derive(Debug, Clone, PartialEq)]
pub enum GuiAction {
    /// Canvas camera move (pan/zoom) on a specific tab (`from` -> `to`).
    SetViewport {
        from: Viewport,
        to: Viewport,
        /// Whether consecutive coalescing moves on the same tab merge into one undo step.
        coalescing: bool,
    },
}

/// One entry on the frontend undo or redo stack.
#[derive(Debug, Clone)]
pub enum HistoryEntry {
    /// A backend document mutation represented by an opaque RON-encoded `DocumentDelta`.
    Document(EncodedDocumentDelta),
    /// A purely local GUI action.
    Gui(GuiAction),
    /// Ordered sequence of sub-entries executed forward on redo and in reverse on undo.
    Composite(Vec<Self>),
}

/// Frontend-owned undo/redo history stacks.
#[derive(Debug, Default, Clone)]
pub struct UndoHistory {
    undo_stack: VecDeque<HistoryEntry>,
    redo_stack: VecDeque<HistoryEntry>,
}

impl UndoHistory {
    /// Returns `true` if at least one step can be undone.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Returns `true` if at least one undone step can be redone.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Clears both undo and redo history (called on document load, reset, or delete).
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    /// Records a new undo entry, evicting the oldest entry past [`MAX_UNDO_DEPTH`] and clearing any
    /// pending redo history.
    pub fn push_entry(&mut self, entry: HistoryEntry) {
        self.undo_stack.push_back(entry);
        if self.undo_stack.len() > MAX_UNDO_DEPTH {
            self.undo_stack.pop_front();
        }
        self.redo_stack.clear();
    }

    /// Records an optional [`EncodedDocumentDelta`] returned by a mutating backend endpoint.
    pub fn push_document_delta(&mut self, delta: Option<EncodedDocumentDelta>) {
        if let Some(delta) = delta {
            self.push_entry(HistoryEntry::Document(delta));
        }
    }

    /// Records a local canvas viewport change (`before` -> `after`).
    ///
    /// - No-op moves (`before == after`) are ignored.
    /// - When `merge_into_previous` is `true`, folds the viewport move into the immediately
    ///   preceding undo entry as a [`HistoryEntry::Composite`] (used by Auto Layout's post-layout
    ///   zoom-to-fit).
    /// - When `coalesce` is `true` and the top entry is a coalescing [`GuiAction::SetViewport`] on
    ///   the same tab, extends that entry's `to` viewport instead of pushing a new step.
    pub fn push_viewport_change(
        &mut self,
        before: &Viewport,
        after: Viewport,
        coalesce: bool,
        merge_into_previous: bool,
    ) {
        if *before == after {
            return;
        }

        let gui_entry = HistoryEntry::Gui(GuiAction::SetViewport {
            from: before.clone(),
            to: after.clone(),
            coalescing: coalesce,
        });

        if merge_into_previous {
            match self.undo_stack.back_mut() {
                Some(HistoryEntry::Composite(entries)) => {
                    entries.push(gui_entry);
                    self.redo_stack.clear();
                }
                Some(top) => {
                    let prev = top.clone();
                    *top = HistoryEntry::Composite(vec![prev, gui_entry]);
                    self.redo_stack.clear();
                }
                None => self.push_entry(gui_entry),
            }
            return;
        }

        if coalesce
            && let Some(HistoryEntry::Gui(GuiAction::SetViewport {
                from: _,
                to,
                coalescing: true,
            })) = self.undo_stack.back_mut()
            && to.graph_id == before.graph_id
        {
            *to = after;
            self.redo_stack.clear();
            return;
        }

        self.push_entry(gui_entry);
    }

    /// Pops the most recent entry from the undo stack.
    pub fn pop_undo(&mut self) -> Option<HistoryEntry> {
        self.undo_stack.pop_back()
    }

    /// Pops the most recent entry from the redo stack.
    pub fn pop_redo(&mut self) -> Option<HistoryEntry> {
        self.redo_stack.pop_back()
    }

    /// Pushes an undone entry onto the redo stack.
    pub fn push_redo(&mut self, entry: HistoryEntry) {
        self.redo_stack.push_back(entry);
    }

    /// Pushes a redone entry back onto the undo stack without clearing pending redos.
    pub fn push_undo_from_redo(&mut self, entry: HistoryEntry) {
        self.undo_stack.push_back(entry);
        if self.undo_stack.len() > MAX_UNDO_DEPTH {
            self.undo_stack.pop_front();
        }
    }

    /// Restores an entry back onto the undo stack if executing undo failed.
    pub fn restore_undo_on_failure(&mut self, entry: HistoryEntry) {
        self.undo_stack.push_back(entry);
    }

    /// Restores an entry back onto the redo stack if executing redo failed.
    pub fn restore_redo_on_failure(&mut self, entry: HistoryEntry) {
        self.redo_stack.push_back(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn vp(graph_id: Uuid, zoom: f64, x: f64) -> Viewport {
        Viewport {
            graph_id,
            zoom,
            shift: (x, 0.0),
        }
    }

    #[test]
    fn push_document_delta_clears_redo_and_enforces_max_depth() {
        let mut history = UndoHistory::default();
        assert!(!history.can_undo());
        assert!(!history.can_redo());

        history.push_redo(HistoryEntry::Document(EncodedDocumentDelta("redo".into())));
        assert!(history.can_redo());

        for i in 0..=MAX_UNDO_DEPTH {
            history.push_document_delta(Some(EncodedDocumentDelta(format!("delta-{i}"))));
        }
        assert!(history.can_undo());
        assert!(!history.can_redo());
        assert_eq!(history.undo_stack.len(), MAX_UNDO_DEPTH);

        let Some(HistoryEntry::Document(oldest)) = history.undo_stack.front() else {
            panic!("expected Document entry");
        };
        assert_eq!(oldest.0, "delta-1");
    }

    #[test]
    fn viewport_coalescing_and_gesture_separation() {
        let mut history = UndoHistory::default();
        let tab = Uuid::new_v4();

        // Identical viewport is a no-op
        history.push_viewport_change(&vp(tab, 1.0, 0.0), vp(tab, 1.0, 0.0), true, false);
        assert!(!history.can_undo());

        // Two coalescing zoom ticks on the same tab collapse into one entry
        history.push_viewport_change(&vp(tab, 1.0, 0.0), vp(tab, 1.5, 0.0), true, false);
        history.push_viewport_change(&vp(tab, 1.5, 0.0), vp(tab, 2.0, 0.0), true, false);
        assert_eq!(history.undo_stack.len(), 1);
        let Some(HistoryEntry::Gui(GuiAction::SetViewport { from, to, .. })) =
            history.undo_stack.back()
        else {
            panic!("expected Gui SetViewport");
        };
        assert_eq!(*from, vp(tab, 1.0, 0.0));
        assert_eq!(*to, vp(tab, 2.0, 0.0));

        // Discrete pan stays separate from preceding zoom
        history.push_viewport_change(&vp(tab, 2.0, 0.0), vp(tab, 2.0, 50.0), false, false);
        assert_eq!(history.undo_stack.len(), 2);
    }

    #[test]
    fn merge_into_previous_builds_composite_entry() {
        let mut history = UndoHistory::default();
        let tab = Uuid::new_v4();
        history.push_document_delta(Some(EncodedDocumentDelta("layout".into())));
        history.push_viewport_change(&vp(tab, 1.0, 0.0), vp(tab, 2.0, 10.0), false, true);

        assert_eq!(history.undo_stack.len(), 1);
        let Some(HistoryEntry::Composite(items)) = history.undo_stack.back() else {
            panic!("expected Composite entry");
        };
        assert_eq!(items.len(), 2);
        assert!(matches!(items[0], HistoryEntry::Document(_)));
        assert!(matches!(items[1], HistoryEntry::Gui(_)));
    }
}
