//! The live document behind a lock that counts every change made through it.

use std::{
    ops::{Deref, DerefMut},
    sync::Arc,
};

use log::warn;
use opossum_core::{
    error::OpmResult,
    opm_document::{OpmDocument, PositioningRun},
};
use parking_lot::{Mutex, MutexGuard};

use crate::positioning::LastPositioning;

/// The document together with how often it was changed, and what was derived from it.
#[derive(Debug, Clone, Default)]
struct Revised {
    document: OpmDocument,
    revision: u64,
    positioning: LastPositioning,
}

/// The live document, behind a lock whose guard raises a revision number whenever it hands out
/// mutable access.
///
/// Every change of the document needs that access, whoever makes it - a request, an undo, a file
/// loaded over it, or the optimizer writing its results from a background thread - so anything
/// derived from the document can tell by the revision whether it still matches (see
/// [`LastPositioning`](crate::positioning::LastPositioning)). Mutable access that changes nothing
/// raises it all the same; that only costs deriving something once more.
#[derive(Debug, Default)]
pub struct LiveDocument(Mutex<Revised>);

impl LiveDocument {
    /// Locks the document.
    ///
    /// # Returns
    ///
    /// The guard, which reads the document freely and raises its revision on mutable access.
    pub fn lock(&self) -> DocumentGuard<'_> {
        let revised = self.0.lock();
        let revision_at_lock = revised.revision;
        DocumentGuard(revised, revision_at_lock)
    }
}

impl Clone for LiveDocument {
    /// Copies the document with its revision, so that what was derived from it still matches.
    fn clone(&self) -> Self {
        Self(Mutex::new(self.0.lock().clone()))
    }
}

/// Access to the locked live document, see [`LiveDocument`].
///
/// Holds the revision the document had when it was locked, so that dropping the guard can tell
/// whether the document was changed through it.
pub struct DocumentGuard<'a>(MutexGuard<'a, Revised>, u64);

impl DocumentGuard<'_> {
    /// Returns the positioning run of the document, made once per revision (see
    /// [`LastPositioning`]); asking for it does not count as a change.
    ///
    /// # Errors
    ///
    /// This function returns an error if the model cannot be placed at all (see
    /// [`OpmDocument::run_positioning`]).
    pub fn positioning_run(&mut self) -> OpmResult<Arc<PositioningRun>> {
        let Revised {
            document,
            revision,
            positioning,
        } = &mut *self.0;
        positioning.run_at_revision(document, *revision)
    }
}

impl Deref for DocumentGuard<'_> {
    type Target = OpmDocument;

    fn deref(&self) -> &OpmDocument {
        &self.0.document
    }
}

impl DerefMut for DocumentGuard<'_> {
    /// Hands out the document to change and counts it as changed.
    fn deref_mut(&mut self) -> &mut OpmDocument {
        self.0.revision += 1;
        &mut self.0.document
    }
}

impl Drop for DocumentGuard<'_> {
    /// Updates the copy of its target's ports that every reference keeps, if the document was
    /// changed through this guard: a change of a group's port mapping does not reach those copies by
    /// itself (see `OpticGraph::refresh_reference_ports`). Does not count as a change.
    fn drop(&mut self) {
        if self.0.revision == self.1 {
            return;
        }
        if let Err(e) = self
            .0
            .document
            .scenery_mut()
            .graph_mut()
            .refresh_reference_ports()
        {
            warn!("Could not update the ports of the references: {e}");
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// Reading the document leaves its revision alone.
    #[test]
    fn reading_does_not_count_as_a_change() {
        let live = LiveDocument::default();
        let mut document = live.lock();
        let _ = document.scenery();
        let _ = document.positioning_run();
        assert_eq!(document.0.revision, 0);
    }

    /// Every mutable access counts as a change, a replaced document as well.
    #[test]
    fn mutable_access_counts_as_a_change() {
        let live = LiveDocument::default();
        let mut document = live.lock();
        let _ = document.scenery_mut();
        *document = OpmDocument::default();
        assert_eq!(document.0.revision, 2);
    }

    /// A copy keeps the revision of the document it copies.
    #[test]
    fn a_copy_keeps_the_revision() {
        let live = LiveDocument::default();
        let _ = live.lock().scenery_mut();
        assert_eq!(live.clone().lock().0.revision, 1);
    }
}
