//! The last positioning run of the document, kept so that everything asking where the setup
//! stands is answered from one run per change of the model.

use std::sync::Arc;

use opossum_core::{
    error::OpmResult,
    opm_document::{OpmDocument, PositioningRun},
};

use crate::sse_logger::capture_warnings;

/// The positioning run of the document, with the revision of the document it was made at (see
/// [`LiveDocument`](crate::live_document::LiveDocument), which keeps it next to the document), and
/// the warnings it logged.
///
/// The run is reused only while the document is still at that revision: any change since, a
/// request or not, has raised it.
#[derive(Debug, Clone, Default)]
pub struct LastPositioning(Option<KeptRun>);

/// A positioning run as [`LastPositioning`] keeps it.
#[derive(Debug, Clone)]
struct KeptRun {
    /// The revision of the document the run was made at.
    revision: u64,
    /// The run, or why it could not start.
    run: OpmResult<Arc<PositioningRun>>,
    /// The warnings the run logged, which the GUI shows as it sees no log of its own.
    warnings: Vec<String>,
}

impl LastPositioning {
    /// Returns the run kept for `revision` of `document`, making and keeping a new one if the one
    /// kept was made at another revision.
    fn kept_at(&mut self, document: &OpmDocument, revision: u64) -> &KeptRun {
        let kept = match self.0.take() {
            Some(kept) if kept.revision == revision => kept,
            _ => {
                let (run, warnings) = capture_warnings(|| document.run_positioning().map(Arc::new));
                KeptRun {
                    revision,
                    run,
                    warnings,
                }
            }
        };
        self.0.insert(kept)
    }

    /// Returns the warnings the positioning run of `document` at `revision` logged (see
    /// [`run_at_revision`](Self::run_at_revision)).
    pub fn warnings_at_revision(&mut self, document: &OpmDocument, revision: u64) -> Vec<String> {
        self.kept_at(document, revision).warnings.clone()
    }

    /// Returns the positioning run of `document` at `revision`: the one kept if it was made at
    /// that revision, else a new one, which is kept from now on.
    ///
    /// # Arguments
    ///
    /// - `document`: the live document
    /// - `revision`: how often `document` was changed so far
    ///
    /// # Errors
    ///
    /// This function returns an error if the model cannot be placed at all (see
    /// [`OpmDocument::run_positioning`]).
    pub fn run_at_revision(
        &mut self,
        document: &OpmDocument,
        revision: u64,
    ) -> OpmResult<Arc<PositioningRun>> {
        self.kept_at(document, revision).run.clone()
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::document::test::state_with_a_source_in_front_of_a_reference;
    use opossum_core::millimeter;

    /// An unchanged document is answered from the run kept, without positioning it again, also
    /// when it was locked again in between.
    #[test]
    fn an_unchanged_document_reuses_the_run() {
        let (app_state, _, _) = state_with_a_source_in_front_of_a_reference();
        let first = app_state.document.lock().positioning_run().unwrap();
        let second = app_state.document.lock().positioning_run().unwrap();
        assert!(Arc::ptr_eq(&first, &second));
    }

    /// A document changed without any request - as the optimizer writes its results - is
    /// positioned anew, and the new run follows the change.
    #[test]
    fn a_changed_document_is_positioned_anew() {
        let (app_state, _, _) = state_with_a_source_in_front_of_a_reference();
        let before = app_state.document.lock().positioning_run().unwrap();
        {
            let mut document = app_state.document.lock();
            let source = document.scenery().find_source_ports().unwrap()[0];
            document
                .scenery_mut()
                .update_connection_distance(source, "output_1", millimeter!(150.0))
                .unwrap();
        }

        let after = app_state.document.lock().positioning_run().unwrap();

        assert!(!Arc::ptr_eq(&before, &after));
        let farthest_z = |run: &PositioningRun| {
            run.placements()
                .into_iter()
                .filter_map(|(_, placement)| placement)
                .map(|placement| placement.position.translation().z.value)
                .fold(f64::NEG_INFINITY, f64::max)
        };
        assert!(farthest_z(&after) > farthest_z(&before));
    }
}
